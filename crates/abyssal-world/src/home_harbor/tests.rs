// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use abyssal_content::home_harbor::economy::Operator;
use abyssal_content::home_harbor::generators::Origin;
use abyssal_content::home_harbor::{Files, HomeHarbor, ItemCatalog};
use abyssal_content::prefab_files::PrefabSource;
use abyssal_xml::Document;

use super::*;

fn data(resources: &str) -> HomeHarbor {
    let doc = Document::parse(&format!("<Resources>{resources}</Resources>")).expect("xml");
    let out = HomeHarbor::build(&Files {
        resources: vec![PrefabSource {
            root: &doc.root,
            priority: 0,
        }],
        ..Files::default()
    });
    assert_eq!(out.errors, []);
    out
}

fn place() -> Place {
    Place {
        index: 4,
        location_type: "city".into(),
        biome: "coldcaverns".into(),
        faction: Some("coalition".into()),
        player_owned: true,
        population: Population {
            base: 23,
            initial: 12,
            killed: 3,
        },
        facilities: None,
        missions: Default::default(),
    }
}

/// A step in which everything that can happen does.
fn step(d: &HomeHarbor, p: &mut Place, s: &mut Stock, n: i32) -> usize {
    let mut sent = 0;
    s.world_step(d, p, n, &mut || 0.0, &mut |_, _, _, _| sent += 1);
    sent
}

#[test]
fn a_new_outpost_has_the_same_every_time() {
    let d = data(
        r#"<SimpleResource identifier="food" defaultamount="10,20"><Override locationtype="city" defaultamount="50,60"/></SimpleResource>
           <SimpleResource identifier="air" defaultamount="1,5" locationtypes="outpost"/>
           <SimpleResource identifier="wood"/>"#,
    );
    let mut p = place();
    let new = |p: &mut Place, name: &str| {
        let s = Stock::new(&d, p, name, [12.5, -3.0]);
        assert!(!s.has(&d, "air") && s.amount(&d, p, "wood") == 0.0);
        s.amount(&d, p, "FOOD")
    };
    let first = new(&mut p, "a");
    assert!((50.0..60.0).contains(&first) && first.fract() == 0.0);
    assert_eq!(new(&mut p, "a"), first);
    let others: Vec<f32> = ["b", "c", "d", "e"].map(|n| new(&mut p, n)).into();
    assert!(others.iter().any(|x| *x != first));
}

#[test]
fn an_underscore_sorts_after_letters() {
    let d = data(
        r#"<SimpleResource identifier="food_raw"/><SimpleResource identifier="foods"/>
           <SimpleResource identifier="Food"/><SimpleResource identifier="food1"/>"#,
    );
    let s = Stock::new(&d, &mut place(), "a", [0.0; 2]);
    assert_eq!(s.by_name(&d), [2, 3, 1, 0]);
}

#[test]
fn amounts_keep_to_their_limits_but_are_not_pushed_back() {
    let d = data(r#"<SimpleResource identifier="x" minamount="5" maxamount="10"/>"#);
    let mut p = place();
    let mut s = Stock::new(&d, &mut p, "a", [0.0; 2]);
    // Starts below the least amount: it may rise, and not fall further.
    assert_eq!(s.add(&d, &mut p, "x", -3.0), -3.0);
    assert_eq!(s.amount(&d, &p, "x"), 0.0);
    assert_eq!(s.add(&d, &mut p, "x", 14.0), 4.0);
    assert_eq!(s.amount(&d, &p, "x"), 10.0);
    s.set(&d, &mut p, "x", 1.0);
    assert_eq!(s.amount(&d, &p, "x"), 5.0);
}

#[test]
fn an_unknown_amount_is_simulated_and_stays_unknown() {
    let d = data(
        r#"<LinkedResource identifier="base" source="OutpostData::BasePopulation" simulatedvalue="12" maxamount="50">
             <Generation><Add constant="2.5"/></Generation></LinkedResource>"#,
    );
    let mut p = place();
    p.population.base = -1;
    let mut s = Stock::new(&d, &mut p, "a", [0.0; 2]);
    assert_eq!(s.amount(&d, &p, "base"), 12.0);
    assert_eq!(s.shown_amount(&d, &p, "base"), -1.0);
    step(&d, &mut p, &mut s, 1);
    assert_eq!(p.population.base, -1, "nobody has counted");
    p.population.base = 48;
    step(&d, &mut p, &mut s, 2);
    assert_eq!(p.population.base, 50, "the most, a whole number");
}

#[test]
fn a_calculated_amount_follows_others_and_its_effects_end() {
    let d = data(
        r#"<SimpleResource identifier="food"/>
           <VariableResource identifier="mood" minamount="0" maxamount="100">
             <Setter><Set constant="50"/></Setter>
             <Setter><Conditional resource="food" condition="lt 10"/><Subtract constant="20"/></Setter>
             <Setter conditionalcomparison="or"><Conditional resource="food" condition="gte 30"/>
               <Conditional resource="food" condition="eq food2"/><Add resource="food"/></Setter>
             <ResourceStatusIndicator identifier="sad"><Conditional resource="mood" condition="lt 40"/>
               <PriceMultiplier itemtags="drink" multiplier="1.5"/></ResourceStatusIndicator>
           </VariableResource>
           <SimpleResource identifier="food2"/>"#,
    );
    let mut p = place();
    let mut s = Stock::new(&d, &mut p, "a", [0.0; 2]);
    s.set(&d, &mut p, "food2", 1.0);
    assert_eq!(s.amount(&d, &p, "mood"), 30.0);
    assert!(!s.is_on(&d, "sad"), "nobody has looked");
    s.look(&d, &p);
    assert!(s.is_on(&d, "SAD"));
    let market = s.market(&d);
    assert_eq!((market.len(), market[0].multiplier), (1, 1.5));
    assert!(market[0].concerns(&["Drink".into()]) && !market[0].concerns(&["tool".into()]));
    s.set(&d, &mut p, "food", 40.0);
    assert_eq!(s.amount(&d, &p, "mood"), 90.0);
    assert!(s.add_effect(&d, &p, "mood", (Operator::Add, 30.0), 2));
    assert!(!s.add_effect(&d, &p, "food", (Operator::Add, 30.0), 2));
    assert_eq!(s.amount(&d, &p, "mood"), 100.0);
    step(&d, &mut p, &mut s, 1);
    assert_eq!(s.amount(&d, &p, "mood"), 100.0);
    step(&d, &mut p, &mut s, 2);
    assert_eq!(s.amount(&d, &p, "mood"), 90.0);
    s.set(&d, &mut p, "mood", 3.0);
    assert_eq!(s.amount(&d, &p, "mood"), 90.0, "nobody sets it");
}

#[test]
fn a_sum_spreads_its_changes() {
    let d = data(
        r#"<CombinedResource identifier="food"><Resource identifier="a"/><Resource identifier="b"/>
             <Resource identifier="c" ratio="2" allowincrement="false"/></CombinedResource>
           <CombinedResource identifier="fuel" decreasesequentially="true"><Resource identifier="a"/><Resource identifier="b"/></CombinedResource>
           <SimpleResource identifier="a" hidden="true"/><SimpleResource identifier="b" hidden="true" maxamount="8"/>
           <SimpleResource identifier="c" hidden="true"/>"#,
    );
    let mut p = place();
    let mut s = Stock::new(&d, &mut p, "x", [0.0; 2]);
    let all = |s: &Stock, p: &Place| ["a", "b", "c"].map(|r| s.amount(&d, p, r));
    s.set(&d, &mut p, "food", 20.0);
    // Ten each, but b holds only eight; c does not grow this way.
    assert_eq!(all(&s, &p), [12.0, 8.0, 0.0]);
    s.set(&d, &mut p, "c", 4.0);
    s.set(&d, &mut p, "food", 16.0);
    let [a, b, c] = all(&s, &p);
    assert!((a + b + c - 16.0).abs() < 1e-3 && (c - 0.0).abs() < 1e-3);
    assert!((a - 10.0).abs() < 1e-3 && (b - 6.0).abs() < 1e-3, "{a} {b}");
    s.set(&d, &mut p, "fuel", 5.0);
    let [a, b, _] = all(&s, &p);
    assert_eq!((a, b.round()), (0.0, 5.0), "the first is emptied first");
}

#[test]
fn a_step_changes_moves_and_is_logged_as_the_sum() {
    let d = data(
        r#"<CombinedResource identifier="food"><Resource identifier="raw"/></CombinedResource>
           <SimpleResource identifier="raw" hidden="true">
             <Generation interval="2" logtexttag="grown" addtootherresource="money" addtootherresourceratio="0.5">
               <Add constant="4"/></Generation>
             <Generation probability="0.5" disabledonlocationtypes="city"><Add constant="100"/></Generation>
             <Generation source="SoftCap" lognpcoutpost="false"><Multiply constant="0.5"/></Generation>
             <MissionTrigger missiontag="t" probability="0.25"/>
           </SimpleResource>
           <SimpleResource identifier="money"/>"#,
    );
    let mut p = place();
    let mut s = Stock::new(&d, &mut p, "x", [0.0; 2]);
    assert_eq!(step(&d, &mut p, &mut s, 1), 1, "the mission is sent");
    assert_eq!(s.amount(&d, &p, "food"), 0.0, "every second step");
    step(&d, &mut p, &mut s, 2);
    assert_eq!(s.amount(&d, &p, "food"), 2.0);
    assert_eq!(s.amount(&d, &p, "money"), 2.0);
    let (at, lines) = &s.log.steps()[0];
    assert_eq!((*at, lines.len()), (2, 2));
    assert_eq!((lines[0].resource.as_str(), lines[0].change), ("food", 4.0));
    assert_eq!(lines[0].text_key(), "grown");
    assert_eq!(
        lines[1].text_key(),
        "EconomyLog.NaturalGenerationSoftCap.Decreasing"
    );
    // Somebody else's outpost does not tell of the limit.
    p.player_owned = false;
    step(&d, &mut p, &mut s, 4);
    assert_eq!(s.log.steps()[0].1.len(), 1);
    // Nothing below its chance.
    let mut sent = 0;
    s.world_step(&d, &mut p, 5, &mut || 0.9, &mut |_, _, _, _| sent += 1);
    assert_eq!(sent, 0);
}

#[test]
fn the_log_joins_lines_and_forgets() {
    let line = |change, reason: &str| Entry {
        reason: Reason::General(reason.into()),
        resource: "food".into(),
        change,
        location: Some(3),
        related: Some(("people".into(), 2.0)),
    };
    let mut log = Log::default();
    log.add(1, line(2.0, "CargoSent"));
    log.add(1, line(3.0, "CargoSent"));
    log.add(1, line(0.04, "CargoPaid"));
    log.add(1, line(9.0, "None"));
    assert_eq!(
        log.steps()[0].1,
        [Entry {
            related: Some(("people".into(), 4.0)),
            ..line(5.0, "CargoSent")
        }]
    );
    assert_eq!(Log::load(&log.save()), log);
    log.add(1, line(-5.0, "CargoSent"));
    assert!(log.steps()[0].1.is_empty(), "nothing is left of it");
    for step in 2..=5 {
        log.add(step, line(1.0, "CargoSent"));
    }
    let steps: Vec<i32> = log.steps().iter().map(|s| s.0).collect();
    assert_eq!(steps, [5, 4, 3]);
}

#[test]
fn the_tax_is_for_wealth_and_inhabitants() {
    let d = data(
        r#"<SimpleResource identifier="wealth"/>
           <LinkedResource identifier="currentpopulation" source="OutpostData::CurrentPopulation"/>"#,
    );
    let mut p = place();
    let mut s = Stock::new(&d, &mut p, "x", [0.0; 2]);
    assert_eq!(s.collect_tax(&d, &p, 1), 0);
    assert_eq!(s.amount(&d, &p, "currentpopulation"), 20.0);
    s.set(&d, &mut p, "wealth", 100.3);
    assert_eq!(
        s.collect_tax(&d, &p, 1),
        200,
        "two marks each, rounded down"
    );
    s.set(&d, &mut p, "wealth", 900.0);
    assert_eq!(s.collect_tax(&d, &p, 2), 400);
    assert_eq!(s.log.steps()[0].1[0].change, 400.0);
    p.player_owned = false;
    assert_eq!(s.collect_tax(&d, &p, 3), 0);
}

#[test]
fn a_mission_compares_both_ends() {
    let d = data(
        r#"<SimpleResource identifier="food"><MissionTrigger missiontag="t">
             <Conditional resource="food" condition="lt 10" comparefromdestinationoutpost="true"/>
             <Conditional resource="food" condition="gt food" comparetodestinationoutpost="true"/>
           </MissionTrigger></SimpleResource>"#,
    );
    let (mut here, mut there) = (place(), place());
    let mut a = Stock::new(&d, &mut here, "a", [0.0; 2]);
    let mut b = Stock::new(&d, &mut there, "b", [0.0; 2]);
    a.set(&d, &mut here, "food", 30.0);
    b.set(&d, &mut there, "food", 5.0);
    let c = &d.resources[0].behavior.missions[0].conditions;
    let hold = |b: &Stock| [0, 1].map(|k| a.holds_between(&d, &here, &c[k], (b, &there)));
    assert_eq!(hold(&b), [true, true]);
    let mut full = b.clone();
    full.set(&d, &mut there.clone(), "food", 40.0);
    assert_eq!(hold(&full), [false, false]);
}

#[test]
fn a_stock_is_saved_and_unknown_things_stay() {
    let d = data(
        r#"<SimpleResource identifier="food" maxamount="50"><Override locationtype="city" maxamount="90"/></SimpleResource>
           <SimpleResource identifier="wood"/><LightingResource identifier="light" simulatedvalue="70"/>
           <VariableResource identifier="mood"><Setter><Set constant="5"/></Setter></VariableResource>"#,
    );
    let doc = Document::parse(
        r#"<ResourceManager>
             <SimpleResource identifier="food" amount="70" other="1"/>
             <ModResource identifier="gone" amount="3"/>
             <VariableResource identifier="mood"><TemporaryEffect value="2" timer="1" duration="3" op="Multiply"/></VariableResource>
           </ResourceManager>"#,
    )
    .unwrap();
    let mut p = place();
    let mut errors = Vec::new();
    let mut s = Stock::load(&d, &p, &doc.root, &mut errors);
    assert_eq!(errors.len(), 1);
    // The definition's limit counts while loading.
    assert_eq!(s.amount(&d, &p, "food"), 50.0);
    assert_eq!(s.amount(&d, &p, "mood"), 10.0);
    assert_eq!(s.amount(&d, &p, "light"), 70.0);
    s.measure(&d, "light", 33.5);
    s.set(&d, &mut p, "food", 80.25);
    let saved = s.save(&d);
    let food = &saved.children[0];
    assert_eq!(
        (food.attr("amount"), food.attr("other")),
        (Some("80.25"), Some("1"))
    );
    assert!(
        saved.children.contains(&doc.root.children[1]),
        "kept as it was"
    );
    let wood = saved
        .children
        .iter()
        .find(|e| e.attr("identifier") == Some("wood"));
    assert_eq!(wood.unwrap().attr("Amount"), None, "nothing is not written");
    let back = Stock::load(&d, &p, &saved, &mut errors);
    assert_eq!(back.amount(&d, &p, "light"), 33.5);
    assert_eq!(back.amount(&d, &p, "mood"), 10.0);
}

/// Apples and pears are fruit, a robot apple is a toy; three tools.
fn with_items(resources: &str) -> HomeHarbor {
    let mut d = data(resources);
    let tags = |t: &str| t.split(' ').map(str::to_owned).collect::<Vec<_>>();
    let items = [
        ("apple", tags("fruit food")),
        ("pear", tags("fruit food")),
        ("robotapple", tags("fruit toy")),
        ("bread", tags("food")),
        ("hammer", tags("tool")),
        ("saw", tags("tool")),
    ];
    d.items = ItemCatalog::new(items.iter().map(|(i, t)| (*i, t.as_slice())));
    d
}

fn number(d: &HomeHarbor, s: &Stock, resource: &str, item: &str) -> f32 {
    let mut found = s.items(d, resource).filter(|x| x.0 == item);
    found.next().map_or(0.0, |x| x.1)
}

const FOOD: &str = r#"<ItemResource identifier="food" itemratio="0.5">
      <GeneratedItem item="fruit" excludeditem="toy" ratio="3"/>
      <GeneratedItem item="bread" threshold="20"/>
      <GeneratedItem item="hammer" faction="separatists"/><GeneratedItem item="saw" biome="abyss"/></ItemResource>
    <ItemResource identifier="fruits" itemratio="1"><Allow item="fruit"/></ItemResource>"#;

#[test]
fn an_amount_stands_for_items() {
    let d = with_items(FOOD);
    let mut p = place();
    let mut s = Stock::new(&d, &mut p, "a", [0.0; 2]);
    s.set(&d, &mut p, "food", 10.0);
    assert!((s.amount(&d, &p, "food") - 10.0).abs() < 1e-3);
    let [apple, pear] = ["apple", "pear"].map(|i| number(&d, &s, "food", i));
    // Two units an item; bread comes later, tools never here.
    assert!(
        (apple + pear - 5.0).abs() < 1e-3 && apple.fract() == 0.0,
        "{apple} {pear}"
    );
    let foreign = ["bread", "hammer", "saw", "robotapple"];
    assert!(foreign.iter().all(|i| number(&d, &s, "food", i) == 0.0));
    // The other resource counts the same fruit.
    assert!((s.amount(&d, &p, "fruits") - 5.0).abs() < 1e-3);
    s.set(&d, &mut p, "food", 80.0);
    assert!(number(&d, &s, "food", "bread") > 0.0);
    for left in [33.0, 7.5, 0.0] {
        s.set(&d, &mut p, "food", left);
        assert!((s.amount(&d, &p, "food") - left).abs() < 0.01, "{left}");
    }
    assert_eq!(s.items(&d, "food").count(), 0);
    assert_eq!(s.items(&d, "fruits").count(), 0);
}

#[test]
fn items_are_saved_and_what_no_longer_belongs_goes() {
    let toys = r#"<Allow item="toy"/></ItemResource>"#;
    let d = with_items(&FOOD.replacen("</ItemResource>", toys, 1));
    let p = place();
    let doc = Document::parse(
        r#"<ResourceManager><ItemResource identifier="food">
             <AccumulatedItem identifier="apple" amount="3"/><AccumulatedItem identifier="robotapple" amount="2"/>
             <AccumulatedItem identifier="saw" amount="2"/><AccumulatedItem identifier="hammer" amount="4"/>
             <AccumulatedItem identifier="ghost" amount="9"/></ItemResource></ResourceManager>"#,
    )
    .unwrap();
    let mut s = Stock::load(&d, &p, &doc.root, &mut Vec::new());
    // Tools belong to it elsewhere, so they stay; a ghost is no item.
    assert_eq!(s.amount(&d, &p, "food"), 11.0);
    // Items that only count go too when they must.
    s.set(&d, &mut p.clone(), "food", 0.0);
    assert!(s.amount(&d, &p, "food") < 0.01);
    s.set(&d, &mut p.clone(), "food", 6.0);
    let back = Stock::load(&d, &p, &s.save(&d), &mut Vec::new());
    let items = |s: &Stock| s.items(&d, "food").map(|x| x.1).sum::<f32>();
    assert!((items(&back) - items(&s)).abs() < 1e-4 && items(&s) > 2.9);
}

fn generator(xml: &str) -> Generator {
    let doc = Document::parse(xml).unwrap();
    let mut errors = Vec::new();
    let out = Generator::load(&doc.root, &|_| None, &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    out
}

#[test]
fn a_kitchen_cooks_when_it_has_all() {
    let d = with_items(
        r#"<ItemResource identifier="raw"><Allow item="fruit"/></ItemResource>
           <ItemResource identifier="meals"><Allow item="bread"/></ItemResource>"#,
    );
    let mut p = place();
    let doc = Document::parse(
        r#"<ResourceManager><ItemResource identifier="raw"><AccumulatedItem identifier="apple" amount="3"/>
             <AccumulatedItem identifier="pear" amount="2"/></ItemResource></ResourceManager>"#,
    )
    .unwrap();
    let mut s = Stock::load(&d, &p, &doc.root, &mut Vec::new());
    let mut g = generator(
        r#"<ResourceGenerator isactive="true" assignedskilllevel="50" uniqueid="7">
             <ConvertItem resource="raw" outputresource="meals">
               <Requirement item="fruit" condition="gte 3"/>
               <ConsumedItem item="apple" amount="1"/><ConsumedItem item="fruit" amount="2"/>
               <ProducedItem item="bread" amountatminskill="0" amountatmaxskill="4"/></ConvertItem></ResourceGenerator>"#,
    );
    let mut less = Default::default();
    let mut run = |g: &mut Generator, s: &mut Stock, n| g.step(&d, s, &mut p, &mut less, n);
    run(&mut g, &mut s, 1);
    assert_eq!(
        number(&d, &s, "raw", "apple") + number(&d, &s, "raw", "pear"),
        2.0
    );
    assert_eq!(number(&d, &s, "meals", "bread"), 2.0);
    let line = &s.log.steps()[0].1[0];
    assert_eq!((line.change, line.location), (2.0, Some(4)));
    run(&mut g, &mut s, 2);
    assert_eq!(number(&d, &s, "meals", "bread"), 2.0, "too few are left");
    // Switched off by the player, and that is saved.
    let hash = g.def.recipes[0].hash;
    g.switched.push((hash, false));
    let back = generator(&{
        let e = g.save();
        assert_eq!(
            e.attr("DisabledConversions"),
            Some(hash.to_string().as_str())
        );
        r#"<ResourceGenerator isactive="true"/>"#.to_owned()
    });
    assert!(!g.is_on(&g.def.recipes[0]) && back.def.recipes.is_empty());
}

#[test]
fn stations_make_less_beside_their_likes() {
    let d = with_items(
        r#"<SimpleResource identifier="goods"/><SimpleResource identifier="power"/>
           <ResearchPointResource identifier="points"/>"#,
    );
    let mut p = place();
    let mut s = Stock::new(&d, &mut p, "a", [0.0; 2]);
    s.set(&d, &mut p, "power", 2.0);
    let mut g = generator(
        r#"<ResourceGenerator isactive="true" maximumrecipespertick="2" diminishingreturnid="lab" diminishingreturn="0.25">
             <Requirement resource="power" condition="gt 1"/>
             <ProducedResource identifier="goods" amount="8" biomes="coldcaverns"/>
             <ProducedResource identifier="goods" amount="100" biomes="abyss"/>
             <ProducedResource identifier="points" amount="3" scalebyresource="power" amountcap="5"/>
             <ProducedResource identifier="goods" amount="1000"/></ResourceGenerator>"#,
    );
    let mut less = Default::default();
    assert_eq!(
        g.step(&d, &mut s, &mut p, &mut less, 1),
        5,
        "at most five points"
    );
    assert_eq!(s.amount(&d, &p, "goods"), 8.0, "two things in a step");
    assert_eq!(
        g.step(&d, &mut s, &mut p, &mut less, 1),
        3,
        "a quarter less"
    );
    assert_eq!(s.amount(&d, &p, "goods"), 14.0);
    p.player_owned = false;
    assert_eq!(
        g.step(&d, &mut s, &mut p, &mut less, 1),
        0,
        "not for the player"
    );
    s.set(&d, &mut p, "power", 1.0);
    let goods = s.amount(&d, &p, "goods");
    g.step(&d, &mut s, &mut p, &mut less, 1);
    assert_eq!(s.amount(&d, &p, "goods"), goods);
}

#[test]
fn a_plant_follows_its_schedule_and_the_newer_definition_counts() {
    let d = with_items(r#"<ItemResource identifier="crop"><Allow item="fruit"/></ItemResource>"#);
    let mut p = place();
    let mut s = Stock::new(&d, &mut p, "a", [0.0; 2]);
    let doc = Document::parse(
        r#"<ResourceGenerator isactive="true" producedresourcessetbycomponent="true"
             itemprefabidentifier="pot" itemcomponentname="growable" itemcomponentindex="1">
             <ProducedResource identifier="crop" amount="0" upcomingamountsschedule="0,2,1">
               <ItemResourceItem item="pear" weight="1"/></ProducedResource></ResourceGenerator>"#,
    )
    .unwrap();
    let item = Document::parse(
        r#"<Item><Growable/><Light/><Growable><ResourceGenerator>
             <ProducedResource identifier="crop" amount="9" maxitemcount="3"/></ResourceGenerator></Growable></Item>"#,
    )
    .unwrap();
    let find = |o: &Origin| {
        assert_eq!(o.item, "pot");
        o.find(item.root.children.iter()).cloned()
    };
    let mut g = Generator::load(&doc.root, &find, &mut Vec::new());
    let mut less = Default::default();
    let mut grown = Vec::new();
    for n in 1..=4 {
        g.step(&d, &mut s, &mut p, &mut less, n);
        grown.push(number(&d, &s, "crop", "pear"));
    }
    // Nothing, two, one more; then there are three.
    assert_eq!(grown, [0.0, 2.0, 3.0, 3.0]);
    let saved = g.save();
    assert_eq!(saved.children[0].attr("amount"), Some("1"));
    assert_eq!(saved.children[0].attr("upcomingamountsschedule"), None);
}

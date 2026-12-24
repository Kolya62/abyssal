// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Store tests with hand-written fixtures (`store.md` §16.1).

use abyssal_content::prefabs::price::ItemPrices;
use abyssal_core::random::MtRandom;
use abyssal_sim::EntityId;
use abyssal_xml::{Document, RawDocument, RawElement};

use super::*;

/// A priced fixture item from a `<Price>` snippet.
fn item(id: &str, tags: &str, categories: u32, price_xml: &str) -> StoreItem {
    let doc = Document::parse(&format!("<Item>{price_xml}</Item>")).unwrap();
    StoreItem {
        identifier: id.to_owned(),
        prefab: 0,
        uint_id: abyssal_content::prefabs::recipes::identifier_hash(id),
        tags: tags
            .split(',')
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect(),
        categories,
        prices: ItemPrices::parse(&doc.root, id),
    }
}

/// Fixture items shaped like the §14 sample (same base prices and ranges).
fn items() -> Vec<StoreItem> {
    vec![
        item(
            "fuelrod",
            "reactorfuel",
            1 << 7,
            r#"<Price baseprice="150" minavailable="2" maxavailable="5">
                 <Price storeidentifier="merchantoutpost"/></Price>"#,
        ),
        item(
            "oxygentank",
            "",
            1 << 5,
            r#"<Price baseprice="75" minavailable="10">
                 <Price storeidentifier="merchantoutpost"/>
                 <Price storeidentifier="merchantcity" multiplier="0.9" minavailable="15"/></Price>"#,
        ),
        item(
            "screwdriver",
            "tool",
            1 << 6,
            r#"<Price baseprice="10" minavailable="10"><Price storeidentifier="merchantoutpost"/></Price>"#,
        ),
        item(
            "revolverround",
            "ammo",
            1 << 4,
            r#"<Price baseprice="18" minavailable="12"><Price storeidentifier="merchantoutpost"/></Price>"#,
        ),
        item(
            "harpoongun",
            "weapon",
            1 << 4,
            r#"<Price baseprice="170" minavailable="1"><Price storeidentifier="merchantoutpost" multiplier="1.5"/>
                 <Price storeidentifier="merchantcity" multiplier="1.25" sold="false"/></Price>"#,
        ),
        item(
            "smg",
            "weapon",
            1 << 4,
            r#"<Price baseprice="585"><Price storeidentifier="merchantmilitary" minleveldifficulty="15"/></Price>"#,
        ),
        item(
            "rifleblueprint",
            "",
            1 << 14,
            r#"<Price baseprice="1000"><Price storeidentifier="merchantoutpost">
                 <Reputation faction="coalition" min="40"/></Price></Price>"#,
        ),
        item(
            "separatistuniform",
            "",
            1 << 6,
            r#"<Price baseprice="150" RequiredFaction="separatists"><Price storeidentifier="merchantoutpost"/></Price>"#,
        ),
        item(
            "clownmask",
            "",
            1 << 6,
            r#"<Price baseprice="50" canbespecial="false"><Price storeidentifier="merchantoutpost"/></Price>"#,
        ),
        item(
            "skillbook",
            "",
            1 << 14,
            r#"<Price baseprice="100" buyingpricemultiplier="2.5"><Price storeidentifier="merchantoutpost"/></Price>"#,
        ),
        item(
            "relic",
            "",
            1 << 10,
            r#"<Price baseprice="200" lifetimeavailable="3" minavailable="1" maxavailable="2">
                 <Price storeidentifier="merchantoutpost"/></Price>"#,
        ),
    ]
}

fn outpost_settings() -> StoreSettings {
    StoreSettings::default()
}

fn content() -> StoreContent {
    StoreContent::from_parts(
        items(),
        vec![
            (
                "Outpost".to_owned(),
                vec!["merchantoutpost".to_owned(), "merchantclown".to_owned()],
            ),
            (
                "uusi-turcu".to_owned(),
                vec!["merchantuusiturcu;merchantcity".to_owned()],
            ),
        ],
        vec![("Outpost".to_owned(), outpost_settings())],
    )
}

fn factions(rep: f32) -> Vec<FactionStanding> {
    vec![
        FactionStanding {
            identifier: "coalition".to_owned(),
            value: rep,
            min: -100,
            max: 100,
        },
        FactionStanding {
            identifier: "separatists".to_owned(),
            value: 0.0,
            min: -100,
            max: 100,
        },
    ]
}

fn store(key: &str, modifier: i32) -> StoreRecord {
    let mut s = StoreRecord::new(key, 5000);
    s.price_modifier = modifier;
    s
}

fn prices(content: &StoreContent, id: &str, rep: f32, s: &StoreRecord) -> (i32, i32) {
    let settings = outpost_settings();
    let f = factions(rep);
    let crew = CrewStats::default();
    let p = Pricing {
        settings: &settings,
        factions: &f,
        location_faction: Some("coalition"),
        shop_multiplier: 1.0,
        crew: &crew,
    };
    let it = content.item(id).unwrap();
    (p.buy_price(s, it, true), p.sell_price(s, it, true))
}

#[test]
fn worked_price_table() {
    // store.md §14.2.
    let c = content();
    let s = store("merchantoutpost", 0);
    let table: [(&str, [(i32, i32); 6]); 4] = [
        (
            "fuelrod",
            [
                (150, 45),
                (146, 46),
                (142, 47),
                (135, 49),
                (225, 22),
                (300, 1),
            ],
        ),
        (
            "oxygentank",
            [(75, 22), (73, 23), (71, 23), (67, 24), (112, 11), (150, 1)],
        ),
        (
            "screwdriver",
            [(10, 3), (9, 3), (9, 3), (9, 3), (15, 1), (20, 1)],
        ),
        (
            "revolverround",
            [(18, 5), (17, 5), (17, 5), (16, 5), (27, 2), (36, 1)],
        ),
    ];
    let reps = [0.0, 25.0, 50.0, 100.0, -50.0, -100.0];
    for (id, row) in table {
        for (rep, expected) in reps.iter().zip(row) {
            assert_eq!(prices(&c, id, *rep, &s), expected, "{id} at rep {rep}");
        }
    }
}

#[test]
fn modifier_specials_and_requested_goods() {
    let c = content();
    assert_eq!(
        prices(&c, "fuelrod", 0.0, &store("merchantoutpost", 5)),
        (157, 42)
    );
    assert_eq!(
        prices(&c, "fuelrod", 0.0, &store("merchantoutpost", -5)),
        (142, 47)
    );
    let mut s = store("merchantoutpost", 0);
    s.daily_specials.push("fuelrod".to_owned());
    assert_eq!(prices(&c, "fuelrod", 0.0, &s).0, 75);
    let settings = outpost_settings();
    let f = factions(0.0);
    let crew = CrewStats::default();
    let p = Pricing {
        settings: &settings,
        factions: &f,
        location_faction: Some("coalition"),
        shop_multiplier: 1.0,
        crew: &crew,
    };
    // Struck-through price without the deal.
    assert_eq!(p.buy_price(&s, c.item("fuelrod").unwrap(), false), 150);
    let mut r = store("merchantoutpost", 0);
    r.requested_goods.push("fuelrod".to_owned());
    assert_eq!(prices(&c, "fuelrod", 0.0, &r), (750, 90));
    assert_eq!(p.sell_price(&r, c.item("fuelrod").unwrap(), false), 45);
    // Buying multiplier 2.5 and ShopPriceMultiplier 0.5.
    assert_eq!(prices(&c, "skillbook", 0.0, &s).0, 250);
    let half = Pricing {
        shop_multiplier: 0.5,
        ..p
    };
    assert_eq!(half.buy_price(&s, c.item("skillbook").unwrap(), true), 125);
    // ShopPriceMultiplier does not change sell prices.
    assert_eq!(half.sell_price(&s, c.item("skillbook").unwrap(), true), 30);
}

#[test]
fn pooled_store_falls_through_to_the_city_pool() {
    // store.md §14.4 (reputation 0 → buy factor 1; the example's 0.9 is
    // the city multiplier).
    let c = content();
    let s = store("merchantuusiturcu;merchantcity", 0);
    assert_eq!(prices(&c, "oxygentank", 0.0, &s).0, 67);
    // Harpoon gun: the city entry is not sold; it sells for 0.3 × 212.
    assert_eq!(prices(&c, "harpoongun", 0.0, &s).1, 63);
    let settings = settings_default();
    let view = view_of(&settings, &[], 0.0);
    assert!(!can_buy(c.item("harpoongun").unwrap(), &s.key, &view));
    assert_eq!(display_name_key(&s.key, |_| false), "store");
    assert_eq!(
        display_name_key("merchantclown", |k| k == "storename.merchantclown"),
        "storename.merchantclown"
    );
}

#[test]
fn talents_and_nan_reputation() {
    let c = content();
    let s = store("merchantoutpost", 0);
    let settings = outpost_settings();
    let f = factions(10.0);
    let crew = CrewStats {
        members: vec![
            CrewMemberStats {
                current: vec![(StatType::StoreBuyMultiplierAffiliated, 0.1)],
                saved: vec![(StatType::StoreSellMultiplier, "all".to_owned(), 0.5)],
            },
            CrewMemberStats {
                current: vec![(StatType::StoreBuyMultiplier, 0.2)],
                saved: vec![(StatType::StoreBuyMultiplier, "tool".to_owned(), 0.5)],
            },
        ],
    };
    let p = Pricing {
        settings: &settings,
        factions: &f,
        location_faction: Some("coalition"),
        shop_multiplier: 1.0,
        crew: &crew,
    };
    // 150 × 0.99 (rep 10) = 148.5 × 0.9 (affiliated) × 0.8 (buy) = 106.92.
    assert_eq!(p.buy_price(&s, c.item("fuelrod").unwrap(), true), 106);
    // Screwdriver: × 0.5 more for the "tool" tag: 10 × .99 × .9 × .8 × .5.
    assert_eq!(p.buy_price(&s, c.item("screwdriver").unwrap(), true), 3);
    // Sell: 45 × 1.01 × 1.5 = 68.17.
    assert_eq!(p.sell_price(&s, c.item("fuelrod").unwrap(), true), 68);
    // A tie is not a positive affiliation: no affiliated discount.
    let tie = factions(0.0);
    let q = Pricing {
        factions: &tie,
        ..p
    };
    assert!(!q.affiliation_positive("coalition"));
    // A faction with max 0 makes the factor NaN: the price is 1.
    let broken = vec![FactionStanding {
        identifier: "coalition".to_owned(),
        value: 5.0,
        min: 0,
        max: 0,
    }];
    let n = Pricing {
        factions: &broken,
        crew: &CrewStats::default(),
        ..p
    };
    // 5 / 0 = inf → lerp gives −inf: the conversion makes it 1.
    assert_eq!(n.buy_price(&s, c.item("fuelrod").unwrap(), true), 1);
}

#[test]
fn reputation_effect_text_and_colour() {
    let settings = outpost_settings();
    let crew = CrewStats::default();
    let s = store("merchantoutpost", 0);
    let f50 = factions(50.0);
    let p = Pricing {
        settings: &settings,
        factions: &f50,
        location_faction: Some("coalition"),
        shop_multiplier: 1.0,
        crew: &crew,
    };
    assert_eq!(p.reputation_effect(&s, true), (-5, EffectColor::High));
    assert_eq!(p.reputation_effect(&s, false), (5, EffectColor::High));
    assert_eq!(effect_text(5), "+5%");
    let f30 = factions(-30.0);
    let q = Pricing {
        factions: &f30,
        ..p
    };
    assert_eq!(q.reputation_effect(&s, true), (30, EffectColor::Low));
    assert_eq!(q.reputation_effect(&s, false), (-30, EffectColor::Low));
    assert_eq!(effect_text(-30), "-30%");
    // A merchant faction overrides the location's.
    let mut clown = store("merchantclown", 0);
    clown.merchant_faction = "clowns".to_owned();
    assert_eq!(p.pricing_faction(&clown), Some("clowns"));
    assert_eq!(p.reputation_modifier(&clown, true), 1.0);
}

#[test]
fn store_settings_defaults() {
    let doc = Document::parse("<Outpost/>").unwrap();
    assert_eq!(
        StoreSettings::parse_type(&doc.root).min_reputation_modifier,
        1.0
    );
    let doc = Document::parse(r#"<T><Store maxreputationmodifier="0.2"/></T>"#).unwrap();
    let s = StoreSettings::parse_type(&doc.root);
    assert_eq!(
        (s.max_reputation_modifier, s.min_reputation_modifier),
        (0.2, 0.2)
    );
    let doc = Document::parse(r#"<T><Store sellpricemodifier="0.3"/></T>"#).unwrap();
    assert_eq!(
        StoreSettings::parse_type(&doc.root).min_reputation_modifier,
        0.1
    );
    let doc = Document::parse(
        r#"<T><Store maxreputationmodifier="0.1" minreputationmodifier="1.0" initialbalance="6000" dailyspecialscount="3"/></T>"#,
    )
    .unwrap();
    let s = StoreSettings::parse_type(&doc.root);
    assert_eq!(
        (
            s.min_reputation_modifier,
            s.initial_balance,
            s.daily_specials_count
        ),
        (1.0, 6000, 3)
    );
}

fn settings_default() -> StoreSettings {
    StoreSettings::default()
}

fn view_of<'a>(
    settings: &'a StoreSettings,
    keys: &'a [String],
    difficulty: f32,
) -> LocationView<'a> {
    LocationView {
        settings,
        type_keys: keys,
        difficulty,
        faction: Some("coalition"),
        secondary_faction: None,
        steps_since_visited: 0,
        extra_specials: 0,
        own_outpost: false,
    }
}

#[test]
fn purchase_requirements() {
    let c = content();
    let s = settings_default();
    let v = view_of(&s, &[], 12.0);
    let key = "merchantoutpost";
    // Reputation requirement for the location's faction: listed (the screen
    // disables it).
    assert!(can_buy(c.item("rifleblueprint").unwrap(), key, &v));
    // Required faction not at the location.
    assert!(!can_buy(c.item("separatistuniform").unwrap(), key, &v));
    let sec = LocationView {
        secondary_faction: Some("separatists"),
        ..v
    };
    assert!(can_buy(c.item("separatistuniform").unwrap(), key, &sec));
    // Level difficulty.
    let mil = "merchantmilitary";
    assert!(!can_buy(c.item("smg").unwrap(), mil, &v));
    assert!(can_buy(
        c.item("smg").unwrap(),
        mil,
        &view_of(&s, &[], 15.0)
    ));
    // A reputation requirement for a faction the location lacks.
    let other = LocationView {
        faction: Some("separatists"),
        ..v
    };
    assert!(!can_buy(c.item("rifleblueprint").unwrap(), key, &other));
}

fn outpost_keys() -> Vec<String> {
    vec!["merchantoutpost".to_owned(), "merchantclown".to_owned()]
}

#[test]
fn creating_stores_bounds_and_specials() {
    let c = content();
    let s = settings_default();
    let keys = outpost_keys();
    let v = view_of(&s, &keys, 12.0);
    for seed in 0..20 {
        let mut rng = MtRandom::from_u32(seed);
        let mut stores = LocationStores::default();
        create_stores(&mut stores, &v, &c, false, &mut rng);
        let records = stores.records.as_ref().unwrap();
        // The clown store exists even without stock.
        assert_eq!(records.len(), 2);
        let o = &records[0];
        assert_eq!(o.key, "merchantoutpost");
        assert_eq!(o.balance, 5000);
        assert!((-5..=5).contains(&o.price_modifier));
        let q = o.quantity("fuelrod");
        assert!((2..=5).contains(&q), "fuel rods {q}");
        assert_eq!(o.quantity("oxygentank"), 10);
        // Lifetime item: min(max, left) without a draw.
        assert_eq!(o.quantity("relic"), 2);
        assert!(o.stock_of("separatistuniform").is_none());
        assert_eq!(o.daily_specials.len(), 1);
        assert_ne!(o.daily_specials[0], "clownmask");
        assert_eq!(o.requested_goods.len(), 1);
        assert!(!o.is_special(&o.requested_goods[0]));
        assert!(records[1].stock.is_empty());
        assert!(records[1].daily_specials.is_empty());
        // The clown store requests any priced item that can be special.
        assert_eq!(records[1].requested_goods.len(), 1);
    }
    // Not forced: nothing changes.
    let mut rng = MtRandom::from_u32(1);
    let mut stores = LocationStores::default();
    create_stores(&mut stores, &v, &c, false, &mut rng);
    let before = stores.clone();
    create_stores(&mut stores, &v, &c, false, &mut rng);
    assert_eq!(before, stores);
    // No keys: no collection.
    let mut none = LocationStores::default();
    create_stores(&mut none, &view_of(&s, &[], 0.0), &c, false, &mut rng);
    assert!(none.records.is_none());
}

#[test]
fn unvisited_steps_fill_the_initial_stock() {
    let c = content();
    let s = settings_default();
    let keys = vec!["merchantoutpost".to_owned()];
    let v = LocationView {
        steps_since_visited: 2,
        ..view_of(&s, &keys, 12.0)
    };
    for seed in 0..20 {
        let mut stores = LocationStores::default();
        create_stores(&mut stores, &v, &c, false, &mut MtRandom::from_u32(seed));
        let q = stores.get("merchantoutpost").unwrap().quantity("fuelrod");
        assert!(q == 4 || q == 5, "{q}");
    }
}

#[test]
fn specials_with_extra_count_and_too_few_candidates() {
    let c = content();
    let s = StoreSettings {
        requested_goods_count: 3,
        ..settings_default()
    };
    let keys = vec!["merchantoutpost".to_owned()];
    let v = LocationView {
        extra_specials: 3,
        ..view_of(&s, &keys, 0.0)
    };
    let mut stores = LocationStores::default();
    let mut rng = MtRandom::from_u32(3);
    create_stores(&mut stores, &v, &c, false, &mut rng);
    let o = stores.get("merchantoutpost").unwrap();
    assert_eq!(o.daily_specials.len(), 4);
    assert_eq!(o.requested_goods.len(), 3);
    // Every special is distinct; requested goods are never specials.
    for r in &o.requested_goods {
        assert!(!o.is_special(r));
    }
    // A store with fewer candidates than expected regenerates each step.
    let tiny = StoreContent::from_parts(vec![items().remove(0)], vec![], vec![]);
    let mut stores = LocationStores::default();
    create_stores(&mut stores, &v, &tiny, false, &mut rng);
    let mut r = stores.get("merchantoutpost").unwrap().clone();
    assert_eq!(r.daily_specials.len(), 1);
    r.steps_since_specials_updated = 1;
    stores.records = Some(vec![r]);
    update_specials(&mut stores, &v, &tiny, &mut rng);
    assert_eq!(
        stores
            .get("merchantoutpost")
            .unwrap()
            .steps_since_specials_updated,
        0
    );
}

#[test]
fn updating_stores_per_world_step() {
    let c = content();
    let s = settings_default();
    let keys = outpost_keys();
    let v = view_of(&s, &keys, 12.0);
    let mut stores = LocationStores::default();
    let mut rng = MtRandom::from_u32(9);
    create_stores(&mut stores, &v, &c, false, &mut rng);
    {
        let o = stores.get_mut("merchantoutpost").unwrap();
        o.balance = 1000;
        o.stock_of_mut("fuelrod").unwrap().quantity = 2;
        o.stock_of_mut("oxygentank").unwrap().quantity = 30;
        o.stock.retain(|e| e.item != "screwdriver");
        o.stock.push(StockEntry {
            item: "smg".to_owned(),
            quantity: 3,
        });
    }
    {
        let k = stores.get_mut("merchantclown").unwrap();
        k.balance = 9000;
    }
    update_stores(&mut stores, &v, &c, false, &mut rng);
    let o = stores.get("merchantoutpost").unwrap();
    assert_eq!(o.balance, 1500);
    assert_eq!(o.quantity("fuelrod"), 3);
    // Over the cap: cut to the max.
    assert_eq!(o.quantity("oxygentank"), 10);
    assert_eq!(o.quantity("screwdriver"), 10);
    assert!(o.stock_of("smg").is_none());
    assert_eq!(o.stock.last().unwrap().item, "screwdriver");
    assert_eq!(o.steps_since_specials_updated, 1);
    assert_eq!(stores.get("merchantclown").unwrap().balance, 9000);
    // Recovery stops at the initial balance.
    stores.get_mut("merchantoutpost").unwrap().balance = 4900;
    update_stores(&mut stores, &v, &c, false, &mut rng);
    assert_eq!(stores.get("merchantoutpost").unwrap().balance, 5000);
    // Without records: only created when asked.
    let mut empty = LocationStores::default();
    update_stores(&mut empty, &v, &c, false, &mut rng);
    assert!(empty.records.is_none());
    update_stores(&mut empty, &v, &c, true, &mut rng);
    assert!(empty.has_stores());
}

#[test]
fn forced_rebuild_keeps_larger_quantities_and_drops_old_keys() {
    let c = content();
    let s = settings_default();
    let keys = outpost_keys();
    let v = view_of(&s, &keys, 12.0);
    let mut stores = LocationStores::default();
    let mut rng = MtRandom::from_u32(5);
    create_stores(&mut stores, &v, &c, false, &mut rng);
    stores
        .records
        .as_mut()
        .unwrap()
        .push(StoreRecord::new("merchantold", 1));
    {
        let o = stores.get_mut("merchantoutpost").unwrap();
        o.balance = 100;
        o.stock_of_mut("oxygentank").unwrap().quantity = 40;
    }
    let only_outpost = vec!["merchantoutpost".to_owned(), "merchantnew".to_owned()];
    let v2 = view_of(&s, &only_outpost, 12.0);
    create_stores(&mut stores, &v2, &c, true, &mut rng);
    let keys_now: Vec<&str> = stores.records().iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys_now, vec!["merchantoutpost", "merchantnew"]);
    let o = stores.get("merchantoutpost").unwrap();
    assert_eq!(o.balance, 5000);
    assert_eq!(o.quantity("oxygentank"), 40);
    // A mid-round type change: stores added while flagged are kept as is.
    assert!(!mark_type_changed(&mut stores, true));
    assert!(stores.rebuild_after_round);
    let v3 = view_of(&s, &keys, 12.0);
    update_stores(&mut stores, &v3, &c, false, &mut rng);
    // Updates add records only for the stored keys (not recomputed).
    assert!(stores.get("merchantclown").is_none());
    stores.keys.push("merchantclown".to_owned());
    update_stores(&mut stores, &v3, &c, false, &mut rng);
    let clown_before = stores.get("merchantclown").unwrap().clone();
    assert_eq!(
        stores.added_after_type_change,
        vec!["merchantclown".to_owned()]
    );
    round_end_rebuild(&mut stores, &v3, &c, &mut rng);
    assert!(!stores.rebuild_after_round);
    assert_eq!(stores.get("merchantclown").unwrap(), &clown_before);
    assert!(stores.added_after_type_change.is_empty());
    // Clearing keeps the lifetime data.
    stores.lifetime.set("merchantoutpost", "relic", 1);
    clear_stores(&mut stores);
    assert!(stores.records.is_none());
    assert_eq!(stores.lifetime.get("merchantoutpost", "relic"), Some(1));
}

#[test]
fn round_end_stock_and_lifetime() {
    let c = content();
    let mut stores = LocationStores {
        records: Some(vec![StoreRecord {
            stock: vec![
                StockEntry {
                    item: "fuelrod".to_owned(),
                    quantity: 5,
                },
                StockEntry {
                    item: "relic".to_owned(),
                    quantity: 1,
                },
                StockEntry {
                    item: "revolverround".to_owned(),
                    quantity: 12,
                },
            ],
            ..StoreRecord::new("merchantoutpost", 5000)
        }]),
        ..LocationStores::default()
    };
    stores.lifetime.set("merchantoutpost", "relic", 1);
    apply_round_trade(
        &mut stores,
        &c,
        &[(
            "merchantoutpost".to_owned(),
            vec![
                "fuelrod".to_owned(),
                "fuelrod".to_owned(),
                "relic".to_owned(),
                "weldingtool".to_owned(),
            ],
        )],
        &[(
            "merchantoutpost".to_owned(),
            vec![("revolverround".to_owned(), 10), ("relic".to_owned(), 5)],
        )],
    );
    let o = stores.get("merchantoutpost").unwrap();
    // Sold items return uncapped.
    assert_eq!(o.quantity("fuelrod"), 7);
    assert_eq!(o.quantity("revolverround"), 2);
    // Relic: sold back (left 1 → 2, qty min(2, min(2, 2)) = 2), then 5
    // bought: 0 left on the shelf, lifetime 2 − 2 = 0.
    assert_eq!(o.quantity("relic"), 0);
    assert_eq!(stores.lifetime.get("merchantoutpost", "relic"), Some(0));
}

fn trade_fixture() -> (
    StoreContent,
    LocationStores,
    StoreSettings,
    Vec<FactionStanding>,
) {
    let c = content();
    let stores = LocationStores {
        records: Some(vec![StoreRecord {
            stock: vec![
                StockEntry {
                    item: "fuelrod".to_owned(),
                    quantity: 5,
                },
                StockEntry {
                    item: "revolverround".to_owned(),
                    quantity: 12,
                },
                StockEntry {
                    item: "screwdriver".to_owned(),
                    quantity: 10,
                },
            ],
            ..StoreRecord::new("merchantoutpost", 5000)
        }]),
        ..LocationStores::default()
    };
    (c, stores, settings_default(), factions(0.0))
}

#[test]
fn purchase_and_sale_worked_example() {
    // store.md §14.3.
    let (c, mut stores, settings, f) = trade_fixture();
    let crew = CrewStats::without_talents(1);
    let p = Pricing {
        settings: &settings,
        factions: &f,
        location_faction: Some("coalition"),
        shop_multiplier: 1.0,
        crew: &crew,
    };
    let keys = vec!["merchantoutpost".to_owned()];
    let v = view_of(&settings, &keys, 12.0);
    let key = "merchantoutpost";
    let mut t = Trade::default();
    let avail = t.buy_availability(&stores, key, "fuelrod");
    assert!(t.change_crate(key, Tab::Buy, "fuelrod", 3, avail));
    assert!(!t.change_crate(key, Tab::Buy, "fuelrod", 3, avail));
    let avail = t.buy_availability(&stores, key, "revolverround");
    for _ in 0..10 {
        assert!(t.change_crate(key, Tab::Buy, "revolverround", 1, avail));
    }
    assert_eq!(t.crate_total(key, Tab::Buy, &stores, &c, &p), 630);
    let mut bank = 8000;
    let out = t
        .purchase(
            key,
            &mut stores,
            &v,
            &c,
            &p,
            false,
            7,
            &|_| false,
            &mut bank,
        )
        .unwrap();
    assert_eq!(bank, 7370);
    assert_eq!(out.money, vec![MoneyChange(-450), MoneyChange(-180)]);
    assert!(out.immediate.is_empty());
    assert_eq!(stores.get(key).unwrap().balance, 5630);
    assert!(t.crate_lines(key, Tab::Buy).is_empty());
    assert_eq!(t.buy_availability(&stores, key, "fuelrod"), 2);
    assert_eq!(t.cargo_quantity(key, "revolverround"), 10);
    // A second purchase of the same item merges (same immediate flag).
    t.change_crate(key, Tab::Buy, "fuelrod", 1, 2);
    t.purchase(
        key,
        &mut stores,
        &v,
        &c,
        &p,
        false,
        7,
        &|_| false,
        &mut bank,
    )
    .unwrap();
    assert_eq!(t.purchased[0].1.len(), 2);
    assert_eq!(t.purchased_quantity(key, "fuelrod"), 4);
    // Immediate lines are separate and delivered at once.
    t.change_crate(key, Tab::Buy, "screwdriver", 2, 10);
    let out = t
        .purchase(key, &mut stores, &v, &c, &p, true, 7, &|_| false, &mut bank)
        .unwrap();
    assert_eq!(out.immediate, vec![("screwdriver".to_owned(), 2, 7)]);
    // Unaffordable: nothing happens.
    t.change_crate(key, Tab::Buy, "screwdriver", 1, 10);
    let mut poor = 5;
    assert!(
        t.purchase(
            key,
            &mut stores,
            &v,
            &c,
            &p,
            false,
            7,
            &|_| false,
            &mut poor
        )
        .is_none()
    );
    assert_eq!(poor, 5);
    // Selling two welding-tool-like items (screwdrivers here: 3 each).
    let groups = vec![SellableGroup {
        item: "screwdriver".to_owned(),
        ids: vec![EntityId(100), EntityId(101), EntityId(102)],
    }];
    t.clear_crate(key, Tab::Buy);
    assert!(t.change_crate(key, Tab::Sell, "screwdriver", 2, 3));
    let balance = stores.get(key).unwrap().balance;
    let bank_before = bank;
    let out = t
        .sell(key, Tab::Sell, &mut stores, &c, &p, &groups, &mut bank)
        .unwrap();
    assert_eq!(out.removed, vec![EntityId(100), EntityId(101)]);
    assert_eq!(bank, bank_before + 6);
    assert_eq!(stores.get(key).unwrap().balance, balance - 6);
    assert!(t.is_sold(EntityId(101)));
    // Round end: sold items back, purchases out of the stock.
    t.end_round(&mut stores, &c, true);
    let o = stores.get(key).unwrap();
    assert_eq!(o.quantity("fuelrod"), 1);
    assert_eq!(o.quantity("revolverround"), 2);
    // 10 − 2 bought + 2 sold back.
    assert_eq!(o.quantity("screwdriver"), 10);
    assert!(t.sold.is_empty());
    // Next round start: only the cargo lines are delivered.
    let cargo = t.take_cargo();
    assert_eq!(
        cargo,
        vec![
            ("fuelrod".to_owned(), 4, 7),
            ("revolverround".to_owned(), 10, 7)
        ]
    );
    assert!(t.purchased.is_empty());
}

#[test]
fn sell_checks_the_store_balance() {
    let (c, mut stores, settings, f) = trade_fixture();
    let crew = CrewStats::default();
    let p = Pricing {
        settings: &settings,
        factions: &f,
        location_faction: Some("coalition"),
        shop_multiplier: 1.0,
        crew: &crew,
    };
    let key = "merchantoutpost";
    stores.get_mut(key).unwrap().balance = 50;
    let groups = vec![
        SellableGroup {
            item: "fuelrod".to_owned(),
            ids: vec![EntityId(1), EntityId(2)],
        },
        SellableGroup {
            item: "screwdriver".to_owned(),
            ids: vec![EntityId(3)],
        },
    ];
    let mut t = Trade::default();
    t.change_crate(key, Tab::SellSub, "screwdriver", 1, 1);
    t.change_crate(key, Tab::SellSub, "fuelrod", 2, 2);
    // Total 3 + 90 > 50: nothing.
    let mut bank = 0;
    assert!(
        t.sell(key, Tab::SellSub, &mut stores, &c, &p, &groups, &mut bank)
            .is_none()
    );
    // 45 + 3 ≤ 50 passes the total check; then per line.
    t.change_crate(key, Tab::SellSub, "fuelrod", -1, 2);
    stores.get_mut(key).unwrap().balance = 47;
    assert!(
        t.sell(key, Tab::SellSub, &mut stores, &c, &p, &groups, &mut bank)
            .is_none()
    );
    stores.get_mut(key).unwrap().balance = 48;
    let out = t
        .sell(key, Tab::SellSub, &mut stores, &c, &p, &groups, &mut bank)
        .unwrap();
    assert_eq!(out.removed, vec![EntityId(3), EntityId(1)]);
    assert_eq!(bank, 48);
    assert_eq!(stores.get(key).unwrap().balance, 0);
}

#[test]
fn crate_limits() {
    let mut t = Trade::default();
    assert!(t.change_crate("s", Tab::Buy, "a", 100, 1000));
    assert!(!t.change_crate("s", Tab::Buy, "a", 1, 1000));
    assert!(t.change_crate("s", Tab::Buy, "a", -100, 1000));
    assert!(t.crate_lines("s", Tab::Buy).is_empty());
    assert!(!t.change_crate("s", Tab::Buy, "a", -1, 1000));
    // Sell crates have no 100 limit, only the available count.
    assert!(t.change_crate("s", Tab::Sell, "a", 150, 150));
    t.clamp_sell_crate("s", Tab::Sell, &|_| 20);
    assert_eq!(t.crate_quantity("s", Tab::Sell, "a"), 20);
}

fn facts(id: u16, item: &str, place: ItemPlace) -> ItemFacts {
    ItemFacts {
        id: EntityId(id),
        item: item.to_owned(),
        condition_percent: 100.0,
        disallow_selling: false,
        spawned_in_non_player: false,
        allow_selling_spawned: false,
        containers: Vec::new(),
        contents: Vec::new(),
        removes_contents_on_deconstruct: false,
        place,
    }
}

fn in_sub() -> ItemPlace {
    ItemPlace::Sub {
        attached: false,
        connected_wire: false,
        interactable: true,
    }
}

#[test]
fn sellable_rules() {
    let mut c_items = items();
    c_items.push(item("artifact", "", 1 << 10, r#"<Price baseprice="100"/>"#));
    c_items.last_mut().unwrap().prices.allow_selling_when_broken = true;
    c_items.push(item("toolbox", "", 1 << 6, r#"<Price baseprice="20"/>"#));
    let c = StoreContent::from_parts(c_items, vec![], vec![]);
    let mut list = vec![
        facts(1, "fuelrod", in_sub()),
        facts(2, "fuelrod", in_sub()),
        facts(3, "artifact", in_sub()),
        facts(4, "screwdriver", in_sub()),
        facts(5, "unpriced", in_sub()),
        facts(6, "toolbox", in_sub()),
        facts(7, "screwdriver", in_sub()),
        facts(8, "oxygentank", in_sub()),
    ];
    list[1].condition_percent = 89.0;
    list[2].condition_percent = 10.0;
    list[3].spawned_in_non_player = true;
    list[5].contents = vec![EntityId(7)];
    list[6].containers = vec![ContainerFacts {
        draws_inventory: true,
        accessible: true,
        dont_sell: false,
        interactable: true,
        in_equipment_slot: false,
    }];
    // A hidden container (circuit box style).
    list[7].containers = vec![ContainerFacts {
        draws_inventory: false,
        accessible: true,
        ..ContainerFacts::default()
    }];
    let none = |_: EntityId| false;
    let g = sellable_groups(&list, true, &c, &none, false);
    let names: Vec<(&str, usize)> = g.iter().map(|g| (g.item.as_str(), g.ids.len())).collect();
    // Toolbox with a sellable screwdriver inside: sell the contents first.
    assert_eq!(
        names,
        vec![("fuelrod", 1), ("artifact", 1), ("screwdriver", 1)]
    );
    // Once the screwdriver is sold, the toolbox can go.
    let sold = |id: EntityId| id == EntityId(7);
    let g = sellable_groups(&list, true, &c, &sold, false);
    assert!(g.iter().any(|g| g.item == "toolbox"));
    assert!(!g.iter().any(|g| g.item == "screwdriver"));
    // A sub item is not on the inventory tab.
    assert!(sellable_groups(&list, false, &c, &none, false).is_empty());
    // Player's own outpost: outpost items can be sold.
    let g = sellable_groups(&list[3..4], true, &c, &none, true);
    assert_eq!(g.len(), 1);
}

#[test]
fn equipment_slot_rules() {
    let c = content();
    let worn_suit = facts(
        1,
        "oxygentank",
        ItemPlace::Character {
            slots: 32,
            allowed: vec![32],
        },
    );
    let worn_headset = facts(
        2,
        "screwdriver",
        ItemPlace::Character {
            slots: 64,
            allowed: vec![1, 64],
        },
    );
    let in_bag = facts(
        3,
        "fuelrod",
        ItemPlace::Character {
            slots: 256,
            allowed: vec![1, 256],
        },
    );
    let mut in_worn_container = facts(
        4,
        "revolverround",
        ItemPlace::Character {
            slots: 0,
            allowed: vec![1],
        },
    );
    in_worn_container.containers = vec![ContainerFacts {
        draws_inventory: true,
        accessible: true,
        interactable: true,
        dont_sell: false,
        in_equipment_slot: true,
    }];
    let g = sellable_groups(
        &[worn_suit, worn_headset, in_bag, in_worn_container],
        false,
        &c,
        &|_| false,
        false,
    );
    let names: Vec<&str> = g.iter().map(|g| g.item.as_str()).collect();
    assert_eq!(names, vec!["oxygentank", "fuelrod"]);
}

const SAVED_LOCATION: &str = r#"<location type="Outpost" StepsSinceSpecialsUpdated="2" i="0">
  <Level seed="x" />
  <store identifier="merchantoutpost" MerchantFaction="" balance="5200" pricemodifier="-3" extra="kept">
    <stock id="fuelrod" qty="4" />
    <stock id="mystery" qty="2" />
    <stock id="oxygentank" qty="0" />
    <dailyspecials>
      <item id="fuelrod" />
    </dailyspecials>
    <requestedgoods>
      <item id="screwdriver" />
    </requestedgoods>
    <note text="unknown child" />
  </store>
  <store identifier="merchantoutpost" balance="1" />
  <store balance="1" />
  <lifetimestock>
    <store identifier="merchantoutpost">
      <item id="relic" left="1" />
    </store>
  </lifetimestock>
</location>"#;

#[test]
fn save_round_trip() {
    let doc = RawDocument::parse(SAVED_LOCATION).unwrap();
    let el = &doc.root;
    let stores_el: Vec<_> = el
        .elements()
        .map(|(_, e)| e.clone())
        .filter(|e| e.is("store"))
        .collect();
    let life: Vec<_> = el
        .elements()
        .map(|(_, e)| e.clone())
        .filter(|e| e.is("lifetimestock"))
        .collect();
    let mut issues = Vec::new();
    let mut stores = read_location_stores(&stores_el, &life, 5000, Some(2), &mut issues);
    assert_eq!(issues.len(), 1, "duplicate store");
    assert_eq!(stores.records().len(), 1);
    let r = &stores.records()[0];
    assert_eq!(
        (r.balance, r.price_modifier, r.steps_since_specials_updated),
        (5200, -3, 2)
    );
    // qty 0 dropped on load.
    assert_eq!(r.stock.len(), 2);
    assert_eq!(stores.lifetime.get("merchantoutpost", "relic"), Some(1));
    assert_eq!(stores.keys, vec!["merchantoutpost".to_owned()]);
    // After load with content: unknown ids dropped, missing keys created.
    let c = content();
    let s = settings_default();
    let keys = outpost_keys();
    let v = view_of(&s, &keys, 12.0);
    apply_loaded(&mut stores, &v, &c, &mut MtRandom::from_u32(1));
    let r = stores.get("merchantoutpost").unwrap();
    assert_eq!(r.stock.len(), 1);
    assert!(stores.get("merchantclown").is_some());
    assert_eq!(stores.keys.len(), 2);
    // Write: unknown attributes and children kept, 1.15.40.0 names.
    let out = write_location_stores(&stores);
    assert_eq!(out.len(), 3);
    let first = &out[0];
    assert_eq!(first.attr("extra"), Some("kept"));
    assert_eq!(first.attr("Identifier"), Some("merchantoutpost"));
    assert_eq!(first.attr("StepsSinceSpecialsUpdated"), Some("2"));
    assert!(first.child("note").is_some());
    let mut doc2 = RawDocument::bare(RawElement::new("location"));
    for e in out {
        doc2.root.push(e);
    }
    let text = doc2.write();
    let back = RawDocument::parse(&text).unwrap();
    let s2: Vec<_> = back
        .root
        .elements()
        .map(|(_, e)| e.clone())
        .filter(|e| e.is("store"))
        .collect();
    let l2: Vec<_> = back
        .root
        .elements()
        .map(|(_, e)| e.clone())
        .filter(|e| e.is("lifetimestock"))
        .collect();
    let again = read_location_stores(&s2, &l2, 5000, None, &mut Vec::new());
    assert_eq!(again.records().len(), 2);
    assert_eq!(again.records()[0].stock, stores.records()[0].stock);
    assert_eq!(
        again.records()[0].daily_specials,
        vec!["fuelrod".to_owned()]
    );
    assert_eq!(again.records()[1], {
        let mut r = stores.records()[1].clone();
        r.source = again.records()[1].source.clone();
        r
    });
    assert_eq!(again.lifetime.get("merchantoutpost", "relic"), Some(1));
}

#[test]
fn cargo_round_trip() {
    use abyssal_formats::save::session::{Cargo, CargoItem};
    let cargo = Cargo {
        items: vec![
            CargoItem {
                id: "fuelrod".to_owned(),
                qty: 3,
                store_id: "merchantoutpost".to_owned(),
                deliver_immediately: false,
                buyer: 4,
                ..CargoItem::default()
            },
            CargoItem {
                id: "screwdriver".to_owned(),
                qty: 1,
                store_id: "merchant".to_owned(),
                deliver_immediately: true,
                buyer: 0,
                ..CargoItem::default()
            },
        ],
        ..Cargo::default()
    };
    let mut t = Trade::from_cargo(&cargo);
    assert!(t.purchased[1].1[0].delivered);
    assert_eq!(t.to_cargo(), cargo);
    assert_eq!(t.take_cargo(), vec![("fuelrod".to_owned(), 3, 4)]);
    assert!(t.to_cargo().items.is_empty());
}

/// What the outpost lacks costs more, of what it has plenty the store has
/// as much as it can (Home & Harbor).
#[test]
fn the_state_of_the_outpost_changes_prices_and_stock() {
    use abyssal_content::home_harbor::economy::PriceChange;
    let c = content();
    let rod = c.item("fuelrod").unwrap();
    let change = |multiplier, plenty| PriceChange {
        tags: rod.tags.clone(),
        multiplier,
        plenty,
    };
    assert!(!rod.tags.is_empty());
    let mut s = store("merchantoutpost", 0);
    s.market = vec![change(2.0, false)].into();
    assert_eq!(prices(&c, "fuelrod", 0.0, &s), (300, 90));
    s.market = vec![change(2.0, false), change(0.25, false)].into();
    assert_eq!(prices(&c, "fuelrod", 0.0, &s).0, 75);
    let tank = prices(&c, "oxygentank", 0.0, &store("merchantoutpost", 0));
    assert_eq!(prices(&c, "oxygentank", 0.0, &s), tank);

    let settings = outpost_settings();
    let keys = ["merchantoutpost".to_owned()];
    let view = LocationView {
        settings: &settings,
        type_keys: &keys,
        difficulty: 100.0,
        faction: Some("coalition"),
        secondary_faction: None,
        steps_since_visited: 0,
        extra_specials: 0,
        own_outpost: false,
    };
    let most = rod.price_info("merchantoutpost").unwrap().max;
    let mut stores = LocationStores::default();
    stores.set_market(vec![change(1.0, true)]);
    for seed in 0..20 {
        let mut rng = MtRandom::from_u32(seed);
        create_stores(&mut stores, &view, &c, true, &mut rng);
        let s = stores.get("merchantoutpost").unwrap();
        assert_eq!(s.quantity("fuelrod"), most);
        assert_eq!(s.market.len(), 1);
    }
}

/// The shop at a workstation of one's own outpost: its own price first,
/// then the lowest of the other merchants, and always the best of friends
/// (`docs/specs/home-harbor/08-devices.md` §8).
#[test]
fn a_shop_of_ones_own_takes_the_best_prices() {
    let mut goods = items();
    goods.push(item(
        "bandage",
        "",
        1 << 5,
        r#"<Price baseprice="100"><Price storeidentifier="mine" multiplier="3"/>
             <Price storeidentifier="merchantcity" multiplier="0.5"/></Price>"#,
    ));
    let c = StoreContent::from_parts(goods, vec![], vec![]);
    let s = settings_default();
    let mut rng = MtRandom::new(5).unwrap();
    let key = "mine;merchantoutpost;merchantcity;merchantmilitary";
    let v = LocationView {
        own_outpost: true,
        ..view_of(&s, &[], 0.0)
    };
    let mut stores = LocationStores::default();
    own_shop::open(&mut stores, key, &v, &c, &mut rng);
    let shop = stores.get(key).expect("a shop").clone();
    assert!(own_shop::is(&shop));
    let from = |i: &str| shop.price_key(i).to_owned();
    // The city has it cheaper; its harpoon guns are not for sale.
    assert_eq!(from("oxygentank"), "merchantcity");
    assert_eq!(from("harpoongun"), "merchantoutpost");
    // Its own price wins, however high.
    assert_eq!(from("bandage"), key);
    let pay = |rep: f32| {
        let f = factions(rep);
        let crew = CrewStats::default();
        let pricing = Pricing {
            settings: &s,
            factions: &f,
            location_faction: Some("coalition"),
            shop_multiplier: 1.0,
            crew: &crew,
        };
        let tank = c.item("oxygentank").unwrap();
        let buys = pricing.reputation_modifier(&shop, true);
        (pricing.buy_price(&shop, tank, false), buys)
    };
    assert_eq!(pay(-80.0), pay(80.0), "a friend whatever others think");
    assert!((pay(0.0).1 - (1.0 - s.max_reputation_modifier)).abs() < 1e-6);
    // The military sells here only where it is dangerous enough.
    assert_eq!(shop.quantity("smg"), 0);
    let there = LocationView {
        difficulty: 20.0,
        ..v
    };
    update_stores(&mut stores, &there, &c, false, &mut rng);
    assert_eq!(
        stores.get(key).unwrap().price_key("smg"),
        "merchantmilitary"
    );
    assert!(stores.get(key).unwrap().stock_of("smg").is_some());
    // It stays when the shops are made anew, unless the outpost is lost.
    create_stores(&mut stores, &there, &c, true, &mut rng);
    assert!(stores.get(key).is_some());
    let lost = LocationView {
        own_outpost: false,
        ..there
    };
    create_stores(&mut stores, &lost, &c, true, &mut rng);
    assert!(stores.get(key).is_none());
}

/// A shop that was there before keeps its goods and money.
#[test]
fn an_old_shop_becomes_ones_own() {
    let c = content();
    let s = settings_default();
    let mut rng = MtRandom::new(6).unwrap();
    let v = LocationView {
        own_outpost: true,
        ..view_of(&s, &[], 0.0)
    };
    let mut stores = LocationStores::default();
    let mut old = StoreRecord::new("merchantoutpost", 77);
    old.stock.push(StockEntry {
        item: "oxygentank".into(),
        quantity: 3,
    });
    stores.records = Some(vec![old]);
    own_shop::open(&mut stores, "merchantoutpost", &v, &c, &mut rng);
    let shop = stores.get("merchantoutpost").expect("a shop");
    assert!(own_shop::is(shop) && shop.balance == 77);
    assert_eq!(shop.quantity("oxygentank"), 3);
    assert!(shop.stock.len() > 1, "and has more now");
    // The kind is saved.
    let saved = write_location_stores(&stores);
    assert_eq!(saved[0].attr("CustomStoreType"), Some("workstation"));
}

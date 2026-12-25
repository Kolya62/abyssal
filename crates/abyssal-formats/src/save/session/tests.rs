// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests: `docs/specs/save-format.md` §13.

use super::*;
use crate::save::archive::SaveArchive;
use crate::save::write::write_archive;
use crate::save::{Entry, read_entries};
use abyssal_xml::RawElement;

const FIXTURE: &str = include_str!("../../../tests/fixtures/session_full.xml");

/// The fixture as the original writes it: BOM, LF, no final line break.
fn full() -> String {
    format!("\u{feff}{}", FIXTURE.trim_end())
}

fn parse(text: &str) -> (Session, Vec<Issue>) {
    Session::parse(text.as_bytes()).expect("session parses")
}

fn write(s: &Session) -> String {
    String::from_utf8(s.to_bytes()).expect("UTF-8")
}

fn campaign(s: &Session) -> &Campaign {
    s.campaign.as_ref().expect("campaign")
}

fn campaign_mut(s: &mut Session) -> &mut Campaign {
    s.campaign.as_mut().expect("campaign")
}

/// D1: every value of the minimal full session.
#[test]
fn d1_minimal_session() {
    let (s, issues) = parse(&full());
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(s.save_time, 1_766_300_000);
    assert_eq!(s.current_location, "LocationName.test.1");
    assert_eq!(s.current_location_name_format_index, 2);
    assert_eq!(s.location_type, "outpost");
    assert_eq!(s.next_level_type, "LocationConnection");
    assert!(!s.is_multiplayer);
    assert_eq!(s.version, TARGET_VERSION);
    assert_eq!(s.submarine, "Tug");
    assert_eq!(s.map_seed.as_deref(), Some("seed1"));
    assert_eq!(s.content_packages, ["Vanilla", "Pipe|Mod"]);
    assert_eq!(s.respawn_mode, "None");
    assert_eq!(s.owned_submarines.len(), 1);
    assert_eq!(s.owned_submarines[0].name, "Tug");
    assert!(s.permadeaths.is_empty());

    let c = campaign(&s);
    assert!(c.purchased_hull_repairs && !c.purchased_lost_shuttles && !c.cheats_enabled);
    let st = &c.settings.settings;
    assert_eq!(st.preset_name, "");
    assert!(!st.tutorial_enabled && st.radiation_enabled && st.show_husk_warning);
    assert_eq!(st.max_mission_count, 3);
    assert_eq!(st.start_item_set, "hard");
    assert_eq!(st.crew_vitality_multiplier, 1.1);
    assert_eq!(st.oxygen_multiplier, 0.4);
    assert_eq!(c.stats.total_play_time, 123.5);
    assert_eq!(c.stats.total_passed_levels, 4);
    assert!(c.stats.diving_suit_warning_shown);
    assert_eq!(c.event_manager.queued, ["setone", "settwo"]);
    let ev = &c.event_log.events[0];
    assert_eq!(
        (ev.identifier.as_str(), ev.state.as_str()),
        ("eventa", "Completed")
    );
    assert_eq!(ev.entries[0].text, "Done & dusted");
    assert_eq!(c.unlocked_recipes[0].identifier, "widget");
    assert_eq!(c.unlocked_recipes[0].team, "Team1");

    let pet = &c.creatures.list[0];
    assert_eq!(pet.species_name, "petling");
    assert_eq!(pet.seed, "77");
    assert_eq!(pet.team, "FriendlyNPC");
    assert_eq!(pet.save_position, Some([10.5, -3.0]));
    assert_eq!(pet.save_submarine.as_deref(), Some("Tug"));
    assert_eq!(pet.owner_hash, Some(42));
    assert_eq!(pet.controller_id, None);
    let pb = pet.pet.as_ref().expect("pet behaviour");
    assert_eq!((pb.hunger, pb.happiness), (20.0, 80.25));
    assert_eq!(pet.health.as_ref().expect("health").limbs.len(), 1);

    let ch = &c.crew.characters[0];
    assert_eq!(ch.name, "Ann Test");
    assert_eq!(ch.species_name, "human");
    assert_eq!(ch.salary, 1500);
    assert_eq!(ch.experience_points, 250);
    assert_eq!(ch.additional_talent_points, 1);
    assert!(ch.start_items_given);
    assert_eq!(ch.personality.as_deref(), Some("calm"));
    assert_eq!(ch.refund_points, 2);
    assert_eq!(ch.last_reward_distribution, -1);
    let head = ch.head.as_ref().expect("head");
    assert_eq!(head.tags, ["female", "head2"]);
    assert_eq!(head.hair_index, 3);
    assert_eq!(head.beard_index, -1);
    assert_eq!(head.face_attachment_index, 1);
    assert_eq!(head.skin_color, [200, 150, 120, 255]);
    assert_eq!(head.facial_hair_color, [0; 4]);
    assert_eq!(ch.missions_completed_since_death, 1);
    assert_eq!(ch.hull, Some(12));
    assert_eq!(ch.crew_list_index, 0);
    assert!(ch.last_controlled);
    let job = ch.job.as_ref().expect("job");
    assert_eq!(
        (job.name.as_str(), job.identifier.as_str()),
        ("Mechanic", "mechanic")
    );
    assert_eq!(job.skills[0].level, 55.5);
    assert_eq!(job.skills[1].level, 0.00001);
    let stat = &ch.saved_stats.stats[0];
    assert_eq!(stat.stat_type, "MaximumHealthMultiplier");
    assert_eq!((stat.identifier.as_str(), stat.value), ("talent.a", 0.1));
    assert!(!stat.remove_on_death);
    assert_eq!(ch.talents.version, Some(TARGET_VERSION));
    assert_eq!(ch.talents.talents[0].identifier, "talenta");
    assert!(ch.talents.talents[0].resettable);
    let inv = ch.inventory.as_ref().expect("inventory");
    assert_eq!(inv.items.len(), 2);
    assert_eq!(inv.items[0].identifier(), "toolbelt");
    assert_eq!(inv.items[0].id(), Some(20));
    assert_eq!(inv.items[0].slots, [7]);
    assert_eq!(inv.items[0].inventories[0].items[0].identifier(), "wrench");
    assert_eq!(inv.items[1].slots, [3, 4]);
    let h = ch.health.as_ref().expect("health");
    assert_eq!(h.severed_joints, [2, 5]);
    assert_eq!(h.afflictions[0].identifier, "psychosis");
    assert_eq!(h.afflictions[0].strength, 12.5);
    assert_eq!(h.limbs[0].index, 0);
    assert_eq!(h.limbs[0].afflictions[0].identifier, "burn");
    assert_eq!(h.limbs.len(), 2);
    let o = &ch.orders.as_ref().expect("orders").orders[0];
    assert_eq!(
        (o.id.as_str(), o.priority, o.target_type),
        ("fixleaks", 3, 1)
    );
    assert_eq!(o.order_giver, Some(42));
    assert!(o.on_main_sub);
    let t = o.target.as_ref().expect("target");
    assert_eq!((t.hull_id, t.position), (Some(12), [1.5, 2.0]));

    let m = &c.metadata;
    assert_eq!(m.get("flag.one"), Some(&MetaValue::Bool(true)));
    assert_eq!(m.get("count"), Some(&MetaValue::Int(7)));
    assert_eq!(
        m.get("reputation.faction.x"),
        Some(&MetaValue::Float(12.75))
    );
    assert_eq!(m.get("note"), Some(&MetaValue::String("hello".into())));
    assert_eq!(
        m.get("last.event"),
        Some(&MetaValue::Identifier("eventa".into()))
    );
    assert_eq!(m.get("upgrade.a.b"), Some(&MetaValue::Int(2)));
    assert_eq!(c.map.version(), Some(TARGET_VERSION));
    let cargo = &c.cargo.items[0];
    assert_eq!(
        (cargo.id.as_str(), cargo.qty, cargo.store_id.as_str()),
        ("widget", 2, "merchant")
    );
    assert_eq!(cargo.buyer, 42);
    let up = &c.upgrades.pending[0];
    assert_eq!(
        (up.category.as_str(), up.prefab.as_str(), up.level),
        ("hull", "armor", 1)
    );
    assert_eq!((c.wallet.balance, c.wallet.reward_distribution), (5000, 0));
}

/// D2: X and S value forms are both read; changed values are written in
/// the attribute's own path.
#[test]
fn d2_value_formats() {
    let text = full()
        .replace(
            "divingsuitwarningshown=\"true\"",
            "divingsuitwarningshown=\"True\"",
        )
        .replace("level=\"55.5\"", "level=\"INF\"")
        .replace("strength=\"12.5\"", "strength=\"Infinity\"")
        .replace("hunger=\"20\"", "hunger=\"-0\"");
    let (mut s, issues) = parse(&text);
    assert!(issues.is_empty(), "{issues:?}");
    let c = campaign_mut(&mut s);
    assert!(c.stats.diving_suit_warning_shown);
    let ch = &mut c.crew.characters[0];
    assert_eq!(ch.job.as_ref().expect("job").skills[0].level, f32::INFINITY);
    assert_eq!(
        ch.health.as_ref().expect("health").afflictions[0].strength,
        f32::INFINITY
    );
    let hunger = c.creatures.list[0].pet.as_ref().expect("pet").hunger;
    assert!(hunger == 0.0 && hunger.is_sign_negative());
    assert_eq!(write(&s), text, "unchanged values keep their text");

    let c = campaign_mut(&mut s);
    c.stats.total_play_time = 1e20;
    c.stats.diving_suit_warning_shown = false;
    let ch = &mut c.crew.characters[0];
    ch.job.as_mut().expect("job").skills[1].level = f32::NEG_INFINITY;
    ch.health.as_mut().expect("health").afflictions[0].strength = 0.00001;
    ch.health.as_mut().expect("health").severed_joints = vec![1];
    ch.head.as_mut().expect("head").hair_color = [1, 2, 3, 4];
    c.creatures.list[0].pet.as_mut().expect("pet").happiness = 1e9;
    c.creatures.list[0].save_position = Some([-0.0, 0.1]);
    c.settings.settings.shop_price_multiplier = 0.00001;
    c.metadata
        .set("reputation.faction.x", MetaValue::Float(f32::INFINITY));
    c.metadata.set("flag.one", MetaValue::Bool(false));
    let out = write(&s);
    for expected in [
        "totalplaytime=\"1E+20\"",
        "divingsuitwarningshown=\"false\"",
        "level=\"-INF\"",
        "strength=\"1E-05\"",
        "severedjoints=\"1\"",
        "haircolor=\"1,2,3,4\"",
        "happiness=\"1E+09\"",
        "saveposition=\"-0,0.1\"",
        "ShopPriceMultiplier=\"1E-05\"",
        "value=\"Infinity\"",
        "value=\"False\"",
    ] {
        assert!(out.contains(expected), "missing {expected}");
    }
}

/// D3: the three name-case rules of §4.4.
#[test]
fn d3_name_case() {
    let text = full()
        .replace("<ownedsubmarines>", "<OwnedSubmarines>")
        .replace("</ownedsubmarines>", "</OwnedSubmarines>")
        .replace("<Metadata>", "<METADATA>")
        .replace("</Metadata>", "</METADATA>")
        .replace("<Data key=\"count\"", "<DATA key=\"count\"")
        .replace(
            "<health severedjoints=\"\">\n          <LimbHealth i=\"0\" />\n        </health>",
            "<Health severedjoints=\"\" />",
        );
    let (s, _) = parse(&text);
    assert!(s.owned_submarines.is_empty(), "exact name only");
    let c = campaign(&s);
    assert_eq!(c.metadata.get("count"), Some(&MetaValue::Int(7)));
    assert!(c.creatures.list[0].health.is_none(), "exact child name");
    let out = write(&s);
    assert!(
        out.contains("<Health severedjoints=\"\" />"),
        "kept as unknown data"
    );
    assert!(out.contains("<OwnedSubmarines>"), "kept as unknown data");
}

const LEGACY: &str = "<Gamesession version=\"1.13.4.0\" submarine=\"Tug\" selectedcontentpackages=\"Mods/Old/filelist.xml\">\n  <gamemode money=\"300\">\n    <pets />\n    <crew>\n      <Character name=\"B\" speciesname=\"human\" gender=\"Male\" headspriteid=\"3\">\n        <Talents version=\"1.13.4.0\" />\n      </Character>\n      <activeorders />\n    </crew>\n    <map version=\"1.13.4.0\" />\n    <pendingupgrades>\n      <PendingUpgrade category=\"c\" prefab=\"p\" level=\"2\" />\n    </pendingupgrades>\n  </gamemode>\n</Gamesession>";

/// D4: legacy forms load and are written in the current form.
#[test]
fn d4_legacy_forms() {
    let (s, _) = parse(LEGACY);
    assert_eq!(s.content_packages, ["Old"]);
    let c = campaign(&s);
    assert_eq!(c.wallet.balance, 300);
    assert_eq!(c.upgrades.pending[0].level, 2);
    assert!(c.crew.legacy_active_orders.is_some());
    assert_eq!(
        c.crew.characters[0].head.as_ref().expect("head").tags,
        ["male", "head3"]
    );
    let out = write(&s);
    for gone in [
        "<gamemode",
        "money=",
        "<pets",
        "<activeorders",
        "gender=",
        "headspriteid=",
        "selectedcontentpackages=",
    ] {
        assert!(!out.contains(gone), "{gone} still written:\n{out}");
    }
    for present in [
        "<SinglePlayerCampaign",
        "<creatures />",
        "tags=\"male,head3\"",
        "selectedcontentpackagenames=\"Old\"",
        "<Wallet balance=\"300\" rewarddistribution=\"0\" />",
        "<upgrademanager>\n      <PendingUpgrades>\n        <PendingUpgrade category=\"c\" prefab=\"p\" level=\"2\" />\n      </PendingUpgrades>\n    </upgrademanager>",
    ] {
        assert!(out.contains(present), "missing {present}:\n{out}");
    }
    // Written in the original's child order.
    let order: Vec<usize> = [
        "<campaignsettings",
        "<stats",
        "<eventmanager",
        "<eventlog",
        "<creatures",
        "<crew>",
        "<Metadata",
        "<map",
        "<cargo",
        "<upgrademanager",
        "<Wallet",
    ]
    .iter()
    .map(|t| out.find(t).unwrap_or_else(|| panic!("{t} missing")))
    .collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{out}");
    let (again, _) = parse(&out);
    assert_eq!(write(&again), out, "migrated form is stable");
}

/// D5: Metadata edge cases.
#[test]
fn d5_metadata_edge_cases() {
    let text = full().replace(
        "<Data key=\"note\" value=\"hello\" type=\"System.String\" />",
        "<Data key=\"note\" value=\"\" type=\"System.String\" />\n      <Data key=\"odd\" value=\"1\" type=\"System.Decimal\" />\n      <Data key=\"bad\" value=\"x\" type=\"System.Int32\" />",
    );
    let (mut s, issues) = parse(&text);
    assert_eq!(
        issues.iter().filter(|i| i.level == Level::Error).count(),
        2,
        "{issues:?}"
    );
    let m = &campaign(&s).metadata;
    assert!(m.get("note").is_none() && m.get("bad").is_none());
    assert!(matches!(m.get("odd"), Some(MetaValue::Other { .. })));
    struct All;
    impl ContentIndex for All {}
    let reports = s.resolve(&All);
    assert_eq!(reports.len(), 1, "{reports:?}");
    let out = write(&s);
    assert!(out.contains("<Data key=\"odd\" value=\"1\" type=\"System.Decimal\" />"));
    assert!(!out.contains("key=\"note\"") && !out.contains("key=\"bad\""));
}

/// D6: wallet clamps.
#[test]
fn d6_wallet() {
    let text = full().replace(
        "<Wallet balance=\"5000\" rewarddistribution=\"0\" />",
        "<Wallet balance=\"2000000000\" rewarddistribution=\"150\" />",
    );
    let (s, _) = parse(&text);
    let w = &campaign(&s).wallet;
    assert_eq!((w.balance, w.reward_distribution), (MAX_MONEY, 150));
    assert!(write(&s).contains("<Wallet balance=\"1073741823\" rewarddistribution=\"150\" />"));
}

/// D7: a saved stat without identifier stops the character's loading.
#[test]
fn d7_saved_stat_without_identifier() {
    let text = full().replace("statidentifier=\"talent.a\"", "statidentifier=\"\"");
    let (s, issues) = parse(&text);
    assert!(issues.iter().any(|i| i.level == Level::Error));
    let ch = &campaign(&s).crew.characters[0];
    assert!(ch.job.is_some(), "children before it are loaded");
    assert!(ch.talents.talents.is_empty() && ch.inventory.is_none());
    assert!(ch.health.is_none() && ch.orders.is_none());
    assert_eq!((ch.refund_points, ch.last_reward_distribution), (0, -1));
    assert_eq!(ch.head.as_ref().expect("head").hair_index, -1);
    assert_eq!(ch.salary, 1500, "attributes before the children are kept");
}

/// Fatal cases (§11).
#[test]
fn refused_documents() {
    let no_version = full().replace(
        " version=\"1.15.41.0\" submarine",
        " Version=\"1.15.41.0\" submarine",
    );
    assert!(matches!(
        Session::parse(no_version.as_bytes()),
        Err(SessionError::Incompatible)
    ));
    let no_map = full()
        .replace("<map version", "<notmap version")
        .replace("</map>", "</notmap>");
    assert!(matches!(
        Session::parse(no_map.as_bytes()),
        Err(SessionError::NoMap)
    ));
    let no_species = full().replace("speciesname=\"human\"", "speciesname=\"\"");
    assert!(matches!(
        Session::parse(no_species.as_bytes()),
        Err(SessionError::NoSpecies(_))
    ));
    assert!(matches!(Session::parse(b"<a"), Err(SessionError::Xml(_))));
}

/// R1: unknown data survives read → write → read in place.
#[test]
fn r1_unknown_data() {
    let text = full()
        .replace(
            "respawnmode=\"None\">",
            "respawnmode=\"None\" futureroot=\"1\">",
        )
        .replace(
            "  <permadeaths />",
            "  <permadeaths />\n  <FutureRoot a=\"b\">\n    <x />\n  </FutureRoot>",
        )
        .replace(
            "    <Wallet",
            "    <PluginData mod=\"dlc\">\n      <Thing v=\"1\" />\n    </PluginData>\n    <Wallet",
        )
        .replace("crewlistindex=\"0\"", "crewlistindex=\"0\" newattr=\"q\"")
        .replace(
            "identifier=\"wrench\" ID=\"21\"",
            "identifier=\"wrench\" ID=\"21\" itemextra=\"z\"",
        );
    let (s, issues) = parse(&text);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(write(&s), text);
    let sub = Entry {
        name: "Tug.sub".into(),
        data: b"\x1f\x8bnot really".to_vec(),
    };
    let notes = Entry {
        name: "notes.txt".into(),
        data: b"unknown".to_vec(),
    };
    let session = Entry {
        name: "gamesession.xml".into(),
        data: text.clone().into_bytes(),
    };
    let bytes = write_archive(&[notes.clone(), sub.clone(), session]).expect("archive");
    let (archive, _) = SaveArchive::read(&bytes).expect("loads");
    let entries = read_entries(&archive.to_bytes().expect("writes")).expect("reads");
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        ["Tug.sub", "gamesession.xml", "notes.txt"],
        "§12.7 order"
    );
    assert_eq!(entries[0], sub);
    assert_eq!(entries[1].data, text.as_bytes());
    assert_eq!(entries[2], notes);
}

/// R2: no-op round trip is byte-identical (also with CR LF and an XML
/// comment before the root).
#[test]
fn r2_no_op_is_byte_identical() {
    let lf = full();
    let crlf = lf.replace('\n', "\r\n");
    let commented = lf.replacen("?>\n", "?>\n<!-- hand-written fixture -->\n", 1);
    for text in [lf, crlf, commented, LEGACY.to_owned()] {
        let (s, _) = parse(&text);
        let once = write(&s);
        if text != LEGACY {
            assert_eq!(once, text);
        }
        let (again, _) = parse(&once);
        assert_eq!(write(&again), once);
    }
}

/// R3: only the changed attribute texts change.
#[test]
fn r3_changes_touch_only_their_text() {
    let text = full();
    let (mut s, _) = parse(&text);
    let c = campaign_mut(&mut s);
    c.wallet.set_balance(6200);
    let ch = &mut c.crew.characters[0];
    ch.job.as_mut().expect("job").skills[0].level = 56.25;
    ch.health.as_mut().expect("health").limbs[0].afflictions[0].strength = 1.5;
    let out = write(&s);
    let changed: Vec<(&str, &str)> = text
        .lines()
        .zip(out.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(text.lines().count(), out.lines().count());
    assert_eq!(
        changed,
        [
            (
                "          <skill identifier=\"mechanical\" level=\"55.5\" />",
                "          <skill identifier=\"mechanical\" level=\"56.25\" />"
            ),
            (
                "            <Affliction identifier=\"burn\" strength=\"3\" />",
                "            <Affliction identifier=\"burn\" strength=\"1.5\" />"
            ),
            (
                "    <Wallet balance=\"5000\" rewarddistribution=\"0\" />",
                "    <Wallet balance=\"6200\" rewarddistribution=\"0\" />"
            ),
        ]
    );
}

struct Missing;

impl ContentIndex for Missing {
    fn has_item(&self, identifier: &str) -> bool {
        identifier != "suit"
    }
    fn has_affliction(&self, identifier: &str) -> bool {
        identifier != "psychosis"
    }
}

/// R4: unresolved records survive; an unresolved item is dropped once its
/// slot is filled.
#[test]
fn r4_unresolved_records() {
    let (mut s, _) = parse(&full());
    let reports = s.resolve(&Missing);
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert_eq!(write(&s), full(), "kept verbatim");

    let ch = &mut campaign_mut(&mut s).crew.characters[0];
    // A fresh capture without the unknown item and affliction keeps them.
    let inv = ch.inventory.as_mut().expect("inventory");
    let belt = inv.items[0].clone();
    assert!(
        inv.replace_keeping_unresolved(vec![belt.clone()])
            .is_empty()
    );
    assert_eq!(inv.items.len(), 2);
    let health = ch.health.as_mut().expect("health");
    health.replace_keeping_unresolved(Health {
        limbs: vec![LimbHealth::new(0, vec![Affliction::new("burn", 1.0)])],
        ..Health::default()
    });
    assert_eq!(health.afflictions[0].identifier, "psychosis");
    let out = write(&s);
    assert!(out.contains("identifier=\"suit\"") && out.contains("identifier=\"psychosis\""));

    // A new item in slot 4 pushes the unknown suit out.
    let ch = &mut campaign_mut(&mut s).crew.characters[0];
    let inv = ch.inventory.as_mut().expect("inventory");
    let mut el = RawElement::new("Item");
    el.set_attr("identifier", "crowbar");
    let issues =
        inv.replace_keeping_unresolved(vec![belt, InventoryItem::new(el, vec![4], vec![])]);
    assert_eq!(issues.len(), 1);
    let out = write(&s);
    assert!(!out.contains("identifier=\"suit\""));
    assert!(out.contains("<Item identifier=\"crowbar\" i=\"4\" />"));
}

/// R6: version stamps of §12.6.
#[test]
fn r6_version_stamps() {
    let (mut old, _) = parse(LEGACY);
    let (mut new, _) = parse(&LEGACY.replace("1.13.4.0", "1.16.0.0"));
    assert_eq!(
        write(&old).matches("1.13.4.0").count(),
        3,
        "pass-through keeps stamps"
    );
    old.stamp_versions(TARGET_VERSION);
    new.stamp_versions(TARGET_VERSION);
    let out = write(&old);
    assert!(out.contains("<Gamesession version=\"1.15.41.0\""));
    assert!(out.contains("<Talents version=\"1.15.41.0\" />"));
    assert!(
        out.contains("<map version=\"1.13.4.0\" />"),
        "opaque map keeps its stamp"
    );
    let out = write(&new);
    assert!(out.contains("<Gamesession version=\"1.16.0.0\""));
    assert!(out.contains("<Talents version=\"1.16.0.0\" />"));
    assert_eq!(
        GameVersion::parse("1.2").map(|v| v.to_string()).as_deref(),
        Some("1.2")
    );
    assert!(GameVersion::parse("1.2") < GameVersion::parse("1.2.0"));
    assert!(GameVersion::parse("1").is_none());
}

/// New records follow the original's write order and layout (§12.3).
#[test]
fn new_records_follow_the_write_order() {
    let (mut s, _) = parse(&full());
    let c = campaign_mut(&mut s);
    let mut second = c.crew.characters[0].clone();
    second.name = "Bo".into();
    second.source = Source::default();
    let second = CharacterInfo {
        inventory: None,
        health: None,
        orders: None,
        job: None,
        saved_stats: SavedStats::default(),
        talents: Talents::default(),
        last_controlled: false,
        hull: None,
        head: None,
        ..second
    };
    c.crew.characters.push(second);
    c.unlocked_recipes.push(UnlockedRecipe {
        identifier: "gizmo".into(),
        team: "Team1".into(),
        ..UnlockedRecipe::default()
    });
    c.metadata.set("new.key", MetaValue::Int(1));
    c.cargo.items.clear();
    let out = write(&s);
    assert!(out.contains(
        "    <unlockedrecipe identifier=\"widget\" team=\"Team1\" />\n    <unlockedrecipe identifier=\"gizmo\" team=\"Team1\" />\n    <creatures>"
    ));
    assert!(out.contains("      </Character>\n      <Character name=\"Bo\" originalname=\"Ann Test\" speciesname=\"human\" salary=\"1500\""));
    assert!(out.contains("missionscompletedsincedeath=\"1\" crewlistindex=\"0\">\n        <savedstatvalues />\n        <Talents version=\"1.15.41.0\" />\n      </Character>\n    </crew>"));
    assert!(out.contains(
        "      <Data key=\"new.key\" value=\"1\" type=\"System.Int32\" />\n    </Metadata>"
    ));
    assert!(out.contains("    <cargo />\n"));
    let (again, _) = parse(&out);
    assert_eq!(write(&again), out);
}

/// Missing submarine entries (§12.1).
#[test]
fn missing_sub_entries() {
    let session = full().replace(
        "<sub name=\"Tug\" />",
        "<sub name=\"Tug\" />\n    <sub name=\"Gone\" />",
    );
    let entry = |name: &str, data: &[u8]| Entry {
        name: name.into(),
        data: data.to_vec(),
    };
    let bytes = write_archive(&[
        entry("tug.SUB", b"x"),
        entry("gamesession.xml", session.as_bytes()),
    ])
    .expect("archive");
    let (archive, issues) = SaveArchive::read(&bytes).expect("loads");
    assert_eq!(
        archive.subs[0].entry_name, "tug.SUB",
        "case-insensitive fallback"
    );
    assert_eq!(archive.session.owned_submarines.len(), 1);
    assert_eq!(issues.len(), 1);
    let bytes = write_archive(&[entry("gamesession.xml", session.as_bytes())]).expect("archive");
    assert!(
        SaveArchive::read(&bytes).is_err(),
        "current submarine missing"
    );
}

/// A session made by Abyssal has the original's layout (§4.1, §5 tables).
#[test]
fn fresh_session_layout() {
    let mut s = Session::new();
    s.save_time = 1_766_300_000;
    s.submarine = "Tug".into();
    s.map_seed = Some("m".into());
    s.content_packages = vec!["Vanilla".into()];
    s.owned_submarines.push(OwnedSub {
        name: "Tug".into(),
        ..OwnedSub::default()
    });
    let mut c = Campaign::default();
    c.wallet.set_balance(8000);
    s.campaign = Some(c);
    let nl = abyssal_xml::lossless::platform_newline();
    let out = write(&s);
    let expected_start = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>{nl}<Gamesession savetime=\"1766300000\" currentlocation=\"\" currentlocationnameformatindex=\"-1\" locationtype=\"\" nextleveltype=\"Outpost\" ismultiplayer=\"false\" version=\"1.15.41.0\" submarine=\"Tug\" mapseed=\"m\" selectedcontentpackagenames=\"Vanilla\" respawnmode=\"None\">{nl}  <ownedsubmarines>{nl}    <sub name=\"Tug\" />{nl}  </ownedsubmarines>{nl}  <permadeaths />{nl}  <SinglePlayerCampaign purchasedlostshuttles=\"false\" purchasedhullrepairs=\"false\" purchaseditemrepairs=\"false\" cheatsenabled=\"false\">{nl}    <campaignsettings PresetName=\"Normal\" TutorialEnabled=\"True\""
    );
    assert!(out.starts_with(&expected_start), "{out}");
    assert!(out.ends_with(&format!(
        "    <Wallet balance=\"8000\" rewarddistribution=\"0\" />{nl}  </SinglePlayerCampaign>{nl}</Gamesession>"
    )));
    let (again, issues) = parse(&out);
    assert!(issues.is_empty());
    assert_eq!(write(&again), out);
}

const MULTIPLAYER: &str = include_str!("../../../tests/fixtures/session_multiplayer.xml");

/// `net-campaign.md` §15.1: the same records in another element and order.
#[test]
fn a_multiplayer_session_is_read_and_written_back() {
    let (mut s, issues) = parse(MULTIPLAYER);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(s.is_multiplayer);
    assert_eq!(s.campaign_id, Some(3));
    assert_eq!(s.respawn_mode, "BetweenRounds");
    assert_eq!(s.permadeaths[0].count, 2);
    let c = campaign(&s);
    assert_eq!(c.kind, CampaignKind::MultiPlayer);
    assert!(c.traitors.is_some());
    assert_eq!((c.wallet.balance, c.wallet.reward_distribution), (5000, 20));
    assert!(c.crew.has_bots);
    assert!(c.crew.characters[0].is_on_reserve_bench);
    assert_eq!(write(&s), MULTIPLAYER);

    s.campaign_id = Some(4);
    campaign_mut(&mut s).wallet.set_balance(4000);
    campaign_mut(&mut s).crew.has_bots = false;
    let expected = MULTIPLAYER
        .replace("campaignid=\"3\"", "campaignid=\"4\"")
        .replace("balance=\"5000\"", "balance=\"4000\"")
        .replace("hasbots=\"true\"", "hasbots=\"false\"");
    assert_eq!(write(&s), expected);
}

/// The parts of one kind mean nothing in the other and are kept.
#[test]
fn the_campaign_kinds_do_not_mix() {
    let text = "<Gamesession version=\"1.15.41.0\"><SinglePlayerCampaign><bots hasbots=\"true\"><Character name=\"a\" speciesname=\"human\" /></bots><TraitorManager x=\"1\" /><map /></SinglePlayerCampaign></Gamesession>";
    let (s, _) = parse(text);
    let c = campaign(&s);
    assert_eq!(c.kind, CampaignKind::SinglePlayer);
    assert!(c.crew.characters.is_empty() && c.traitors.is_none());
    let out = write(&s);
    assert!(out.contains("<bots hasbots=\"true\">") && out.contains("<TraitorManager x=\"1\" />"));
    let (s, _) = parse(&text.replace("SinglePlayer", "MultiPlayer"));
    assert_eq!(campaign(&s).crew.characters.len(), 1);
}

/// A campaign Abyssal's server begins has the original's order.
#[test]
fn a_fresh_multiplayer_campaign_is_in_the_original_order() {
    let mut s = Session::new();
    s.is_multiplayer = true;
    s.campaign_id = Some(1);
    s.campaign = Some(Campaign::multiplayer());
    let out = write(&s);
    assert!(
        out.contains("respawnmode=\"None\" campaignid=\"1\">"),
        "{out}"
    );
    let names = [
        "<MultiPlayerCampaign ",
        "<campaignsettings",
        "<stats",
        "<TraitorManager version=\"1.15.41.0\"",
        "<Wallet",
        "<eventmanager",
        "<eventlog",
        "<Metadata",
        "<map",
        "<cargo",
        "<upgrademanager",
        "<bots hasbots=\"false\"",
    ];
    let at: Vec<usize> = names
        .iter()
        .map(|n| out.find(n).unwrap_or_else(|| panic!("{n} in {out}")))
        .collect();
    assert!(at.is_sorted(), "{out}");
    assert!(!out.contains("<creatures"), "{out}");
    let (again, issues) = parse(&out);
    assert!(issues.is_empty());
    assert_eq!(write(&again), out);
}

/// `net-campaign.md` §13.4: what a server sends is a save and nothing else.
#[test]
fn a_downloaded_save_holds_only_what_belongs_in_it() {
    let entry = |name: &str, data: &[u8]| Entry {
        name: name.into(),
        data: data.to_vec(),
    };
    let session = entry("gamesession.xml", MULTIPLAYER.as_bytes());
    let pack = |more: &[Entry]| {
        let mut all = vec![entry("Tug.sub", b"sub"), session.clone()];
        all.extend_from_slice(more);
        write_archive(&all).expect("archive")
    };
    let (archive, _) = SaveArchive::read_download(&pack(&[])).expect("a good save");
    assert_eq!(archive.session.campaign_id, Some(3));
    for name in [
        "x.dll",
        "../Tug.sub",
        "a/Tug.sub",
        "C:evil.sub",
        "..\\b.sub",
    ] {
        let bytes = pack(&[entry(name, b"x")]);
        assert!(SaveArchive::read_download(&bytes).is_err(), "{name}");
    }
}

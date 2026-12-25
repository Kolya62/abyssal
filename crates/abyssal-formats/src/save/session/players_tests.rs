// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of the players' characters: `docs/specs/net-campaign.md` §15.2.

use super::*;

const FIXTURE: &str = include_str!("../../../tests/fixtures/character_data.xml");

fn parse(text: &str) -> (CharacterData, Vec<Issue>) {
    CharacterData::parse(text.as_bytes()).expect("parses")
}

fn write(data: &CharacterData) -> String {
    String::from_utf8(data.to_bytes()).expect("UTF-8")
}

#[test]
fn every_value_is_read_and_an_unchanged_file_is_written_byte_for_byte() {
    let (data, issues) = parse(FIXTURE);
    assert!(issues.is_empty(), "{issues:?}");
    let [ann, bo] = data.records.as_slice() else {
        panic!("two records");
    };
    assert_eq!(
        (ann.name.as_str(), ann.address.as_str()),
        ("Ann", "192.0.2.7")
    );
    assert_eq!(ann.account, "STEAM_1:1:21");
    let info = ann.character.as_ref().expect("a character");
    assert_eq!(info.last_reward_distribution, 25);
    assert!(
        info.inventory.is_none(),
        "belongings are beside the character"
    );
    let belongings = ann.inventory.as_ref().expect("belongings");
    assert_eq!(
        belongings.items[0].inventories[0].items[0].identifier(),
        "wrench"
    );
    assert_eq!(ann.health.as_ref().map(|h| h.limbs.len()), Some(1));
    assert_eq!(ann.wallet.as_ref().map(|w| w.balance), Some(321));
    assert!(bo.waiting_for_shuttle);
    assert!(bo.character.as_ref().is_some_and(|c| c.permanently_dead));
    assert!(bo.inventory.is_none() && bo.health.is_none() && bo.wallet.is_none());
    assert_eq!(write(&data), FIXTURE);
}

#[test]
fn a_change_touches_only_its_own_place() {
    let (mut data, _) = parse(FIXTURE);
    data.records[0]
        .wallet
        .as_mut()
        .expect("a wallet")
        .set_balance(400);
    assert_eq!(write(&data), FIXTURE.replace("\"321\"", "\"400\""));

    data.records[0].reset();
    let text = write(&data);
    assert!(!text.contains("wrench") && !text.contains("LimbHealth"));
    assert!(text.contains("pluginflag=\"kept\"") && text.contains("<pluginpart number=\"1\" />"));
    let (again, _) = parse(&text);
    assert!(again.records[0].inventory.is_none() && again.records[0].wallet.is_none());
}

#[test]
fn a_new_file_has_the_original_layout() {
    let mut data = CharacterData::default();
    data.set(PlayerRecord {
        name: "Cy".into(),
        address: "127.0.0.1".into(),
        account: "UNAUTHENTICATED_Cy".into(),
        character: Some(CharacterInfo {
            name: "Cy Test".into(),
            original_name: "Cy Test".into(),
            species_name: "human".into(),
            ..CharacterInfo::default()
        }),
        inventory: Some(Inventory::default()),
        health: Some(Health::default()),
        orders: Some(Orders::default()),
        wallet: Some(Wallet::default()),
        ..PlayerRecord::default()
    });
    let text = write(&data);
    let nl = abyssal_xml::lossless::platform_newline();
    let start = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>{nl}<CharacterData>{nl}  <CharacterCampaignData name=\"Cy\" address=\"127.0.0.1\" accountid=\"UNAUTHENTICATED_Cy\" waitingforshuttle=\"false\">{nl}    <Character name=\"Cy Test\""
    );
    assert!(text.starts_with(&start), "{text}");
    let order = ["<Character ", "<inventory", "<health", "<orders", "<Wallet"];
    let at: Vec<usize> = order
        .iter()
        .map(|n| text.find(n).unwrap_or_else(|| panic!("{n} in {text}")))
        .collect();
    assert!(at.is_sorted(), "{text}");
    let (again, issues) = parse(&text);
    assert!(issues.is_empty());
    assert_eq!(write(&again), text);
}

#[test]
fn older_names_are_understood_and_a_broken_record_survives() {
    let text = "<CharacterData><CharacterCampaignData endpoint=\"10.0.0.1\" steamid=\"76561197960265771\"><characterinfo name=\"A\" speciesname=\"human\" /></CharacterCampaignData><CharacterCampaignData name=\"X\" address=\"10.0.0.2\" accountid=\"\"><Character name=\"no species\" /></CharacterCampaignData></CharacterData>";
    let (data, issues) = parse(text);
    assert_eq!(data.records.len(), 1);
    assert_eq!(issues.len(), 1);
    let r = &data.records[0];
    assert_eq!(
        (r.name.as_str(), r.address.as_str()),
        ("Unnamed", "10.0.0.1")
    );
    assert!(r.character.is_some());
    assert!(r.belongs_to("STEAM_1:1:21", ""));
    let written = write(&data);
    assert!(written.contains("no species"), "{written}");
    assert!(written.contains("accountid=\"76561197960265771\""));
    assert!(CharacterData::parse(b"<CharacterData><a").is_err());
}

#[test]
fn whose_a_record_is() {
    let (data, _) = parse(FIXTURE);
    let name = |account: &str, address: &str| data.of(account, address).map(|r| r.name.as_str());
    // The same account in another notation, from anywhere.
    assert_eq!(
        name("STEAM64_76561197960265771", "198.51.100.1"),
        Some("Ann")
    );
    assert_eq!(name("steam_1:1:21", ""), Some("Ann"));
    // Another account at the same address is somebody else.
    assert_eq!(name("STEAM_1:0:21", "192.0.2.7"), None);
    // Without an account the address decides.
    assert_eq!(name("", "::ffff:192.0.2.7"), Some("Ann"));
    assert_eq!(name("", "Hidden"), None);
    // Without authentication the name is the account.
    assert_eq!(name("UNAUTHENTICATED_Bo", "203.0.113.4"), Some("Bo"));
    assert_eq!(name("UNAUTHENTICATED_bo", "203.0.113.4"), None);

    assert!(same_address("localhost", "::1") && same_address("127.0.0.1", "127.8.0.1"));
    assert!(!same_address("PIPE", "PIPE") && !same_address("", ""));
    assert_eq!(same_account("STEAM_1:1:21", "nobody"), None);
    // A number without an instance is no account, nor is a cut one.
    assert_eq!(same_account("21", "21"), None);
    assert_eq!(same_account("STEAM_1:1", "STEAM_1:1"), None);
}

#[test]
fn a_record_takes_the_place_of_its_duplicate() {
    let (mut data, _) = parse(FIXTURE);
    let mut newer = data.records[0].clone();
    newer.name = "Ann II".into();
    data.set(newer);
    assert_eq!(data.records.len(), 2);
    assert_eq!(data.records[0].name, "Ann II");
    // The same account from another address is not a duplicate.
    let mut elsewhere = data.records[0].clone();
    elsewhere.address = "192.0.2.8".into();
    data.set(elsewhere);
    assert_eq!(data.records.len(), 3);
    let (again, _) = parse(&write(&data));
    assert_eq!(again.records.len(), 3);
}

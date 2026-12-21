// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The equipment lines of vanilla wearables (`inventory-hud.md` §9.4.8),
//! compared as (number text, text key) pairs. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-ui --test
//! equipment_lines_install -- --ignored`.

use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_ui::hud::character::window::affliction_name;
use abyssal_ui::hud::inventory::HudTexts;
use abyssal_ui::hud::inventory::equipment::wearable_lines;

/// Every text "exists" and is its own key, so labels come out as keys.
struct Keys;
impl HudTexts for Keys {
    fn text(&self, tag: &str) -> Option<String> {
        Some(tag.to_owned())
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_worked_examples() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| p.origin == abyssal_content::PackageOrigin::Vanilla)
        .cloned()
        .collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let afflictions = abyssal_content::afflictions::build_from_reports(&reports);
    let name = |id: &str| afflictions.get(id).map(|p| affliction_name(p, &Keys));
    let lines = |id: &str| -> Vec<(String, String)> {
        let p = &prefabs.items[prefabs.item(id).unwrap_or_else(|| panic!("{id}"))];
        wearable_lines(&p.wearables, &name, &Keys)
            .into_iter()
            .map(|l| (l.number, l.label.to_lowercase()))
            .collect()
    };
    let a = |n: &str, id: &str| (n.to_owned(), format!("afflictionname.{id}"));
    let s = |n: &str, id: &str| (n.to_owned(), format!("skillname.{id}"));

    // 1. Diving suit.
    assert_eq!(
        lines("divingsuit"),
        vec![
            a("-10%", "blunttrauma"),
            a("-10%", "gunshotwound"),
            a("-10%", "bitewounds"),
            a("-10%", "lacerations"),
            a("-10%", "bleeding"),
            a("-10%", "explosiondamage"),
            a("-25%", "burn"),
            a("-25%", "radiationsickness"),
            a("-50%", "huskinfection"),
        ]
    );
    // 2. Body armour.
    assert_eq!(
        lines("bodyarmor"),
        vec![
            a("-10%", "burn"),
            a("-70%", "blunttrauma"),
            a("-70%", "lacerations"),
            a("-70%", "gunshotwound"),
            a("-50%", "bitewounds"),
            a("-50%", "explosiondamage"),
            a("-80%", "bleeding"),
        ]
    );
    // 3. Ballistic helmets.
    assert_eq!(
        lines("ballistichelmet1"),
        vec![
            a("-80%", "lacerations"),
            a("-80%", "gunshotwound"),
            a("-70%", "bitewounds"),
            a("-70%", "blunttrauma"),
            a("-90%", "bleeding"),
            a("-100%", "concussion"),
        ]
    );
    assert_eq!(
        lines("ballistichelmet2"),
        vec![
            a("-60%", "blunttrauma"),
            a("-60%", "lacerations"),
            a("-60%", "gunshotwound"),
            a("-50%", "bitewounds"),
            a("-70%", "bleeding"),
            a("-100%", "concussion"),
            s("+10", "weapons"),
        ]
    );
    // 4. Exosuit (probability multipliers; value from the minimum).
    assert_eq!(
        lines("exosuit"),
        vec![
            a("-80%", "blunttrauma"),
            a("-80%", "gunshotwound"),
            a("-80%", "lacerations"),
            a("-80%", "explosiondamage"),
            a("-75%", "bitewounds"),
            a("-75%", "bleeding"),
            a("-75%", "stun"),
            a("-50%", "burn"),
            a("-25%", "radiationsickness"),
            a("-90%", "huskinfection"),
        ]
    );
    // 5. Assistant clothes: damage lines before skill lines.
    assert_eq!(
        lines("assistantclothes"),
        vec![
            a("-5%", "lacerations"),
            a("-5%", "bitewounds"),
            s("+5", "electrical"),
            s("+5", "helm"),
            s("+5", "mechanical"),
            s("+5", "medical"),
            s("+5", "weapons"),
        ]
    );
    // 6. Captain's cap.
    assert_eq!(
        lines("captainscap1"),
        vec![
            a("-10%", "blunttrauma"),
            a("-10%", "lacerations"),
            a("-10%", "bitewounds"),
            s("+10", "helm"),
        ]
    );
    // 7. Researcher outfit (its description is empty, §9.4.5).
    assert_eq!(
        lines("researcherclothes"),
        vec![
            a("-5%", "lacerations"),
            a("-5%", "bitewounds"),
            s("+5", "electrical"),
            s("+5", "mechanical"),
            s("+5", "medical"),
        ]
    );
    // 8. Clown costume: the two `damage` modifiers of 1.0 are skipped.
    assert_eq!(lines("clowncostume"), vec![a("-10%", "explosiondamage")]);
    // 9. Backpack, hook and wooden leg: stat values only.
    for id in ["backpack", "hook", "woodenleg"] {
        assert_eq!(lines(id), Vec::new(), "{id}");
    }
    let hook = &prefabs.items[prefabs.item("hook").expect("hook")];
    assert_eq!(hook.wearables.len(), 2, "two Wearables without modifiers");
    // 10. Slip suit: the combat diving suit's merged modifiers.
    let slip = lines("slipsuit");
    assert_eq!(slip, lines("combatdivingsuit"));
    assert_eq!(
        slip,
        vec![
            a("-25%", "blunttrauma"),
            a("-25%", "gunshotwound"),
            a("-25%", "bitewounds"),
            a("-25%", "lacerations"),
            a("-25%", "bleeding"),
            a("-25%", "explosiondamage"),
            a("-30%", "burn"),
            a("-25%", "radiationsickness"),
            a("-50%", "huskinfection"),
        ]
    );
}

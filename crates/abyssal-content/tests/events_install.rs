// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Every vanilla and DLC event prefab loads (`docs/specs/events.md` §19,
//! `docs/specs/event-actions.md` §15 parity list): no load errors except
//! the ones the data really has, every action element resolves to a known
//! type, and the action types Abyssal does not run yet are reported per
//! prefab (the tutorial events first). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-content --test
//! events_install -- --ignored --nocapture`.

use std::collections::BTreeMap;

use abyssal_content::events::{ActionDef, ActionSupport, EventContent};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

fn unsupported_in(actions: &[std::sync::Arc<ActionDef>], out: &mut Vec<String>) {
    let mut all = Vec::new();
    for a in actions {
        a.walk(1, &mut all);
    }
    for (a, _) in all {
        if a.support() == ActionSupport::Unsupported {
            out.push(a.name.clone());
        }
        match &a.kind {
            abyssal_content::events::ActionKind::Binary { .. }
            | abyssal_content::events::ActionKind::Conversation(_) => {}
            abyssal_content::events::ActionKind::OnRoundEnd { group } => {
                unsupported_in(group, out);
            }
            _ => {}
        }
    }
}

fn load() -> EventContent {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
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
    abyssal_content::events::build_from_reports(&shipped, &reports)
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn every_event_prefab_loads_and_unsupported_actions_are_listed() {
    let content = load();
    for (_, e) in &content.errors {
        eprintln!("error: {e}");
    }
    eprintln!(
        "{} standalone prefabs, {} root sets, {} registered prefabs, {} settings, {} sprites, {} errors, {} warnings",
        content.prefabs.len(),
        content.sets.len(),
        content.all_prefabs().len(),
        content.settings.len(),
        content.sprites.len(),
        content.errors.len(),
        content.warnings.len()
    );
    // No action element may be of an unknown type.
    let unknown: Vec<_> = content
        .errors
        .iter()
        .filter(|(_, e)| e.contains("could not find an event action class"))
        .collect();
    assert!(unknown.is_empty(), "unknown action types: {unknown:?}");
    assert!(content.prefabs.len() >= 389, "{}", content.prefabs.len());
    assert_eq!(content.settings.len(), 6);
    assert!(content.prefab("tutorial_basic_1").is_some());

    // Unsupported action types per prefab; tutorials first.
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut tutorial_gaps = Vec::new();
    for p in content.all_prefabs() {
        let Some(def) = p.scripted() else { continue };
        let mut names = Vec::new();
        unsupported_in(&def.actions, &mut names);
        if let Some(r) = &def.on_round_end
            && let abyssal_content::events::ActionKind::OnRoundEnd { group } = &r.kind
        {
            unsupported_in(group, &mut names);
        }
        if names.is_empty() {
            continue;
        }
        for n in &names {
            *totals.entry(n.to_lowercase()).or_default() += 1;
        }
        if p.identifier.to_lowercase().starts_with("tutorial") {
            tutorial_gaps.push(format!("{}: {}", p.identifier, names.join(", ")));
        }
    }
    eprintln!("tutorial events with unsupported actions:");
    for g in &tutorial_gaps {
        eprintln!("  {g}");
    }
    eprintln!("unsupported action uses over all prefabs:");
    for (n, c) in &totals {
        eprintln!("  {n}: {c}");
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The info tab menu with the install's styles, fonts, factions and talent
//! trees (`docs/specs/tab-menu.md` §14 data parity). Needs
//! `ABYSSAL_GAME_DIR`.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::factions::FactionPrefabs;
use abyssal_content::prefab_files::PrefabSource;
use abyssal_content::talents::{SubTreeKind, TalentContent};
use abyssal_font::{StyleFile, collect_fonts};
use abyssal_ui::hud::tab_menu::{
    GameMode, JobView, MemberView, SkillView, TabMenu, TabMenuInput, TabMenuModel,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::{Color, Rect, StyleRegistry, StyleSource, UiResources};
use abyssal_xml::Document;

struct Keys;
impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        key.to_owned()
    }
    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

fn root() -> Option<PathBuf> {
    std::env::var_os("ABYSSAL_GAME_DIR").map(PathBuf::from)
}

fn doc(root: &Path, rel: &str) -> Document {
    Document::parse_bytes(&std::fs::read(root.join(rel)).expect(rel)).expect(rel)
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn vanilla_factions_and_talent_trees() {
    let Some(root) = root() else { return };
    let f = doc(&root, "Content/Map/factions.xml");
    let factions = FactionPrefabs::build(&[PrefabSource {
        root: &f.root,
        priority: 0,
    }]);
    assert!(factions.errors.is_empty(), "{:?}", factions.errors);
    let got: Vec<_> = factions
        .factions
        .iter()
        .map(|f| (f.identifier.as_str(), f.initial_reputation, f.menu_order))
        .collect();
    assert_eq!(
        got,
        [
            ("coalition", 5.0, 0),
            ("separatists", 0.0, 1),
            ("huskcult", -5.0, 2),
            ("clowns", -5.0, 3)
        ]
    );
    for p in &factions.factions {
        assert_eq!((p.min_reputation, p.max_reputation), (-100.0, 100.0));
        assert_eq!(p.recovery_threshold, -50.0);
        assert_eq!(p.recovery_per_world_step, 1.0);
    }
    let trees = doc(&root, "Content/Talents/TalentTrees.xml");
    let jobs = [
        "Assistant",
        "Captain",
        "Doctor",
        "Engineer",
        "Mechanic",
        "Security",
    ];
    let talent_docs: Vec<Document> = jobs
        .iter()
        .map(|j| doc(&root, &format!("Content/Talents/{j}/Talents{j}.xml")))
        .collect();
    let sources: Vec<PrefabSource<'_>> = talent_docs
        .iter()
        .map(|d| PrefabSource {
            root: &d.root,
            priority: 0,
        })
        .collect();
    let content = TalentContent::build(
        &sources,
        &[PrefabSource {
            root: &trees.root,
            priority: 0,
        }],
    );
    assert!(content.errors.is_empty(), "{:?}", content.errors);
    assert_eq!(content.trees.len(), 6);
    let captain = content.tree("captain").expect("captain tree");
    assert_eq!(captain.subtrees.len(), 4);
    assert_eq!(
        captain
            .subtrees
            .iter()
            .filter(|s| s.kind == SubTreeKind::Primary)
            .count(),
        1
    );
    // Every talent of every tree has a prefab with an icon.
    for tree in &content.trees {
        for id in tree.talents() {
            let t = content.talent(id).unwrap_or_else(|| panic!("talent {id}"));
            assert!(t.icon.is_some(), "{id}");
        }
    }
}

fn member(id: u16, name: &str) -> MemberView {
    MemberView {
        id,
        name: name.into(),
        job: Some(JobView {
            identifier: "captain".into(),
            name: "Captain".into(),
            color: Color::rgba(100, 150, 200, 255),
            icon: None,
        }),
        head: None,
        trait_name: Some("Calm".into()),
        skills: vec![SkillView {
            identifier: "helm".into(),
            name: "Helm".into(),
            description: String::new(),
            level: 60.0,
            effective: 60.0,
            outpost: false,
        }],
        alive: true,
        talents: None,
        wallet: None,
        renaming: None,
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn crew_tab_geometry_with_the_install_styles() {
    let Some(root) = root() else { return };
    let style = doc(&root, "Content/UI/style.xml");
    let resolve_root = root.clone();
    let resolve = move |p: &str| -> Option<PathBuf> {
        let path = resolve_root.join(p);
        path.exists().then_some(path)
    };
    let styles = StyleRegistry::build(&[StyleSource {
        root: &style.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let fonts: HashMap<_, _> = collect_fonts(&[StyleFile {
        root: &style.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let res = UiResources {
        styles: Arc::new(styles),
        fonts: Arc::new(fonts),
        install_root: Arc::from(root.as_path()),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    let mut menu = TabMenu::new(res, (1920, 1080)).expect("menu");
    let model = TabMenuModel {
        mode: GameMode::Test,
        controlled: Some(1),
        crew: vec![member(1, "A"), member(2, "B"), member(3, "C")],
        language: "English".into(),
        ..TabMenuModel::default()
    };
    let out = menu.update(
        &model,
        &TabMenuInput {
            info_tab: true,
            ..TabMenuInput::default()
        },
        &Keys,
    );
    assert!(out.open);
    let tabs: Vec<Rect> = menu.tab_buttons().into_iter().map(|t| t.1).collect();
    assert_eq!(tabs[0], Rect::new(547, 154, 57, 57));
}

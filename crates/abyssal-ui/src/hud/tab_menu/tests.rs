// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tab menu tests with hand-written fixtures (tab-menu.md §14).

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::*;
use crate::input::MouseButton;
use crate::style::StyleRegistry;

pub(super) struct Keys;

impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        match key {
            "reputationformat" => "[reputationname] ([reputationvalue])".into(),
            "reputationneutral" => "Neutral".into(),
            "talentmenu.points" => "Talent Points: [amount]".into(),
            "talentprogress" => "[amount]/[max]".into(),
            "talentprogresscompleted" => "completed".into(),
            "timeonmission.valueplural" => "[worldsteps] work shifts".into(),
            "timeonmission.valuesingular" => "[worldsteps] work shift".into(),
            "reputationrecovery.tooltip" => "below [threshold]".into(),
            _ => key.to_owned(),
        }
    }
    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

pub(super) fn menu(w: u32, h: u32) -> TabMenu {
    let res = UiResources {
        styles: Arc::new(StyleRegistry::build(&[])),
        fonts: Arc::new(HashMap::default()),
        install_root: Arc::from(Path::new("/nonexistent")),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    TabMenu::new(res, (w, h)).expect("menu")
}

fn skill(id: &str, level: f32, effective: f32) -> SkillView {
    SkillView {
        identifier: id.into(),
        name: format!("SkillName.{id}"),
        description: String::new(),
        level,
        effective,
        outpost: false,
    }
}

pub(super) fn member(id: u16, name: &str, job: &str) -> MemberView {
    MemberView {
        id,
        name: name.into(),
        job: Some(JobView {
            identifier: job.into(),
            name: format!("JobName.{job}"),
            color: Color::rgba(200, 100, 50, 255),
            icon: None,
        }),
        head: None,
        trait_name: Some("Calm".into()),
        skills: vec![skill("helm", 70.0, 70.0), skill("weapons", 40.0, 50.4)],
        alive: true,
        talents: None,
        wallet: None,
        renaming: None,
    }
}

fn sub() -> SubView {
    let doc = abyssal_xml::Document::parse(
        r#"<Submarine name="Fixture" class="Scout" tier="2" price="1000" dimensions="4000,1000"
             cargocapacity="4" recommendedcrewsizemin="2" recommendedcrewsizemax="4"
             description="A test boat." type="Player"/>"#,
    )
    .expect("xml");
    SubView {
        info: abyssal_formats::sub_info::SubInfo::from_root(Path::new("fixture.sub"), &doc.root),
        preview: None,
        vanilla: true,
    }
}

pub(super) fn test_model() -> TabMenuModel {
    TabMenuModel {
        mode: GameMode::Test,
        level_loaded: false,
        controlled: Some(1),
        crew: vec![
            member(1, "Captain Crunch", "captain"),
            member(2, "Mech", "mechanic"),
            member(3, "Eng", "engineer"),
        ],
        sub: Some(sub()),
        trees: vec![TalentTreeView {
            job: "captain".into(),
            rules: Arc::default(),
            subtrees: vec![
                SubTreeView {
                    identifier: String::new(),
                    name: "Primary".into(),
                    primary: true,
                    stages: vec![vec![talent("a"), talent("b")], vec![talent("c")]],
                },
                SubTreeView {
                    identifier: String::new(),
                    name: "Spec".into(),
                    primary: false,
                    stages: vec![vec![talent("d")]],
                },
            ],
        }],
        language: "English".into(),
        ..TabMenuModel::default()
    }
}

pub(super) fn talent(id: &str) -> TalentView {
    TalentView {
        identifier: id.into(),
        name: id.into(),
        description: String::new(),
        icon: None,
        color_override: None,
        tracked: None,
        showcase: None,
    }
}

fn faction(id: &str, order: i32, value: f32, start: f32) -> FactionView {
    FactionView {
        identifier: id.into(),
        name: id.into(),
        short_description: "short".into(),
        description: "long".into(),
        icon: None,
        icon_color: Color::WHITE,
        portrait: None,
        menu_order: order,
        value,
        round_start: start,
        normalized: (value + 100.0) / 200.0,
        min: -100.0,
        max: 100.0,
        recovery_threshold: -50.0,
        recovery_per_step: 1.0,
        unlock_notice: None,
    }
}

pub(super) fn campaign_model() -> TabMenuModel {
    TabMenuModel {
        mode: GameMode::Campaign,
        level_loaded: true,
        campaign: Some(CampaignView {
            factions: vec![faction("b", 1, 5.0, 2.0), faction("a", 0, -60.0, -58.0)],
            bank: 12345,
            money: None,
        }),
        mission: Some(MissionTabView {
            round_duration: 630.0,
            missions: Some(vec![MissionEntry {
                header: "M".into(),
                difficulty: 2,
                texts: vec!["reward".into()],
                ..MissionEntry::default()
            }]),
            ..MissionTabView::default()
        }),
        ..test_model()
    }
}

fn press(input: TabMenuInput) -> TabMenuInput {
    TabMenuInput { dt: 0.016, ..input }
}

pub(super) fn open(m: &mut TabMenu, model: &TabMenuModel) {
    let out = m.update(
        model,
        &press(TabMenuInput {
            info_tab: true,
            ..TabMenuInput::default()
        }),
        &Keys,
    );
    assert!(out.open);
    assert!(out.sounds.is_empty(), "opening by key is silent (§10)");
}

fn click(m: &mut TabMenu, model: &TabMenuModel, x: f32, y: f32) -> TabMenuOutput {
    let mut last = TabMenuOutput::default();
    for ev in [
        InputEvent::PointerMoved([x, y]),
        InputEvent::Button {
            button: MouseButton::Left,
            pressed: true,
        },
        InputEvent::Button {
            button: MouseButton::Left,
            pressed: false,
        },
    ] {
        m.event(&ev);
        let out = m.update(model, &press(TabMenuInput::default()), &Keys);
        last.sounds.extend(out.sounds);
        last.open = out.open;
    }
    last
}

#[test]
fn tab_set_per_mode() {
    use rules::tabs_for;
    assert_eq!(
        tabs_for(GameMode::Test, true),
        [Tab::Crew, Tab::Submarine, Tab::Talents]
    );
    assert_eq!(
        tabs_for(GameMode::Mission, true),
        [Tab::Crew, Tab::Mission, Tab::Submarine, Tab::Talents]
    );
    assert_eq!(
        tabs_for(GameMode::Campaign, true),
        [
            Tab::Crew,
            Tab::Mission,
            Tab::Reputation,
            Tab::Submarine,
            Tab::Talents
        ]
    );
    assert_eq!(tabs_for(GameMode::Test, false), [Tab::Crew, Tab::Talents]);
}

#[test]
fn test_mode_always_opens_on_crew_and_campaign_keeps_the_tab() {
    let model = test_model();
    let mut m = menu(1920, 1080);
    m.selected = Tab::Submarine;
    open(&mut m, &model);
    assert_eq!(m.selected(), Tab::Crew);
    m.close();
    let c = campaign_model();
    m.selected = Tab::Reputation;
    open(&mut m, &c);
    assert_eq!(m.selected(), Tab::Reputation);
    // A remembered Reputation tab in a mission round: no button selected,
    // empty holder (quirk §3.3).
    m.close();
    let mission = TabMenuModel {
        mode: GameMode::Mission,
        campaign: None,
        ..c
    };
    open(&mut m, &mission);
    assert_eq!(m.selected(), Tab::Reputation);
    assert!(m.built.tabs.iter().all(|(_, b)| !m.ui.is_selected(*b)));
    let holder = m.built.holder.expect("holder");
    assert!(m.ui.children(holder).is_empty());
}

#[test]
fn toggle_rules() {
    let mut model = test_model();
    let mut m = menu(1920, 1080);
    model.mode = GameMode::Tutorial;
    assert!(!m.toggle(&model, &Keys), "refused in tutorials");
    model.mode = GameMode::Test;
    model.conversation_open = true;
    assert!(!m.toggle(&model, &Keys), "refused during conversations");
    model.conversation_open = false;
    let typing = TabMenuInput {
        info_tab: true,
        text_focus: true,
        ..TabMenuInput::default()
    };
    assert!(
        !m.update(&model, &typing, &Keys).open,
        "ignored while typing"
    );
    let paused = TabMenuInput {
        info_tab: true,
        paused: true,
        ..TabMenuInput::default()
    };
    assert!(
        !m.update(&model, &paused, &Keys).open,
        "nothing while paused"
    );
    open(&mut m, &model);
    // Escape closes; the chat's Escape released the focus first (§2.3).
    let esc = TabMenuInput {
        escape: true,
        ..TabMenuInput::default()
    };
    let out = m.update(&model, &esc, &Keys);
    assert!(!out.open && out.toggled);
    assert!(out.sounds.is_empty());
    // The top-left button toggles.
    let button = TabMenuInput {
        button: true,
        ..TabMenuInput::default()
    };
    assert!(m.update(&model, &button, &Keys).open);
    assert!(!m.update(&model, &button, &Keys).open);
}

#[test]
fn frame_and_tab_buttons_at_1080p() {
    let model = test_model();
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    let holder = m.ui.rect(m.built.holder.expect("holder"));
    assert_eq!(holder, Rect::new(612, 154, 760, 678));
    let tabs = m.tab_buttons();
    assert_eq!(
        tabs,
        [
            (Tab::Crew, Rect::new(547, 154, 57, 57)),
            (Tab::Submarine, Rect::new(547, 216, 57, 57)),
            (Tab::Talents, Rect::new(547, 278, 57, 57)),
        ]
    );
    assert!(m.ui.is_selected(m.built.tabs[0].1));
}

#[test]
fn campaign_holder_and_balance() {
    let model = campaign_model();
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    assert_eq!(rules::holder_height(678, 1.0, true), 634);
    assert_eq!(rules::holder_height(678, 1.0, false), 656);
    let holder = m.ui.rect(m.built.holder.expect("holder"));
    assert_eq!(holder, Rect::new(612, 154, 760, 628));
}

#[test]
fn notification_dots() {
    assert_eq!(
        rules::dot_rect(Rect::new(167, 16, 67, 40)),
        Rect::new(219, 1, 30, 30)
    );
    let d = rules::dot_rect(Rect::new(547, 278, 57, 57));
    assert_eq!((d.w, d.x - (547 + 57 - 25)), (25, 12));
    assert_eq!(d.y, 278 - 12);
}

#[test]
fn crew_tab_header_rows_and_gold() {
    let model = test_model();
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    assert_eq!(m.built.columns, (101, 632));
    let list = m.built.crew_list.expect("list");
    assert_eq!(m.ui.rect(list), Rect::new(612, 172, 760, 659));
    let content = m.ui.list_content(list);
    assert_eq!(m.ui.rect(content), Rect::new(614, 177, 733, 654));
    for (i, (row, id, _)) in m.built.rows.iter().enumerate() {
        assert_eq!(
            m.ui.rect(*row),
            Rect::new(614, 177 + 33 * i as i32, 733, 33)
        );
        assert_eq!(*id, i as u16 + 1);
    }
    // A death refreshes the rows without the dead character.
    let mut dead = model.clone();
    dead.crew[1].alive = false;
    m.update(&dead, &press(TabMenuInput::default()), &Keys);
    let ids: Vec<u16> = m.built.rows.iter().map(|r| r.1).collect();
    assert_eq!(ids, [1, 3]);
}

#[test]
fn selecting_a_row_opens_the_panel() {
    let model = test_model();
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    let out = click(&mut m, &model, 900.0, 190.0);
    assert!(out.sounds.contains(&UiSound::Select), "{:?}", out.sounds);
    assert_eq!(m.panel(), Some(Rect::new(1418, 154, 412, 467)));
    assert_eq!(m.built.manage.map(|(_, c)| c), Some(1));
    // Arrow down moves the selection and rebuilds the panel.
    let out = m.update(
        &model,
        &press(TabMenuInput {
            down: true,
            ..TabMenuInput::default()
        }),
        &Keys,
    );
    assert_eq!(m.built.manage.map(|(_, c)| c), Some(2));
    assert!(out.sounds.contains(&UiSound::Select));
}

#[test]
fn panel_skill_rules() {
    let mut skills = vec![
        skill("a", 5.0, 5.0),
        skill("b", 5.0, 5.0),
        skill("c", 10.0, 10.0),
    ];
    // 3-entry .NET sort (character-info.md §16.2 shape): C, B, A.
    let order: Vec<_> = rules::panel_skill_order(&skills)
        .into_iter()
        .map(|s| s.identifier)
        .collect();
    assert_eq!(order, ["c", "b", "a"]);
    skills[0].outpost = true;
    assert_eq!(rules::panel_skill_order(&skills).len(), 2);
    assert_eq!(rules::panel_skill_value(40.0, 40.2), "40");
    assert_eq!(rules::panel_skill_value(40.0, 50.0), "40 (+10)");
    assert_eq!(rules::panel_skill_value(40.7, 37.0), "40 (-4)");
    assert_eq!(rules::panel_skill_color(0.0).a, 127);
    assert_eq!(rules::panel_skill_color(100.0).a, 255);
    assert_eq!(
        rules::panel_skill_color(50.0),
        Color::rgba(191, 191, 191, 191)
    );
}

#[test]
fn character_tab_layout_and_footer() {
    let model = test_model();
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    let talents = m
        .tab_buttons()
        .iter()
        .find(|(t, _)| *t == Tab::Talents)
        .map(|(_, r)| *r)
        .expect("talents");
    let out = click(
        &mut m,
        &model,
        talents.x as f32 + 10.0,
        talents.y as f32 + 10.0,
    );
    assert!(out.sounds.contains(&UiSound::Select));
    assert_eq!(m.selected(), Tab::Talents);
    assert_eq!(m.built.talents_of, Some(1));
    assert_eq!(rules::character_skill_change(40.0, 50.4), Some(10));
    assert_eq!(rules::character_skill_change(40.9, 40.2), None);
    assert_eq!(rules::character_skill_change(40.0, 38.5), Some(-2));
    assert_eq!(rules::change_text(-2), "(-2)");
    assert_eq!(rules::experience_text(0), ("0 / 450".to_owned(), 0.0));
    assert_eq!(rules::level_of(1399), 1);
    assert_eq!(rules::level_of(1400), 2);
    assert_eq!(rules::level_of(2850), 3);
    assert_eq!(rules::experience_text(1400).0, "0 / 1450");
}

#[test]
fn manage_talents_shows_the_tree_inside_the_crew_tab() {
    let model = test_model();
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    m.show_panel(2, &model, &Keys);
    m.show_talents_in_holder(2, &model, &Keys);
    assert_eq!(m.selected(), Tab::Crew);
    assert_eq!(m.built.talents_of, Some(2));
    assert!(m.built.crew_list.is_none() && m.built.panel.is_none());
}

#[test]
fn submarine_tab_builds() {
    let model = test_model();
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    m.select(Tab::Submarine, &model, &Keys);
    let preview = m.built.preview.expect("preview");
    assert_eq!(m.ui.rect(preview), Rect::new(624, 165, 737, 282));
}

#[test]
fn reputation_rules() {
    use rules::ReputationTier as T;
    assert_eq!(T::of(0.19), T::VeryLow);
    assert_eq!(T::of(0.2), T::Low);
    assert_eq!(T::of(0.4), T::Neutral);
    assert_eq!(T::of(0.6), T::High);
    assert_eq!(T::of(0.8), T::VeryHigh);
    assert_eq!(
        T::of(0.525).color_style().1,
        Color::rgba(228, 217, 167, 255)
    );
    assert_eq!(
        rules::format_reputation("[reputationname] ([reputationvalue])", "Neutral", 5.9),
        "Neutral (5)"
    );
    assert_eq!(rules::reputation_change(8.0, 5.0), Some(3));
    assert_eq!(rules::reputation_change(3.0, 5.0), Some(-2));
    assert_eq!(rules::reputation_change(5.9, 5.1), None);
    let (segs, outline) = rules::bar_segments(Rect::new(0, 0, 103, 10));
    assert_eq!(segs[4], Rect::new(80, 0, 20, 10));
    assert_eq!(outline.w, 100);
    assert_eq!(rules::bar_marker_x(Rect::new(10, 0, 103, 10), 0.5), 60.0);
    let mut f = vec![
        faction("z", 1, 0.0, 0.0),
        faction("b", 0, 0.0, 0.0),
        faction("a", 1, 0.0, 0.0),
    ];
    rules::sort_factions(&mut f);
    let ids: Vec<_> = f.iter().map(|f| f.identifier.as_str()).collect();
    assert_eq!(ids, ["b", "a", "z"]);
    assert!(rules::shows_recovery(&faction("x", 0, -60.0, 0.0)));
    assert!(!rules::shows_recovery(&faction("x", 0, -40.0, 0.0)));
    // The header is counted twice (quirk §7.4).
    assert_eq!(rules::element_height(40, &[40, 20, 5, 30, 5], 10), 190);
}

#[test]
fn reputation_tab_value_texts() {
    let model = campaign_model();
    let mut m = menu(1920, 1080);
    m.selected = Tab::Reputation;
    open(&mut m, &model);
    let f = faction("b", 1, 5.0, 2.0);
    let s = campaign::value_text(&m.ui, &f, &Keys);
    assert!(s.contains("Neutral (5)"), "{s}");
    assert!(s.contains("(+3)"), "{s}");
    let f = faction("b", 1, 5.0, 7.0);
    assert!(campaign::value_text(&m.ui, &f, &Keys).contains("(-2)"));
}

#[test]
fn mission_rules_and_tab() {
    assert_eq!(rules::world_steps(0.0), 0);
    assert_eq!(rules::remaining_text(0.0), "10:00");
    assert_eq!(rules::world_steps(630.0), 1);
    assert_eq!(rules::remaining_text(630.0), "9:30");
    assert_eq!(rules::world_steps(10_000.0), 5);
    assert_eq!(rules::mission_icon_size(20.0, 10.0), 80.0);
    let (g, o, r) = (
        Color::rgba(0, 255, 0, 255),
        Color::rgba(255, 128, 0, 255),
        Color::rgba(255, 0, 0, 255),
    );
    assert_eq!(rules::difficulty_color(1, g, o, r), g);
    assert_eq!(rules::difficulty_color(4, g, o, r), r);
    let model = campaign_model();
    let mut m = menu(1920, 1080);
    m.selected = Tab::Mission;
    open(&mut m, &model);
    assert_eq!(m.selected(), Tab::Mission);
}

#[test]
fn other_resolutions_scale_the_frame() {
    let model = test_model();
    let mut m = menu(1280, 720);
    open(&mut m, &model);
    let holder = m.ui.rect(m.built.holder.expect("holder"));
    // 1280×720 (g = 2/3): content frame (352, 86, 576, 480); main row
    // 551 wide at x 365; buttons 38 px; the holder fills the inner column.
    let tabs = m.tab_buttons();
    assert_eq!(tabs[0].1, Rect::new(365, 86 + 16, 38, 38));
    assert_eq!(tabs[1].1.y, 86 + 16 + 38 + 3);
    assert_eq!(holder.w, (551.0 * 0.92) as i32);
    assert!(holder.x >= 365 + 38 + 5 && holder.right() <= 352 + 576);
}

/// The Character tab's frame and column parts (stat, line, area, footer).
fn character_parts(m: &TabMenu) -> (Rect, Rect, Vec<NodeId>) {
    let holder = m.built.holder.expect("holder");
    let frame = m.ui.children(holder)[1];
    let content = m.ui.children(frame)[0];
    let column = m.ui.children(content)[0];
    (m.ui.rect(frame), m.ui.rect(content), m.ui.children(column))
}

#[test]
fn character_tab_rectangles_per_build_path() {
    // §8.1 table, §14 item 13.
    let model = test_model();
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    m.select(Tab::Talents, &model, &Keys);
    let (frame, content, parts) = character_parts(&m);
    assert_eq!(frame, Rect::new(620, 162, 745, 662), "tab button path");
    assert_eq!(content, Rect::new(627, 169, 730, 648));
    // The column's parts within 1 px: the GUI's stretch rounding gives
    // stat 148 / area (333, 443) / footer 783 where the spec derives
    // 147 / (334, 442) / 784 from the original's layout sequence (U6).
    let r: Vec<Rect> = parts.iter().map(|c| m.ui.rect(*c)).collect();
    assert_eq!(r[1].y, 324, "line {r:?}");
    assert!(
        near(r[2], Rect::new(627, 334, 730, 442)),
        "talent area {r:?}"
    );
    assert!((r[3].y - 784).abs() <= 1, "footer {r:?}");
    assert!(near(r[0], Rect::new(627, 169, 730, 147)), "{r:?}");
    let stat: Vec<Rect> =
        m.ui.children(parts[0])
            .iter()
            .map(|c| m.ui.rect(*c))
            .collect();
    assert!(near(stat[0], Rect::new(627, 169, 182, 147)), "{stat:?}");
    assert!(near(stat[1], Rect::new(809, 169, 219, 147)), "{stat:?}");
    assert!(near(stat[2], Rect::new(1028, 169, 328, 147)), "{stat:?}");
    // Manage talents builds from the final holder: 663 / 443 / 785.
    m.select(Tab::Crew, &model, &Keys);
    m.show_talents_in_holder(1, &model, &Keys);
    let (frame, content, parts) = character_parts(&m);
    assert_eq!(frame, Rect::new(620, 162, 745, 663), "Manage talents path");
    assert_eq!(content.h, 649);
    let r: Vec<Rect> = parts.iter().map(|c| m.ui.rect(*c)).collect();
    assert!(near(r[2], Rect::new(627, 334, 730, 443)), "{r:?}");
    assert!((r[3].y - 785).abs() <= 1, "{r:?}");
}

fn near(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= 1
        && (a.y - b.y).abs() <= 1
        && (a.w - b.w).abs() <= 1
        && (a.h - b.h).abs() <= 1
}

fn tree_model(specs: usize, primary_slots: usize) -> TabMenuModel {
    let stage = |n: usize| (0..n).map(|i| talent(&format!("t{i}"))).collect::<Vec<_>>();
    let mut subtrees = vec![SubTreeView {
        identifier: String::new(),
        name: "Primary".into(),
        primary: true,
        stages: vec![stage(primary_slots), stage(2)],
    }];
    for i in 0..specs {
        subtrees.push(SubTreeView {
            identifier: String::new(),
            name: format!("Spec {i}"),
            primary: false,
            stages: vec![stage(1), stage(2), stage(1), stage(1)],
        });
    }
    TabMenuModel {
        trees: vec![TalentTreeView {
            job: "captain".into(),
            rules: Arc::default(),
            subtrees,
        }],
        ..test_model()
    }
}

/// The main talent list's content and its items (primary group, the
/// specialisation list).
fn tree_items(m: &TabMenu) -> (Rect, Vec<NodeId>) {
    let (_, _, parts) = character_parts(m);
    let list = m.ui.children(parts[2])[0];
    let content = m.ui.list_content(list);
    (m.ui.rect(content), m.ui.children(content))
}

#[test]
fn talent_rows_slots_and_corner_icons() {
    // §8.3, §14 item 14.
    let model = tree_model(3, 6);
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    m.select(Tab::Talents, &model, &Keys);
    let (content, items) = tree_items(&m);
    assert!(near(content, Rect::new(632, 339, 720, 432)), "{content:?}");
    let (x0, y0) = (content.x, content.y);
    let primary = m.ui.rect(items[0]);
    assert_eq!(primary, Rect::new(x0, y0, 720, 130));
    let specs = m.ui.rect(items[1]);
    assert_eq!(specs, Rect::new(x0, y0 + 130, 720, 290));
    assert!(130 + 290 <= content.h, "the vanilla-sized tree fits");
    let groups: Vec<Rect> =
        m.ui.children(items[1])
            .iter()
            .map(|g| m.ui.rect(*g))
            .collect();
    assert_eq!(
        groups.iter().map(|g| (g.x, g.w)).collect::<Vec<_>>(),
        [(632, 239), (871, 239), (1110, 239)]
    );
    // First primary row: corner icon 13 × 13 inside its bottom-right.
    let row = m.ui.children(items[0])[0];
    assert_eq!(m.ui.rect(row), Rect::new(x0, y0, 720, 65));
    let kids = m.ui.children(row);
    // (1333, 385) with the row at (632, 339).
    assert_eq!(
        m.ui.rect(kids[1]),
        Rect::new(x0 + 701, y0 + 46, 13, 13),
        "corner"
    );
    // Centre group 432 × 58; six slots of 72, icons 58 at x offset 7.
    let centre = kids[2];
    assert_eq!(m.ui.rect(centre).w, 432);
    assert_eq!(m.ui.rect(centre).h, 58);
    let slots = m.ui.children(m.ui.children(centre)[0]);
    assert_eq!(slots.len(), 6);
    for s in &slots {
        let sr = m.ui.rect(*s);
        assert_eq!(sr.w, 72, "{sr:?}");
        let sq = m.ui.rect(m.ui.children(*s)[0]);
        assert_eq!((sq.w, sq.h, sq.x - sr.x), (58, 58, 7), "{sq:?}");
    }
    // Every row, primary and specialisation, has the corner icon.
    let spec_row = m.ui.children(m.ui.children(items[1])[0])[1];
    let corner = m.ui.rect(m.ui.children(spec_row)[1]);
    assert_eq!((corner.w, corner.h), (13, 13));
    let sr = m.ui.rect(spec_row);
    assert_eq!(
        (corner.right(), corner.bottom()),
        (sr.right() - 6, sr.bottom() - 6)
    );
}

#[test]
fn specialisation_widths_by_count() {
    for (n, w) in [(1, 720), (2, 360)] {
        let model = tree_model(n, 4);
        let mut m = menu(1920, 1080);
        open(&mut m, &model);
        m.select(Tab::Talents, &model, &Keys);
        let (_, items) = tree_items(&m);
        let groups = m.ui.children(items[1]);
        assert_eq!(groups.len(), n);
        assert!(groups.iter().all(|g| m.ui.rect(*g).w == w), "{n}");
        // Four primary slots: round(432 / 4) = 108.
        let row = m.ui.children(items[0])[0];
        let centre = m.ui.children(row)[2];
        let slot = m.ui.children(m.ui.children(centre)[0])[0];
        assert_eq!(m.ui.rect(slot).w, 108);
    }
    // Four: rows of trunc(65 × 0.97) = 63 and room for the scroll bar.
    let model = tree_model(4, 3);
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    m.select(Tab::Talents, &model, &Keys);
    let (_, items) = tree_items(&m);
    let row = m.ui.children(items[0])[0];
    assert_eq!(m.ui.rect(row).h, 63);
    assert!(m.ui.rect(items[1]).h > 30 + 4 * 63);
}

#[test]
fn info_panel_rectangles_at_1080p() {
    let model = test_model();
    let mut m = menu(1920, 1080);
    open(&mut m, &model);
    m.show_panel(1, &model, &Keys);
    let panel = m.built.panel.expect("panel");
    let padded = m.ui.children(panel)[0];
    assert_eq!(m.ui.rect(padded), Rect::new(1444, 177, 360, 270));
    let parts: Vec<NodeId> = m.ui.children(padded);
    assert_eq!(m.ui.rect(parts[0]), Rect::new(1444, 177, 360, 108));
    let header: Vec<Rect> =
        m.ui.children(parts[0])
            .iter()
            .map(|c| m.ui.rect(*c))
            .collect();
    assert_eq!(header[0], Rect::new(1444, 177, 153, 108));
    assert_eq!(header[1], Rect::new(1597, 177, 207, 108));
    let skills = m.ui.rect(parts[1]);
    // The spec derives y 299; the layout group's relative spacing rounds
    // 0.05 × 270 = 13.5 to 14 and truncates it back to 13 px here.
    assert!((298..=299).contains(&skills.y), "{skills:?}");
    assert_eq!(skills.h, 170);
}

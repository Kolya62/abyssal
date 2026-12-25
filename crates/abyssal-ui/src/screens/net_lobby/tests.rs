// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby with hand-written data: what every control reports, and what
//! stays when the data changes (`docs/specs/net-lobby-screen.md`, part A).
//! The layout with real texts is checked in `tests/net_screens_install.rs`.

use std::path::PathBuf;

use abyssal_core::collections::HashMap;
use abyssal_formats::sub_info::SubInfo;

use super::settings::{CarouselKey, DropKey, SliderKey, TickKey};
use super::*;
use crate::input::{InputEvent, Key, MouseButton};
use crate::rect::Rect;
use crate::screens::new_game::{CrewArt, SubEntry, SubOrigin};
use crate::style::{StyleRegistry, StyleSource};
use crate::ui::{UiResources, UiSound};

pub(crate) struct Keys;

impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        key.to_owned()
    }
    fn own(&self, key: &str, _: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

const STYLE: &str = r#"<style>
  <GUIButton color="255,255,255,255"><Size height="30"/></GUIButton>
  <GUIButtonSmall color="255,255,255,255"><Size height="20"/></GUIButtonSmall>
  <GUIFrame color="255,255,255,255"/>
  <GUITextBox color="255,255,255,255"><Size height="24"/></GUITextBox>
  <GUITextBoxNoIcon color="255,255,255,255"><Size height="24"/></GUITextBoxNoIcon>
  <GUITickBox color="255,255,255,255"><Size height="24"/></GUITickBox>
  <GUIListBox color="255,255,255,255"/>
  <GUIDropDown color="255,255,255,255"><Size height="24"/><GUIListBox/></GUIDropDown>
  <GUISlider><Size height="24"/><GUIFrameHorizontal/><GUIButtonHorizontal/></GUISlider>
  <ListBoxElement color="0,0,0,0"/>
</style>"#;

/// Styles without fonts: texts have no size, everything else has.
pub(crate) fn plain_ui(screen: (u32, u32)) -> Ui {
    let doc = abyssal_xml::Document::parse(STYLE).expect("style fixture");
    let resolve = |_: &str| -> Option<PathBuf> { None };
    let styles = StyleRegistry::build(&[StyleSource {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let res = UiResources {
        styles: Arc::new(styles),
        fonts: Arc::new(HashMap::default()),
        install_root: Arc::from(Path::new("/nonexistent")),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    Ui::new(res, screen).expect("ui")
}

const HUMAN: &str = r##"<Character speciesname="human"
    haircolors="(#102030,1)" facialhaircolors="(#706050,1)" skincolors="(#ff0000,1)">
  <Heads>
    <Head tags="head1,male" sheetindex="0,0"/>
    <Head tags="head1,female" sheetindex="1,0"/>
  </Heads>
  <Vars><Var var="GENDER" tags="female,male"/></Vars>
  <MenuCategory var="GENDER"/>
  <HeadAttachments>
    <Wearable type="Hair" tags="male"><sprite texture="hair.png" sheetindex="0,0"/></Wearable>
  </HeadAttachments>
</Character>"##;

fn content() -> LobbyContent {
    let human = abyssal_xml::Document::parse(HUMAN).expect("human");
    let job = |id: &str| LobbyJob {
        identifier: id.into(),
        color: Color::WHITE,
        variants: vec![JobVariantView::default(); 2],
        skills: vec![("helm".into(), [20, 30])],
    };
    LobbyContent {
        jobs: ["captain", "engineer", "medic", "assistant"]
            .map(job)
            .into(),
        art: CrewArt::new(&human.root, None, None, &|_| None).map(Arc::new),
        difficulties: vec!["Easy".into(), "Hard".into()],
        biomes: vec![Choice {
            identifier: "caverns".into(),
            name: "Caverns".into(),
        }],
        perks: [
            (1, "kit", None),
            (2, "betterkit", Some("kit")),
            (3, "gun", None),
        ]
        .map(|(number, id, needs): (u32, &str, Option<&str>)| LobbyPerk {
            identifier: id.into(),
            number,
            name: id.into(),
            category: "all".into(),
            category_name: "All".into(),
            cost: 2,
            prerequisite: needs.map(str::to_owned),
            needs_submarine: true,
            ..LobbyPerk::default()
        })
        .into(),
        ..LobbyContent::default()
    }
}

fn sub(name: &str, price: i32) -> LobbySub {
    let xml = format!(r#"<Submarine name="{name}" price="{price}" type="Player"/>"#);
    let doc = abyssal_xml::Document::parse(&xml).expect("sub");
    LobbySub {
        key: SubKey {
            name: name.into(),
            hash: format!("hash of {name}"),
        },
        class: "Scout".into(),
        price,
        campaign_compatible: true,
        local: Some(Arc::new(SubEntry {
            info: SubInfo::from_root(Path::new("x.sub"), &doc.root),
            origin: SubOrigin::Vanilla,
            vanilla: true,
            downloaded: false,
            preview: None,
        })),
        ..LobbySub::default()
    }
}

fn data() -> LobbyData {
    let client = |id: u8, name: &str| LobbyClient {
        id,
        name: name.into(),
        can_be_kicked: id != 1,
        me: id == 2,
        ..LobbyClient::default()
    };
    let shuttle = |name: &str| LobbySub {
        shuttle: true,
        ..sub(name, 10)
    };
    let mission = |id: &str, pvp: bool, selected: bool| LobbyMissionType {
        identifier: id.into(),
        coop: !pvp,
        pvp,
        selected,
        accent: None,
    };
    LobbyData {
        server: ServerView {
            name: "Server".into(),
            message: "Hello".into(),
            ..ServerView::default()
        },
        modes: ["sandbox", "mission", "pvp", "multiplayercampaign"]
            .map(LobbyMode::new)
            .into(),
        selected_mode: 1,
        subs: vec![
            sub("Orca", 300),
            sub("Camel", 100),
            shuttle("Tern"),
            shuttle("Skua"),
            sub("Zander", 200),
        ],
        selected_sub: Some(0),
        selected_shuttle: Some(2),
        starting_money: 250,
        mission_types: vec![
            mission("Cargo", false, true),
            mission("Nest", false, false),
            mission("Combat", true, false),
        ],
        settings: LobbySettings {
            level_seed: "seed".into(),
            traitor_probability: 0.5,
            ..LobbySettings::default()
        },
        clients: vec![client(1, "Host"), client(2, "Me"), client(3, "Guest")],
        me: MyCharacter {
            name: "Me".into(),
            appearance: Appearance {
                tags: vec!["head1".into(), "male".into()],
                hair: 1,
                hair_color: [0x10, 0x20, 0x30, 255],
                facial_hair_color: [0x70, 0x60, 0x50, 255],
                skin_color: [255, 0, 0, 255],
                ..Appearance::default()
            },
            jobs: vec![job("captain", 1), job("medic", 0)],
            ..MyCharacter::default()
        },
        may: LobbyPermissions {
            select_sub: true,
            select_mode: true,
            manage_settings: true,
            manage_round: true,
            kick: true,
            ban: true,
            ..LobbyPermissions::default()
        },
        ..LobbyData::default()
    }
}

fn job(id: &str, variant: usize) -> JobChoice {
    JobChoice {
        identifier: id.into(),
        variant,
    }
}

fn key(name: &str) -> SubKey {
    SubKey {
        name: name.into(),
        hash: format!("hash of {name}"),
    }
}

fn say(id: u64, text: &str) -> LobbyChatLine {
    LobbyChatLine {
        id,
        time: "12:00".into(),
        prefix: ChatPrefix::None,
        sender: "Guest".into(),
        text: text.into(),
        color: Color::WHITE,
        sound: Some(UiSound::ChatMessage),
    }
}

pub(super) struct Fixture {
    pub ui: Ui,
    pub lobby: LobbyScreen,
    data: LobbyData,
}

impl Fixture {
    fn new(data: LobbyData) -> Self {
        let mut ui = plain_ui((1920, 1080));
        let lobby = LobbyScreen::build(&mut ui, &Keys, Arc::new(content()), &data);
        let mut f = Self { ui, lobby, data };
        assert_eq!(f.run(3), [], "nothing is reported on its own");
        f.ui.take_sounds();
        f
    }

    pub fn with(change: impl FnOnce(&mut LobbyData)) -> Self {
        let mut d = data();
        change(&mut d);
        Self::new(d)
    }

    pub fn step(&mut self, dt: f32) -> Vec<LobbyAction> {
        let events = self.ui.update(dt);
        self.lobby.update(&mut self.ui, &events, dt, &Keys)
    }

    pub fn run(&mut self, frames: usize) -> Vec<LobbyAction> {
        (0..frames).flat_map(|_| self.step(0.016)).collect()
    }

    /// The caller reports a change.
    pub fn change(&mut self, change: impl FnOnce(&mut LobbyData)) {
        change(&mut self.data);
        self.lobby.set_data(&mut self.ui, &Keys, &self.data);
    }

    fn point(&mut self, at: [f32; 2]) -> Vec<LobbyAction> {
        self.ui.input(&InputEvent::PointerMoved(at));
        self.run(1)
    }

    fn press(&mut self, button: MouseButton, pressed: bool) -> Vec<LobbyAction> {
        self.ui.input(&InputEvent::Button { button, pressed });
        self.run(1)
    }

    pub fn click_with(&mut self, id: NodeId, button: MouseButton) -> Vec<LobbyAction> {
        let r = self.ui.rect(id);
        assert!(r.w > 0 && r.h > 0, "{r:?} can be clicked");
        // Near the left end: tick boxes react only there.
        let at = [(r.x + r.h.min(r.w) / 2) as f32, r.center()[1] as f32];
        let mut out = self.point(at);
        out.extend(self.press(button, true));
        out.extend(self.press(button, false));
        out.extend(self.run(2));
        out
    }

    pub fn click(&mut self, id: NodeId) -> Vec<LobbyAction> {
        // Not a double click.
        let mut out = self.step(0.5);
        out.extend(self.click_with(id, MouseButton::Left));
        out
    }

    /// Clicks the `n`th button of the open box.
    pub fn answer(&mut self, n: usize) -> Vec<LobbyAction> {
        let button = self.lobby.dialog.as_ref().expect("a box is open").buttons()[n];
        self.click(button)
    }

    pub fn type_text(&mut self, text: &str) -> Vec<LobbyAction> {
        self.ui.input(&InputEvent::Text(text.into()));
        self.run(1)
    }

    fn key(&mut self, key: Key) -> Vec<LobbyAction> {
        self.ui.input(&InputEvent::Key {
            key,
            pressed: true,
            repeat: false,
            code: None,
        });
        self.run(2)
    }

    fn sub_row(&self, name: &str) -> NodeId {
        let (_, _, rows) = self.lobby.subs.parts();
        let row = rows
            .iter()
            .find(|(i, _)| self.data.subs[*i].key.name == name);
        row.expect("the submarine is listed").1
    }

    fn marked_sub(&self) -> Option<String> {
        let (_, list, rows) = self.lobby.subs.parts();
        let marked = *self.ui.list_selection(list).first()?;
        let (i, _) = rows.iter().find(|r| r.1 == marked)?;
        Some(self.data.subs[*i].key.name.clone())
    }

    fn previewed(&self) -> Option<String> {
        Some(self.lobby.subs.previewed()?.0.name.clone())
    }

    pub fn player(&self, id: u8) -> NodeId {
        let (_, rows) = self.lobby.social.players();
        rows.iter().find(|r| r.0 == id).expect("listed").1
    }
}

fn setting(s: LobbySetting) -> Vec<LobbyAction> {
    vec![LobbyAction::Setting(s)]
}

#[test]
fn submarines_are_asked_for_and_voted_for() {
    let mut f = Fixture::new(data());
    let (_, _, rows) = f.lobby.subs.parts();
    let order: Vec<&str> = rows
        .iter()
        .map(|r| f.data.subs[r.0].key.name.as_str())
        .collect();
    assert_eq!(order, ["Camel", "Orca", "Skua", "Tern", "Zander"]);
    assert_eq!(f.marked_sub().as_deref(), Some("Orca"));
    assert_eq!(f.previewed().as_deref(), Some("Orca"));

    let row = f.sub_row("Camel");
    let asked = f.click(row);
    let camel = LobbyAction::SelectSub {
        sub: key("Camel"),
        enemy: false,
    };
    assert_eq!(asked, [camel]);
    assert_eq!(f.ui.take_sounds(), [UiSound::Select]);
    assert_eq!(f.marked_sub().as_deref(), Some("Camel"), "at once");
    assert_eq!(f.previewed().as_deref(), Some("Orca"), "still the server's");
    f.change(|d| d.selected_sub = Some(1));
    assert_eq!(f.previewed().as_deref(), Some("Camel"));
    let picture = f.lobby.subs.previewed().and_then(|p| p.1).expect("picture");
    assert_eq!(f.click(picture), [LobbyAction::PreviewSub(key("Camel"))]);

    // Without the permission nothing happens.
    f.change(|d| d.may.select_sub = false);
    let row = f.sub_row("Orca");
    assert_eq!(f.click(row), []);
    assert_eq!(f.marked_sub().as_deref(), Some("Camel"));

    // A vote needs none, and shows the submarine.
    f.change(|d| d.settings.vote_subs = true);
    let row = f.sub_row("Zander");
    assert_eq!(f.click(row), [LobbyAction::VoteSub(key("Zander"))]);
    assert_eq!(f.previewed().as_deref(), Some("Zander"));
    f.change(|d| d.subs[4].votes = 2);
    assert_eq!(f.marked_sub().as_deref(), Some("Zander"));
}

#[test]
fn missing_packages_are_asked_about() {
    let mut f = Fixture::with(|d| d.subs[1].missing_packages = vec!["Mod".into()]);
    let row = f.sub_row("Camel");
    assert_eq!(f.click(row), []);
    assert!(f.lobby.has_dialog());
    assert_eq!(f.answer(1), []);
    assert!(!f.lobby.has_dialog());
    f.click(row);
    let yes = f.answer(0);
    assert!(matches!(&yes[..], [LobbyAction::SelectSub { sub, .. }] if sub.name == "Camel"));
}

#[test]
fn the_campaign_warns_of_dear_submarines_and_is_left_after_a_question() {
    let mut f = Fixture::with(|d| {
        d.selected_mode = 3;
        d.selected_sub = Some(1);
        d.subs[2].campaign_compatible = false;
        d.subs[3].campaign_compatible = false;
    });
    let (_, _, rows) = f.lobby.subs.parts();
    let order: Vec<usize> = rows.iter().map(|r| r.0).collect();
    assert_eq!(order, [1, 4, 0, 3, 2], "by price, the unsuitable last");
    let row = f.sub_row("Orca");
    assert_eq!(f.click(row).len(), 1, "asked for all the same");
    assert!(f.lobby.has_dialog());
    f.answer(0);
    assert!(!f.lobby.has_dialog());

    let (_, modes) = f.lobby.modes.parts();
    assert_eq!(f.click(modes[0]), []);
    assert_eq!(f.answer(1), []);
    f.click(modes[0]);
    assert_eq!(f.answer(0), [LobbyAction::SelectMode(0)]);
}

#[test]
fn modes_wait_for_the_server() {
    let mut f = Fixture::new(data());
    let (list, rows) = f.lobby.modes.parts();
    assert_eq!(f.click(rows[0]), [LobbyAction::SelectMode(0)]);
    assert_eq!(f.ui.list_selection(list), [rows[1]], "not yet");
    f.change(|d| d.selected_mode = 0);
    assert_eq!(f.ui.list_selection(list), [rows[0]]);
    f.change(|d| {
        d.may.select_mode = false;
        d.settings.vote_modes = true;
    });
    assert_eq!(f.click(rows[2]), [LobbyAction::VoteMode(2)]);
    assert_eq!(f.ui.list_selection(list), [rows[2]]);
    // Not while a round is running.
    f.change(|d| d.round_running = true);
    assert_eq!(f.click(rows[1]), []);
}

#[test]
fn teams_in_pvp() {
    let mut f = Fixture::with(|d| {
        d.selected_mode = 2;
        d.selected_enemy_sub = Some(4);
        d.settings.pvp_players_choose = true;
        d.settings.pvp_balance_threshold = 1;
    });
    let row = f.sub_row("Camel");
    assert_eq!(f.click(row), [], "a team first");
    let (_, _, teams) = f.lobby.character.parts().expect("character");
    assert!(f.ui.is_flashing(teams[0]) && f.ui.is_flashing(teams[2]));
    assert_eq!(f.click(teams[2]), [LobbyAction::Team(Team::Team2)]);
    f.change(|d| {
        d.me.team = Team::Team2;
        d.clients[1].team = Team::Team2;
        d.team_sizes = [0, 1];
    });
    assert_eq!(f.marked_sub().as_deref(), Some("Zander"), "of my team");
    let row = f.sub_row("Camel");
    let asked = f.click(row);
    assert!(matches!(
        &asked[..],
        [LobbyAction::SelectSub { enemy: true, .. }]
    ));
    // Two in one team and none in the other: no third.
    f.change(|d| {
        d.me.team = Team::None;
        d.clients[1].team = Team::None;
        d.clients[0].team = Team::Team1;
        d.clients[2].team = Team::Team1;
        d.team_sizes = [2, 0];
    });
    assert!(!f.ui.is_enabled(teams[0]));
    assert!(f.ui.is_enabled(teams[2]) && !f.ui.is_enabled(teams[1]));
    // Team chat only in a team.
    assert!(!f.ui.is_visible(f.lobby.social.mode()));
    f.change(|d| d.me.team = Team::Team1);
    assert!(f.ui.is_visible(f.lobby.social.mode()));
}

#[test]
fn mission_types() {
    let mut f = Fixture::new(data());
    let ([all, nearly], ticks) = f.lobby.missions.parts();
    let names: Vec<&str> = ticks.iter().map(|t| t.1.as_str()).collect();
    assert_eq!(names, ["Cargo", "Nest"], "those of the mode");
    let add = |s: &str| LobbyAction::AddMissionType(s.into());
    let remove = |s: &str| LobbyAction::RemoveMissionType(s.into());
    assert_eq!(f.click(ticks[1].0), [add("Nest")]);
    assert_eq!(f.click(ticks[0].0), [remove("Cargo")]);
    assert_eq!(f.click(ticks[1].0), [add("Cargo"), remove("Nest")]);
    assert!(f.ui.ticked(ticks[0].0));
    assert_eq!(f.click(all), [add("Cargo"), add("Nest")]);
    assert_eq!(f.click(nearly), [add("Cargo"), remove("Nest")]);
    f.change(|d| d.may.manage_settings = false);
    assert_eq!(f.click(ticks[1].0), []);
}

#[test]
fn sliders_report_when_released() {
    let mut f = Fixture::new(data());
    let slider = f.lobby.settings.slider(SliderKey::Difficulty).clone();
    let handle = f.ui.rect(f.ui.children(slider.bar)[1]);
    let track = f.ui.rect(slider.bar);
    let y = handle.center()[1] as f32;
    f.point([handle.center()[0] as f32, y]);
    assert_eq!(f.press(MouseButton::Left, true), []);
    assert_eq!(f.point([track.right() as f32 - 1.0, y]), [], "still held");
    // The server's value does not tear it away.
    f.change(|d| d.settings.difficulty = 5.0);
    assert!(slider.value(&f.ui) > 50.0);
    let out = f.press(MouseButton::Left, false);
    let [LobbyAction::Setting(LobbySetting::Difficulty(v))] = out[..] else {
        panic!("{out:?}");
    };
    assert!(v > 90.0 && v.fract() == 0.0, "{v}");
    f.change(|d| d.settings.difficulty = 7.0);
    assert_eq!(slider.value(&f.ui).round(), 7.0);
    assert_eq!(f.run(2), []);
}

#[test]
fn the_transport_time_has_no_limit_at_its_end() {
    let f = Fixture::with(|d| d.settings.max_transport_time = 0.0);
    let slider = f.lobby.settings.slider(SliderKey::Transport);
    assert_eq!(slider.position(&f.ui), 1.0);
    assert_eq!(f.ui.words(slider.label).as_deref(), Some("Unlimited"));
    let slider = f.lobby.settings.slider(SliderKey::Interval);
    assert_eq!(slider.value(&f.ui), 300.0);
}

#[test]
fn other_settings() {
    let mut f = Fixture::new(data());
    let bots = f.lobby.settings.carousel(CarouselKey::BotCount).arrows();
    assert_eq!(f.click(bots[0]), setting(LobbySetting::BotCount(16)));
    assert_eq!(f.click(bots[1]), setting(LobbySetting::BotCount(0)));
    let mode = f
        .lobby
        .settings
        .carousel(CarouselKey::BotSpawnMode)
        .arrows();
    let fill = LobbySetting::BotSpawnMode(BotSpawnMode::Fill);
    assert_eq!(f.click(mode[1]), setting(fill));
    let respawn = f.lobby.settings.carousel(CarouselKey::Respawn).arrows();
    let between = LobbySetting::RespawnMode(RespawnMode::BetweenRounds);
    assert_eq!(f.click(respawn[1]), setting(between));
    // Permadeath is for the campaign.
    let mid = LobbySetting::RespawnMode(RespawnMode::MidRound);
    assert_eq!(f.click(respawn[1]), setting(mid));
    let shuttle = f.lobby.settings.tick(TickKey::Shuttle);
    assert_eq!(f.click(shuttle), setting(LobbySetting::UseShuttle(false)));
    let ([less, more], _) = f.lobby.settings.danger();
    assert_eq!(f.click(more), setting(LobbySetting::TraitorDangerStep(1)));
    assert_eq!(f.click(less), setting(LobbySetting::TraitorDangerStep(-1)));

    let choose = |f: &mut Fixture, key: DropKey, n: usize| {
        let drop = f.lobby.settings.drop(key);
        assert_eq!(f.click(drop), []);
        let (_, list) = f.ui.drop_down_parts(drop).expect("dropdown");
        let entry = f.ui.list_items(list)[n];
        f.click(entry)
    };
    let caverns = LobbySetting::Biome("caverns".into());
    assert_eq!(choose(&mut f, DropKey::Biome, 1), setting(caverns));
    assert_eq!(
        choose(&mut f, DropKey::Shuttle, 1),
        [LobbyAction::SelectShuttle(key("Skua"))]
    );

    let seed = f.lobby.settings.seed();
    f.click(seed);
    assert_eq!(f.type_text("X"), []);
    f.change(|d| d.settings.level_seed = "other".into());
    let typed = f.ui.text_box_text(seed);
    assert!(typed.contains('X'), "typing goes on: {typed}");
    assert_eq!(f.key(Key::Enter), setting(LobbySetting::LevelSeed(typed)));
}

#[test]
fn what_may_not_be_changed_is_disabled() {
    let mut f = Fixture::new(data());
    let slider = |f: &Fixture, k| f.ui.is_enabled(f.lobby.settings.slider(k).bar);
    let tick = |f: &Fixture, k| f.ui.is_enabled(f.lobby.settings.tick(k));
    assert!(slider(&f, SliderKey::Interval) && slider(&f, SliderKey::LossOnDeath));
    assert!(!slider(&f, SliderKey::ReplaceCost) && !tick(&f, TickKey::Ironman));
    f.change(|d| d.settings.respawn_mode = RespawnMode::BetweenRounds);
    assert!(!slider(&f, SliderKey::Interval) && !tick(&f, TickKey::Shuttle));
    assert!(slider(&f, SliderKey::LossOnDeath));
    f.change(|d| {
        d.selected_mode = 3;
        d.settings.respawn_mode = RespawnMode::Permadeath;
    });
    assert!(slider(&f, SliderKey::ReplaceCost) && tick(&f, TickKey::Ironman));
    assert!(!slider(&f, SliderKey::LossOnDeath) && !slider(&f, SliderKey::Difficulty));
    f.change(|d| d.settings.ironman = true);
    assert!(!slider(&f, SliderKey::ReplaceCost) && tick(&f, TickKey::Ironman));
    let ([less, _], _) = f.lobby.settings.danger();
    assert!(f.ui.is_enabled(less));
    f.change(|d| d.settings.traitor_probability = 0.0);
    assert!(!f.ui.is_enabled(less));
    f.change(|d| d.may.manage_settings = false);
    assert!(!slider(&f, SliderKey::Traitors) && !tick(&f, TickKey::Ironman));
}

#[test]
fn name_and_ticks() {
    let mut f = Fixture::with(|d| d.me.ready = true);
    let (name, ..) = f.lobby.character.parts().expect("character");
    let [_, ready, ..] = f.lobby.bottom.others();
    f.click(name);
    f.type_text("\u{1}!");
    let out = f.key(Key::Enter);
    let Some(LobbyAction::Name(new)) = out.first() else {
        panic!("{out:?}");
    };
    assert!(new.contains('!') && !new.contains('\u{1}'), "{new:?}");
    assert_eq!(out[1..], [LobbyAction::Ready(false)]);
    assert!(!f.ui.ticked(ready));
    // A blank name is none.
    f.click(name);
    f.ui.set_text_box_text(name, "  ");
    assert_eq!(f.key(Key::Enter), []);
    assert_eq!(f.ui.text_box_text(name), "Me");

    assert_eq!(f.click(ready), [LobbyAction::Ready(true)]);
    let [spectate, afk] = f.lobby.character.ticks();
    assert_eq!(f.click(afk), [LobbyAction::Afk(true)]);
    assert_eq!(f.click(spectate), [LobbyAction::Spectate(true)]);
    assert!(f.lobby.character.parts().is_none(), "no character");
    assert_eq!(f.click(spectate), [LobbyAction::Spectate(false)]);
    assert!(f.lobby.character.parts().is_some());
    // Not allowed: gone, but not for the owner.
    f.change(|d| d.settings.allow_spectating = false);
    assert!(!f.ui.is_visible(spectate));
    f.change(|d| d.owner = true);
    assert!(f.ui.is_visible(spectate));
}

#[test]
fn jobs_are_chosen_swapped_and_removed() {
    let mut f = Fixture::new(data());
    let slot = |f: &Fixture, i| f.lobby.character.sheet().expect("sheet").0.slot(i);
    let choice = |f: &Fixture| f.lobby.character.sheet().expect("sheet").0.choice();
    // Another item set.
    let (_, numbers, ..) = slot(&f, 0);
    let jobs = |list: &[(&str, usize)]| {
        vec![LobbyAction::Jobs(
            list.iter().map(|(id, v)| job(id, *v)).collect(),
        )]
    };
    let out = f.click(numbers[0]);
    assert_eq!(out, jobs(&[("captain", 0), ("medic", 0)]));
    assert!(choice(&f).is_none(), "the slot itself was not clicked");
    // The first empty slot: a list, the chosen jobs last.
    let (button, ..) = slot(&f, 2);
    assert_eq!(f.click(button), []);
    let cards = choice(&f).expect("open");
    let order: Vec<usize> = cards.iter().map(|c| c.1).collect();
    assert_eq!(order, [1, 3, 0, 2]);
    // A number in the list changes only the card.
    assert_eq!(f.click(cards[0].2[1]), []);
    let cards = choice(&f).expect("still open");
    let out = f.click(cards[0].0);
    assert_eq!(out, jobs(&[("captain", 0), ("medic", 0), ("engineer", 1)]));
    assert!(choice(&f).is_none(), "all slots are filled");
    // A job of another slot: they swap.
    let (button, ..) = slot(&f, 0);
    f.click(button);
    let cards = choice(&f).expect("open");
    let medic = cards.iter().find(|c| c.1 == 2).expect("listed").0;
    let out = f.click(medic);
    assert_eq!(out, jobs(&[("medic", 0), ("captain", 0), ("engineer", 1)]));
    // A press beside the list closes it.
    let (button, ..) = slot(&f, 0);
    f.click(button);
    assert!(choice(&f).is_some());
    f.point([5.0, 5.0]);
    f.press(MouseButton::Left, true);
    f.press(MouseButton::Left, false);
    assert!(choice(&f).is_none());
    // The others move up.
    let (.., remove) = slot(&f, 0);
    let out = f.click(remove.expect("filled"));
    assert_eq!(out, jobs(&[("captain", 0), ("engineer", 1)]));
    // The window about a job, and the preview of an item set.
    let (_, numbers, info, _) = slot(&f, 0);
    f.click(info.expect("filled"));
    assert!(f.lobby.escape(&mut f.ui) && !f.lobby.escape(&mut f.ui));
    f.click(info.expect("filled"));
    let overlays = |f: &Fixture| f.lobby.character.sheet().expect("sheet").0.overlays();
    let close = overlays(&f).1.expect("window");
    f.click(close);
    assert!(overlays(&f).1.is_none());
    let r = f.ui.rect(numbers[1]);
    f.point(r.center().map(|v| v as f32));
    f.run(1);
    assert_eq!(overlays(&f).0, Some((0, 1)));
    f.point([5.0, 1000.0]);
    f.run(1);
    assert_eq!(overlays(&f).0, None);
}

#[test]
fn the_look_is_reported_once() {
    let mut f = Fixture::new(data());
    let look = |f: &Fixture| f.lobby.character.sheet().expect("sheet").1.appearance();
    assert_eq!(look(&f).as_ref(), Some(&f.data.me.appearance));
    let (_, tabs, _) = f.lobby.character.parts().expect("character");
    assert_eq!(f.click(tabs[1]), []);
    let before = look(&f);
    // The dice may give the same look; that is no change.
    let new = (0..60).find_map(|_| {
        let dice = f
            .lobby
            .character
            .sheet()
            .expect("sheet")
            .1
            .randomize_button();
        let out = f.click(dice.expect("dice"));
        assert_eq!(out.is_empty(), look(&f) == before, "{out:?}");
        out.into_iter().next()
    });
    let Some(LobbyAction::Appearance(new)) = new else {
        panic!("{new:?}");
    };
    assert_eq!(look(&f).as_ref(), Some(&*new));
    f.change(|d| d.me.appearance = *new);
    assert_eq!(f.run(3), []);
    // The caller's look is shown, not reported.
    f.change(|d| d.me.appearance.tags = vec!["female".into(), "head1".into()]);
    assert_eq!(f.run(2), []);
    let shown = look(&f).expect("look");
    assert!(shown.tags.contains(&"female".to_owned()));
}

#[test]
fn chat() {
    let mut f = Fixture::new(data());
    let (_, _, input) = f.lobby.social.chat();
    assert_eq!(f.ui.keyboard_focus(), Some(input));
    f.type_text("hello");
    let hello = LobbyAction::Chat {
        text: "hello".into(),
        team: false,
    };
    assert_eq!(f.key(Key::Enter), [hello]);
    assert_eq!(f.ui.text_box_text(input), "");
    assert_eq!(f.ui.keyboard_focus(), Some(input), "ready for the next");
    assert_eq!(f.key(Key::Enter), [], "nothing to send");
    f.key(Key::Up);
    assert_eq!(f.ui.text_box_text(input), "hello");
    f.key(Key::Down);
    assert_eq!(f.ui.text_box_text(input), "");
}

#[test]
fn changes_keep_what_the_player_was_doing() {
    let mut f = Fixture::with(|d| {
        for i in 0..40 {
            d.subs.push(sub(&format!("Sub {i:02}"), i));
        }
    });
    let (search, list, _) = f.lobby.subs.parts();
    f.ui.set_list_scroll(list, 0.6);
    f.type_text("half a sen");
    f.change(|d| {
        d.selected_mode = 0;
        d.clients.push(LobbyClient {
            id: 9,
            name: "New".into(),
            ..LobbyClient::default()
        });
        d.settings.bot_count = 3;
        d.chat.push(say(1, "hi"));
        d.server.name = "Renamed".into();
        d.subs[0].votes = 1;
    });
    f.run(2);
    let (_, _, input) = f.lobby.social.chat();
    assert_eq!(f.ui.text_box_text(input), "half a sen");
    assert_eq!(f.ui.keyboard_focus(), Some(input));
    let (_, list, _) = f.lobby.subs.parts();
    assert!((f.ui.list_scroll(list).0 - 0.6).abs() < 0.02);
    assert_eq!(f.lobby.settings.carousel(CarouselKey::BotCount).index(), 3);
    // The filter stays through a new list of submarines.
    f.click(search);
    f.type_text("sub 1");
    f.change(|d| {
        d.subs.remove(1);
    });
    f.run(1);
    let (_, _, rows) = f.lobby.subs.parts();
    let shown = rows.iter().filter(|r| f.ui.is_visible(r.1)).count();
    assert_eq!(shown, 10);
    assert_eq!(f.ui.text_box_text(search), "sub 1");
    // And the typed text moves into a new interface.
    let state = f.lobby.state(&f.ui);
    let mut ui = plain_ui((1280, 720));
    let mut lobby = LobbyScreen::build(&mut ui, &Keys, Arc::new(content()), &f.data);
    lobby.restore(&mut ui, &state);
    assert_eq!(lobby.state(&ui).chat, "half a sen");
}

#[test]
fn chat_lines_are_added_once_and_only_so_many() {
    let mut f = Fixture::with(|d| d.chat = vec![say(1, "a"), say(2, "b")]);
    assert_eq!(f.lobby.social.chat().1.len(), 2);
    f.change(|d| d.chat.push(say(3, "c")));
    assert_eq!(f.ui.take_sounds(), [UiSound::ChatMessage]);
    assert_eq!(f.lobby.social.chat().1.len(), 3);
    // The caller may drop old lines.
    f.change(|d| {
        d.chat.drain(..2);
        d.chat.extend((4..200).map(|i| say(i, "x")));
    });
    assert_eq!(f.lobby.social.chat().1.len(), 61);
}

#[test]
fn players_come_and_go() {
    let mut f = Fixture::new(data());
    let me = f.player(2);
    f.change(|d| {
        d.clients.remove(0);
        d.clients.insert(
            0,
            LobbyClient {
                id: 7,
                name: "First".into(),
                ..LobbyClient::default()
            },
        );
    });
    let (list, rows) = f.lobby.social.players();
    let ids: Vec<u8> = rows.iter().map(|r| r.0).collect();
    assert_eq!(ids, [7, 2, 3]);
    assert_eq!(f.player(2), me, "the row stayed");
    let order: Vec<NodeId> = rows.iter().map(|r| r.1).collect();
    assert_eq!(f.ui.list_items(list), order);
}

#[test]
fn players_are_muted_kicked_and_banned() {
    let mut f = Fixture::new(data());
    let guest = f.player(3);
    let open = |f: &mut Fixture| {
        assert_eq!(f.click(guest), []);
        f.lobby.dialog.as_ref().expect("window").buttons()
    };
    // Mute, ban, vote, kick, close.
    let buttons = open(&mut f);
    assert_eq!(buttons.len(), 5);
    let mute = LobbyAction::Mute {
        client: 3,
        muted: true,
    };
    assert_eq!(f.click(buttons[0]), [mute]);
    assert_eq!(f.click(buttons[2]), [LobbyAction::VoteKick(3)]);
    assert_eq!(f.click(buttons[2]), [], "once");
    f.click(buttons[3]);
    f.type_text(" rude ");
    let kick = LobbyAction::Kick {
        client: 3,
        reason: "rude".into(),
    };
    assert_eq!(f.answer(0), [kick]);
    assert!(!f.lobby.has_dialog());

    let buttons = open(&mut f);
    f.click(buttons[1]);
    let forever = LobbyAction::Ban {
        client: 3,
        reason: String::new(),
        duration: None,
    };
    assert_eq!(f.answer(0), [forever]);
    let buttons = open(&mut f);
    f.click(buttons[1]);
    let parts = f.lobby.dialog.as_ref().and_then(Dialog::ban_parts);
    let (forever, [days, hours]) = parts.expect("ban");
    let (days, hours) = (days.clone(), hours.clone());
    f.click(forever);
    f.click(days.buttons()[1]);
    f.click(days.buttons()[1]);
    f.ui.set_text_box_text(hours.field, "99");
    let out = f.answer(0);
    let [LobbyAction::Ban { duration, .. }] = &out[..] else {
        panic!("{out:?}");
    };
    let (days, hours) = (2, 24);
    assert_eq!(*duration, Some(BanDuration { days, hours }));

    // Nobody kicks the owner or themselves.
    let host = f.player(1);
    f.click(host);
    assert_eq!(f.lobby.dialog.as_ref().map(|d| d.buttons().len()), Some(2));
    assert!(f.lobby.escape(&mut f.ui));
    let me = f.player(2);
    f.click(me);
    assert_eq!(f.lobby.dialog.as_ref().map(|d| d.buttons().len()), Some(1));
    f.answer(0);
    // The window closes when its player leaves.
    f.click(guest);
    f.change(|d| {
        d.clients.pop();
    });
    assert!(!f.lobby.has_dialog());
}

#[test]
fn the_players_menu() {
    let mut f = Fixture::with(|d| d.may.kick = false);
    let guest = f.player(3);
    assert_eq!(f.click_with(guest, MouseButton::Right), []);
    let (menu, client, entries) = f.lobby.menu.clone().expect("menu");
    assert_eq!(client, 3);
    assert_eq!(entries[3], MenuEntry::VoteKick);
    let chosen = |f: &mut Fixture, n: usize| {
        let events = [UiEvent::MenuChosen(menu, n)];
        f.lobby.update(&mut f.ui, &events, 0.0, &Keys)
    };
    assert_eq!(chosen(&mut f, 3), [LobbyAction::VoteKick(3)]);
    assert!(f.lobby.menu.is_none());
    assert_eq!(chosen(&mut f, 3), [], "an old menu");
}

#[test]
fn starting_a_round() {
    let mut f = Fixture::with(|d| d.me.afk = true);
    let [_, join, end, start] = f.lobby.bottom.buttons();
    assert!(!f.ui.is_visible(join) && !f.ui.is_visible(end));
    let out = f.click(start);
    assert_eq!(out, [LobbyAction::Afk(false), LobbyAction::StartRound]);
    assert!(f.lobby.has_dialog() && !f.ui.is_enabled(start));
    assert!(!f.lobby.escape(&mut f.ui), "it cannot be closed");
    // No answer for ten seconds.
    f.step(9.0);
    assert!(f.lobby.has_dialog());
    f.step(1.5);
    assert!(!f.lobby.has_dialog() && f.ui.is_enabled(start));
    // The server refuses.
    f.click(start);
    f.lobby.stop_waiting(&mut f.ui);
    assert!(!f.lobby.has_dialog() && f.ui.is_enabled(start));
    // The round starts.
    f.click(start);
    f.change(|d| d.round_running = true);
    assert!(!f.lobby.has_dialog() && !f.ui.is_visible(start));
    f.run(2);
    assert_eq!(f.click(join), [LobbyAction::JoinRound]);
    assert_eq!(f.click(join), [], "it waits for the server");
    f.lobby.stop_waiting(&mut f.ui);
    assert_eq!(f.click(join), [LobbyAction::JoinRound]);
    assert_eq!(f.click(end), []);
    assert_eq!(f.answer(0), [LobbyAction::EndRound]);
    f.change(|d| d.may.manage_round = false);
    assert!(!f.ui.is_visible(end));
}

#[test]
fn the_rest_of_the_buttons() {
    let mut f = Fixture::with(|d| {
        d.transfer = Some(FileTransfer {
            title: "a.sub".into(),
            progress_text: "1 / 2".into(),
            progress: 0.5,
        });
        d.settings.restart_countdown = 65.0;
        d.settings.auto_restart = true;
    });
    let [leave, ..] = f.lobby.bottom.buttons();
    let [restart, _, countdown, cancel] = f.lobby.bottom.others();
    assert_eq!(f.click(cancel), [LobbyAction::CancelTransfer]);
    f.change(|d| d.transfer = None);
    f.run(2);
    assert_eq!(f.click(leave), []);
    assert_eq!(f.answer(1), []);
    f.click(leave);
    assert_eq!(f.answer(0), [LobbyAction::Leave]);
    assert!(f.ui.is_visible(countdown));
    let off = LobbySetting::AutoRestart(false);
    assert_eq!(f.click(restart), setting(off));
    assert!(!f.ui.is_visible(countdown));

    let [message, settings, favorite] = f.lobby.banner.buttons();
    assert_eq!(f.click(settings), [LobbyAction::OpenSettings]);
    assert_eq!(f.click(favorite), [LobbyAction::Favorite(true)]);
    assert_eq!(f.click(message), []);
    assert!(f.lobby.has_dialog());
    f.answer(0);
    f.change(|d| d.server.message.clear());
    f.click(message);
    assert!(!f.lobby.has_dialog(), "nothing to read");
    let root = f.lobby.root;
    f.lobby.close(&mut f.ui);
    f.ui.update(0.0);
    assert!(!f.ui.in_update_list(root));
}

#[test]
fn panels_have_the_places_of_the_spec() {
    let f = Fixture::new(data());
    let r = |id| f.ui.rect(id);
    let (_, list, _) = f.lobby.subs.parts();
    let (modes, _) = f.lobby.modes.parts();
    let (chat, _, input) = f.lobby.social.chat();
    let (players, _) = f.lobby.social.players();
    // Three equal columns, the chat wider than the players.
    assert!((r(modes).w - r(list).w).abs() <= 1);
    let ratio = r(chat).w as f32 / r(players).w as f32;
    assert!((ratio - 1.5).abs() < 0.02, "{ratio}");
    assert!(r(input).y >= r(chat).bottom());
    let whole = Rect::new(48, 27, 1824, 1026);
    let [leave, .., start] = f.lobby.bottom.buttons();
    for id in [modes, list, chat, players, input, leave, start] {
        assert_eq!(whole.intersect(r(id)), r(id));
    }
}

/// `net-voice.md` §7.2: the loudspeaker shows while somebody is heard, and falls silent slowly.
#[test]
fn the_loudspeaker_shows_who_speaks() {
    let mut f = Fixture::new(data());
    let speaks = |f: &Fixture, id| f.lobby.social.speaks(&f.ui, id);
    assert!(!speaks(&f, 1) && !speaks(&f, 3), "nobody has said anything");
    let voice = |client, amplitude, speaks| LobbyVoice {
        client,
        amplitude,
        speaks,
    };
    f.lobby.voices(&mut f.ui, 0.016, &[voice(3, 0.5, true)]);
    assert!(speaks(&f, 3) && !speaks(&f, 1));
    f.lobby.voices(&mut f.ui, 0.4, &[voice(3, 0.0, false)]);
    assert!(speaks(&f, 3), "0.1 is left");
    f.lobby.voices(&mut f.ui, 0.2, &[]);
    assert!(!speaks(&f, 3));
    // Somebody too quiet to be measured is still shown.
    f.lobby.voices(&mut f.ui, 0.016, &[voice(1, 0.0, true)]);
    assert!(speaks(&f, 1));
    // New data about them does not hide it, being muted does.
    f.change(|d| d.clients[0].ping = Some(20));
    assert!(speaks(&f, 1));
    f.change(|d| d.clients[0].muted = Muted::Globally);
    assert!(!speaks(&f, 1));
    f.lobby.voices(&mut f.ui, 0.016, &[voice(1, 1.0, true)]);
    assert!(!speaks(&f, 1));
}

#[test]
fn a_player_can_be_made_louder() {
    let mut f = Fixture::with(|d| d.clients[2].volume = 1.0);
    let guest = f.player(3);
    f.click(guest);
    let window = f.lobby.dialog.as_ref().expect("window");
    let slider = window.volume_slider().expect("a slider");
    assert!((f.ui.scroll_value(slider) - 0.5).abs() < 1e-3);
    let r = f.ui.rect(slider);
    let handle = f.ui.rect(f.ui.children(slider)[1]);
    f.point([handle.center()[0] as f32, handle.center()[1] as f32]);
    f.press(MouseButton::Left, true);
    let mut out = f.point([r.right() as f32 - 1.0, r.center()[1] as f32]);
    out.extend(f.press(MouseButton::Left, false));
    let loudest = LobbyAction::Volume {
        client: 3,
        volume: 2.0,
    };
    assert_eq!(out.last(), Some(&loudest), "{out:?}");
    assert!(f.lobby.has_dialog());
    // Nobody turns themself up.
    f.answer(4);
    let me = f.player(2);
    f.click(me);
    let window = f.lobby.dialog.as_ref().expect("window");
    assert!(window.volume_slider().is_none());
}

#[test]
fn the_servers_log_has_filters() {
    let mut f = Fixture::with(|d| d.may.server_log = false);
    let (tabs, _) = f.lobby.social.log();
    assert!(!f.ui.in_update_list(tabs[1]));
    let line = |id: u64, kind: usize, text: &str| LogLine {
        id,
        kind,
        text: text.into(),
        ..LogLine::default()
    };
    f.change(|d| {
        d.may.server_log = true;
        d.log = Arc::new(vec![
            line(1, 0, "Ann: Hello"),
            line(2, 6, "Ann has joined"),
            line(3, 7, "Ben uses a command"),
        ]);
    });
    f.run(2);
    assert_eq!(f.click(tabs[1]), []);
    let lines = |f: &Fixture| f.lobby.social.log().1.parts(&f.ui).3;
    assert_eq!(lines(&f), [1, 2, 3]);
    let (turn, ticks, search, _) = f.lobby.social.log().1.parts(&f.ui);
    f.click(turn);
    assert_eq!(lines(&f), [3, 2, 1]);
    f.click(ticks[6]);
    assert_eq!(lines(&f), [3, 1]);
    f.change(|d| Arc::make_mut(&mut d.log).push(line(4, 0, "Ben: hello, too")));
    f.run(2);
    assert_eq!(lines(&f), [4, 3, 1]);
    f.click(search);
    f.type_text("HELLO");
    f.run(2);
    assert_eq!(lines(&f), [4, 1]);
    // Without the right the chat is back.
    f.change(|d| d.may.server_log = false);
    f.run(2);
    let (chat, _, _) = f.lobby.social.chat();
    assert!(f.ui.in_update_list(chat) && !f.ui.in_update_list(tabs[0]));
}

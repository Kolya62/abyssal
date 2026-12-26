// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The multiplayer screens with the install's styles, fonts and texts: no
//! text is cut off, leaves its component or runs into a neighbour
//! (`docs/specs/net-lobby-screen.md`, test plan). Needs `ABYSSAL_GAME_DIR`;
//! `ABYSSAL_SHOTS=<folder>` writes pictures.

/// Draws a list into a picture; the client's tests share it.
#[path = "../../abyssal/src/view/cpu_paint.rs"]
#[allow(dead_code, missing_docs)]
mod cpu_paint;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::campaign::CampaignPresets;
use abyssal_content::characters::appearance::LimbSprite;
use abyssal_content::jobs::{JobPrefabs, JobsFile};
use abyssal_core::collections::HashMap;
use abyssal_font::{StyleFile, collect_fonts};
use abyssal_formats::save::{Backup, SaveRecord};
use abyssal_formats::sub_info::SubInfo;
use abyssal_l10n::fluent::Localizer;
use abyssal_l10n::{TextFile, TextStore};
use abyssal_ui::screens::dlc_page::{Cover, DlcAction, DlcInfo, DlcPage, DlcState};
use abyssal_ui::screens::host_server::PlayStyle;
use abyssal_ui::screens::load_game::PackageInfo;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::net_lobby::*;
use abyssal_ui::screens::new_game::{CrewArt, SubEntry, SubOrigin};
use abyssal_ui::screens::server_list::*;
use abyssal_ui::screens::settings_menu::{SettingsContext, SettingsMenu, Tab};
use abyssal_ui::{
    Anchor, Color, InputEvent, Layout, MouseButton, SpriteDef, StyleRef, StyleRegistry,
    StyleSource, Ui, UiDrawList, UiEvent, UiResources,
};
use abyssal_xml::{Document, Element};

const LANGUAGES: [&str; 3] = ["English", "Russian", "German"];
const SCREENS: [(u32, u32); 2] = [(1920, 1080), (1280, 720)];

fn doc(root: &Path, rel: &str) -> Document {
    Document::parse_bytes(&std::fs::read(root.join(rel)).expect(rel)).expect(rel)
}

struct Texts(TextStore);

/// End of the keys of a sample mission type that has no texts.
const WITHOUT_TEXT: &str = ".GoTo";

impl MenuTexts for Texts {
    fn game(&self, key: &str) -> String {
        match self.0.get(key) {
            Some(text) => text.to_owned(),
            None => panic!("the install has no text {key:?}"),
        }
    }
    fn game_opt(&self, key: &str) -> Option<String> {
        let text = self.0.get(key).map(str::to_owned);
        let named = ["GameMode", "JobDescription", "MissionType."];
        let named = named.iter().any(|n| key.starts_with(n));
        assert!(
            text.is_some() || !named || key.ends_with(WITHOUT_TEXT),
            "the install has no text {key:?}"
        );
        text
    }
    fn own(&self, key: &str, _: &[(&str, &str)]) -> String {
        panic!("the multiplayer screens use the game's texts only: {key}")
    }
}

/// What the screens need of the install.
struct Install {
    root: PathBuf,
    resources: UiResources,
    texts: Vec<TextFile>,
    content: Arc<LobbyContent>,
    subs: Vec<Arc<SubEntry>>,
}

/// The first element named `item` with this identifier.
fn item<'a>(root: &'a Element, id: &str) -> Option<&'a Element> {
    let own = |e: &Element| {
        e.attr("identifier")
            .is_some_and(|i| i.eq_ignore_ascii_case(id))
    };
    if own(root) && root.child("sprite").is_some() {
        return Some(root);
    }
    root.children.iter().find_map(|c| item(c, id))
}

fn numbers(e: &Element, name: &str) -> Vec<i32> {
    let parts = e.attr(name).unwrap_or_default().split(',');
    parts
        .filter_map(|v| v.trim().parse::<f32>().ok())
        .map(|v| v as i32)
        .collect()
}

impl Install {
    fn load() -> Self {
        let root = std::env::var_os("ABYSSAL_GAME_DIR").map(PathBuf::from);
        let root = root.expect("ABYSSAL_GAME_DIR");
        let resolve = |p: &str| -> Option<PathBuf> {
            let path = root.join(p);
            path.exists().then_some(path)
        };
        let styles: Vec<Document> = [
            "Content/UI/style.xml",
            "Content/UI/Server/PlayStyles.xml",
            "Content/UI/Social/Social.xml",
        ]
        .map(|f| doc(&root, f))
        .into();
        let sources: Vec<StyleSource<'_>> = styles
            .iter()
            .map(|d| StyleSource {
                root: &d.root,
                priority: 0,
                resolve: &resolve,
            })
            .collect();
        let fonts: HashMap<_, _> = collect_fonts(&[StyleFile {
            root: &styles[0].root,
            priority: 0,
            resolve: &resolve,
        }]);
        let resources = UiResources {
            styles: Arc::new(StyleRegistry::build(&sources)),
            fonts: Arc::new(fonts),
            install_root: Arc::from(root.as_path()),
            language: "English".into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        };
        let mut texts = Vec::new();
        for language in LANGUAGES {
            let folder = root.join("Content/Texts").join(language);
            let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
                .expect("texts")
                .filter_map(|e| Some(e.ok()?.path()))
                .collect();
            files.sort();
            for file in files {
                let bytes = std::fs::read(file).expect("text file");
                let doc = Document::parse_bytes(&bytes).expect("text file");
                texts.push(TextFile::from_element(&doc.root));
            }
        }
        let content = Arc::new(Self::content(&root));
        let subs = Self::subs(&root);
        Self {
            root,
            resources,
            texts,
            content,
            subs,
        }
    }

    fn content(root: &Path) -> LobbyContent {
        let jobs = doc(root, "Content/Jobs.xml");
        let jobs = JobPrefabs::build(&[JobsFile {
            root: &jobs.root,
            package: 0,
        }]);
        let gear: Vec<Document> = walk(&root.join("Content/Items"))
            .into_iter()
            .filter_map(|p| Document::parse_bytes(&std::fs::read(p).ok()?).ok())
            .collect();
        let icon = |id: &str| -> Option<SpriteDef> {
            let e = gear.iter().find_map(|d| item(&d.root, id))?;
            let s = e.child("inventoryicon").or_else(|| e.child("sprite"))?;
            let source = numbers(s, "sourcerect");
            Some(SpriteDef {
                texture: Some(Arc::from(root.join(s.attr("texture")?))),
                source: source.try_into().ok(),
                size: [1.0, 1.0],
                overrides: Vec::new(),
            })
        };
        let jobs = jobs
            .jobs
            .iter()
            .filter(|j| !j.hidden && j.max_number > 0)
            .map(|j| LobbyJob {
                identifier: j.identifier.clone(),
                color: Color::rgba(j.ui_color[0], j.ui_color[1], j.ui_color[2], j.ui_color[3]),
                variants: j
                    .item_sets
                    .iter()
                    .map(|set| JobVariantView {
                        outfit: set
                            .items
                            .iter()
                            .find(|i| i.outfit)
                            .and_then(|i| icon(&i.identifier)),
                        items: set
                            .items
                            .iter()
                            .filter(|i| i.show_preview)
                            .map(|i| JobItemView {
                                name: i.identifier.clone(),
                                icon: icon(&i.identifier),
                                count: i.amount,
                            })
                            .collect(),
                    })
                    .collect(),
                skills: j
                    .skills
                    .iter()
                    .map(|s| (s.identifier.clone(), s.level.map(|v| v as i32)))
                    .collect(),
            })
            .collect();
        let human = doc(root, "Content/Characters/Human/Human.xml");
        let head = LimbSprite {
            texture: "Content/Characters/Human/Human_[GENDER]_heads.png".into(),
            source: [0.0, 0.0, 128.0, 128.0],
            origin: [0.5, 0.5],
            size: [1.0, 1.0],
            depth: 0.05,
            color: [255; 4],
            dead_color: [255; 4],
            dead_color_time: 0.0,
            ignore_tint: false,
        };
        let resolve = |raw: &str| {
            let raw = raw.replace("[GENDER]", "male").to_owned();
            let path = root.join(raw.to_ascii_lowercase().replace("content/", "Content/"));
            let folder = path.parent()?.to_path_buf();
            let name = path.file_name()?.to_string_lossy().to_lowercase();
            // Letter case ignored, folder by folder.
            let mut at = root.to_path_buf();
            for part in folder.strip_prefix(root).ok()?.components() {
                let part = part.as_os_str().to_string_lossy().to_lowercase();
                at = find(&at, &part)?;
            }
            find(&at, &name)
        };
        let mask = "Content/Characters/Human/Human_[GENDER]_heads_mask.png";
        LobbyContent {
            jobs,
            art: CrewArt::new(&human.root, Some(&head), Some(mask), &resolve).map(Arc::new),
            inventory_atlas: Some(Arc::from(root.join("Content/UI/InventoryUIAtlas.png"))),
            difficulties: ["Easy", "Medium", "Hard", "Hellish"]
                .map(str::to_owned)
                .into(),
            biomes: vec![Choice {
                identifier: "coldcaverns".into(),
                name: "Cold Caverns".into(),
            }],
            perks: Vec::new(),
            presets: {
                let file = doc(root, "Data/campaignsettings.xml");
                Arc::new(CampaignPresets::parse(&file.root))
            },
            item_sets: Vec::new(),
            packages: vec![PackageInfo {
                name: "Vanilla".into(),
                alt_names: Vec::new(),
                synced: true,
                fresh: false,
            }],
            utc_offset: 0,
        }
    }

    fn subs(root: &Path) -> Vec<Arc<SubEntry>> {
        let pictures = std::env::temp_dir().join("abyssal-net-screens");
        std::fs::create_dir_all(&pictures).expect("temp folder");
        let mut files = Vec::new();
        for e in std::fs::read_dir(root.join("Content/Submarines")).expect("submarines") {
            files.extend(e.ok().map(|e| e.path()));
        }
        files.retain(|p| p.extension().is_some_and(|x| x == "sub"));
        files.sort();
        files
            .iter()
            .filter_map(|p| SubInfo::read(p))
            .map(|info| {
                let preview = info.preview_png.as_ref().map(|png| {
                    let path = pictures.join(format!("{}.png", info.name));
                    std::fs::write(&path, png).expect("preview");
                    path
                });
                Arc::new(SubEntry {
                    info,
                    origin: SubOrigin::Vanilla,
                    vanilla: true,
                    downloaded: false,
                    preview,
                })
            })
            .collect()
    }

    fn ui(&self, language: &str, screen: (u32, u32)) -> (Ui, Texts) {
        let mut resources = self.resources.clone();
        resources.language = language.to_owned();
        let store = TextStore::build(self.texts.iter(), language);
        (Ui::new(resources, screen).expect("ui"), Texts(store))
    }
}

fn find(folder: &Path, lower: &str) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().to_lowercase() == lower)
        })
}

fn walk(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else if p.extension().is_some_and(|x| x == "xml") {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// A lobby with long names and big numbers.
fn lobby(i: &Install) -> LobbyData {
    let sub = |e: &Arc<SubEntry>, k: usize| LobbySub {
        key: SubKey {
            name: e.info.name.clone(),
            hash: format!("{k:032x}"),
        },
        class: e.info.class.key(),
        tier: e.info.tier,
        price: e.info.price,
        shuttle: e.info.shuttle,
        campaign_compatible: e.info.campaign_compatible(),
        local: Some(Arc::clone(e)),
        ..LobbySub::default()
    };
    let mut subs: Vec<LobbySub> = i.subs.iter().enumerate().map(|(k, e)| sub(e, k)).collect();
    subs.push(LobbySub {
        key: SubKey {
            name: "The Unsinkable Molly Brown of the Deep II".into(),
            hash: "00".into(),
        },
        class: "Transport".into(),
        tier: 3,
        price: 1_234_567,
        campaign_compatible: true,
        status: SubStatus::Missing,
        missing_packages: vec!["A rather long name of a content package".into()],
        accent: Some(Color::rgba(147, 112, 219, 255)),
        ..LobbySub::default()
    });
    let selected = subs.iter().position(|s| s.key.name == "Humpback");
    let shuttle = subs.iter().position(|s| s.shuttle);
    let types = [
        "Salvage",
        "Monster",
        "Cargo",
        "Beacon",
        "Nest",
        "Mineral",
        "Combat",
        "AbandonedOutpost",
        "Escort",
        "Pirate",
        "GoTo",
        "ScanAlienRuins",
        "EliminateTargets",
    ];
    let client = |id: u8, name: &str, job: &str| LobbyClient {
        id,
        name: name.into(),
        job: (!job.is_empty()).then(|| job.to_owned()),
        ping: Some(u32::from(id) * 37),
        karma: Some(50.0),
        can_be_kicked: id != 1,
        volume: 1.35,
        owner: id == 1,
        ..LobbyClient::default()
    };
    let say = |id: u64, sender: &str, text: &str, color: [u8; 3]| LobbyChatLine {
        id,
        time: "12:34".into(),
        prefix: ChatPrefix::None,
        sender: sender.into(),
        text: text.into(),
        color: Color::rgba(color[0], color[1], color[2], 255),
        sound: None,
    };
    LobbyData {
        server: ServerView {
            name: "Ünterseeboot Крабовая Банка — friendly crew wanted, EU".into(),
            message: "Welcome aboard!\nBe nice to the clown. ".repeat(40),
            public: true,
            tags: ServerTags {
                karma: true,
                traitors: true,
                voip: false,
                friendly_fire: true,
                modded: true,
            },
            ..ServerView::default()
        },
        modes: ["sandbox", "mission", "pvp", "multiplayercampaign"]
            .map(LobbyMode::new)
            .into(),
        selected_mode: 1,
        subs,
        selected_sub: selected,
        selected_shuttle: shuttle,
        starting_money: 8000,
        mission_types: types
            .iter()
            .enumerate()
            .map(|(k, id)| LobbyMissionType {
                identifier: (*id).into(),
                coop: *id != "Combat",
                pvp: *id == "Combat",
                accent: None,
                selected: k < 3,
            })
            .collect(),
        settings: LobbySettings {
            level_seed: "xK3bQ9zT".into(),
            difficulty: 55.0,
            bot_count: 4,
            traitor_probability: 0.35,
            traitor_danger: 2,
            restart_countdown: 95.0,
            auto_restart: true,
            ..LobbySettings::default()
        },
        clients: vec![
            client(1, "Captain Longbeard the Unforgiving", "captain"),
            LobbyClient {
                me: true,
                ready: true,
                ..client(2, "Nikita", "mechanic")
            },
            LobbyClient {
                muted: Muted::Locally,
                ready: true,
                downloading: true,
                ..client(3, "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW", "securityofficer")
            },
            client(4, "Маша", ""),
        ],
        chat: vec![
            say(1, "", "Server started.", [157, 225, 160]),
            say(2, "Nikita", "hello everybody", [190, 198, 205]),
            say(
                3,
                "Captain Longbeard the Unforgiving",
                "Get into the submarine, all of you, we leave in five minutes!",
                [190, 198, 205],
            ),
            say(
                4,
                "Маша",
                "Ist der Sicherheitsbeauftragte schon an Bord?",
                [136, 177, 255],
            ),
        ],
        me: MyCharacter {
            name: "Nikita".into(),
            jobs: vec![
                JobChoice {
                    identifier: "securityofficer".into(),
                    variant: 1,
                },
                JobChoice {
                    identifier: "medicaldoctor".into(),
                    variant: 0,
                },
            ],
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
        owner: true,
        microphone: Microphone::Enabled,
        ..LobbyData::default()
    }
}

/// A place on the text shown last (on top) with these words: near its left
/// end, where a tick box's label reacts too.
fn place(ui: &Ui, words: &str) -> [f32; 2] {
    let found = ui.text_places().into_iter().rev().find(|t| t.0 == words);
    let (_, r) = found.unwrap_or_else(|| panic!("{words:?} is not shown"));
    [(r.x + r.w.min(30) / 2) as f32, r.center()[1] as f32]
}

/// A screen under test.
struct Shown {
    ui: Ui,
    texts: Texts,
    lobby: LobbyScreen,
}

impl Shown {
    fn new(i: &Install, language: &str, screen: (u32, u32), data: &LobbyData) -> Self {
        let (mut ui, texts) = i.ui(language, screen);
        let mut data = data.clone();
        data.background = Some(Arc::from(i.root.join("Content/UI/UI_MainMenu.png")));
        let lobby = LobbyScreen::build(&mut ui, &texts, Arc::clone(&i.content), &data);
        let mut it = Self { ui, texts, lobby };
        it.frames(3);
        it
    }

    fn frames(&mut self, n: usize) -> Vec<LobbyAction> {
        let mut out = Vec::new();
        for _ in 0..n {
            let events: Vec<UiEvent> = self.ui.update(0.016);
            out.extend(self.lobby.update(&mut self.ui, &events, 0.016, &self.texts));
        }
        out
    }

    fn click(&mut self, at: [f32; 2], button: MouseButton) -> Vec<LobbyAction> {
        self.ui.input(&InputEvent::PointerMoved(at));
        let mut out = self.frames(1);
        for pressed in [true, false] {
            self.ui.input(&InputEvent::Button { button, pressed });
            out.extend(self.frames(1));
        }
        out.extend(self.frames(2));
        out
    }

    fn place_of(&self, words: &str) -> [f32; 2] {
        place(&self.ui, words)
    }

    /// Clicks the middle of the shown text `key`.
    fn click_text(&mut self, key: &str) -> Vec<LobbyAction> {
        let at = self.place_of(&self.texts.game(key));
        self.click(at, MouseButton::Left)
    }

    /// Moves the mouse onto these words.
    fn point(&mut self, words: &str) {
        let at = self.place_of(words);
        self.ui.input(&InputEvent::PointerMoved(at));
    }

    fn picture(&mut self, painter: &mut Option<cpu_paint::Painter>, name: &str) {
        let Some(p) = painter else { return };
        let mut list = UiDrawList::new(self.ui.screen());
        let lobby = &self.lobby;
        self.ui.draw_with(&mut list, &mut |ui, id, list| {
            lobby.draw_custom(ui, id, list);
        });
        p.save(&list, name);
    }

    fn check(&mut self, what: &str, out: &mut Vec<String>) {
        for p in self.lobby.layout_problems(&self.ui) {
            out.push(format!("{what}: {p}"));
        }
    }
}

/// Saves of a server with long names.
fn saves() -> Vec<SaveRecord> {
    let save = |name: &str, submarine: &str, respawn: &str| SaveRecord {
        path: format!("/srv/{name}.save").into(),
        name: name.into(),
        time: Some(1_766_300_000),
        submarine: submarine.into(),
        packages: vec!["Vanilla".into()],
        accent: None,
        compatible: true,
        multiplayer: true,
        respawn_mode: respawn.into(),
        map_seed: String::new(),
        location: String::new(),
        name_format: -1,
        location_type: String::new(),
        next_level: String::new(),
    };
    let mut other = save(
        "Der lange Weg zum Auge Europas 12",
        "Humpback",
        "Permadeath",
    );
    other
        .packages
        .push("A rather long name of a package".into());
    vec![
        save("Save", "The Unsinkable Molly Brown", "MidRound"),
        other,
    ]
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn setting_up_a_campaign_fits_in_every_language() {
    let install = Install::load();
    let mut painter = cpu_paint::Painter::from_env();
    let mut data = lobby(&install);
    data.selected_mode = 3;
    data.may_set_up = true;
    data.saves = Some(Arc::new(saves()));
    let backup = |index, hours: i64| Backup {
        path: PathBuf::new(),
        index,
        time: 1_766_300_000 - hours * 3600,
        location: "LocationName.none.1".into(),
        name_format: 0,
        location_type: "Outpost".into(),
        next_level: "LocationConnection".into(),
    };
    let mut problems = Vec::new();
    for language in LANGUAGES {
        for screen in SCREENS {
            let mut look = |s: &mut Shown, what: &str| {
                let name = format!("campaign-{what}-{language}-{}", screen.0);
                s.check(&name, &mut problems);
                s.picture(&mut painter, &name);
            };
            let mut s = Shown::new(&install, language, screen, &data);
            s.click_text("LoadCampaign");
            look(&mut s, "saves");
            // The first in the list; its name is clipped where it is too long.
            let at = s.place_of("Save");
            s.click(at, MouseButton::Left);
            look(&mut s, "chosen");
            let backups = [backup(2, 1), backup(1, 30), backup(0, 1000)];
            s.lobby
                .show_backups(&mut s.ui, &s.texts, "/srv/Save.save", &backups);
            s.frames(2);
            look(&mut s, "backups");
            let mut permadeath = data.clone();
            permadeath.settings.respawn_mode = RespawnMode::Permadeath;
            let mut s = Shown::new(&install, language, screen, &permadeath);
            s.click_text("LoadCampaign");
            let at = s.place_of("Save");
            s.click(at, MouseButton::Left);
            s.click_text("LoadButton");
            look(&mut s, "respawn");
            s.click_text("RespawnModeMismatch.LoadAnyway");
            look(&mut s, "waiting");
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The disembark perks of the install, named in one language.
fn perks(root: &Path, texts: &Texts) -> Vec<LobbyPerk> {
    let file = doc(root, "Content/disembarkperks.xml");
    let source = abyssal_content::prefab_files::PrefabSource {
        root: &file.root,
        priority: 0,
    };
    let perks = abyssal_content::perks::Perks::build(&[source]);
    assert!(perks.errors.is_empty(), "{:?}", perks.errors);
    assert_eq!(perks.all.len(), 27);
    let mut all = perks.all;
    all.sort_by_key(|p| (p.category.clone(), p.sort_key, p.cost));
    { all.iter() }
        .map(|p| LobbyPerk {
            identifier: p.identifier.clone(),
            number: p.numeric_id,
            name: texts.game(&format!("disembarkperk.{}", p.identifier)),
            description: texts.game(&format!("disembarkperkdescription.{}", p.identifier)),
            category: p.category.clone(),
            category_name: texts.game(&format!("perkcategory.{}", p.category)),
            cost: p.cost,
            prerequisite: p.prerequisite.clone(),
            exclusive: p.exclusive.clone(),
            needs_submarine: true,
        })
        .collect()
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn disembark_perks_fit_in_every_language() {
    let mut install = Install::load();
    let mut painter = cpu_paint::Painter::from_env();
    let mut data = lobby(&install);
    data.selected_mode = 2;
    data.perks.allowance = 4;
    data.perks.may_choose = true;
    let mut problems = Vec::new();
    for language in LANGUAGES {
        let texts = install.ui(language, SCREENS[0]).1;
        let mut content = (*install.content).clone();
        content.perks = perks(&install.root, &texts);
        // Dear and cheap ones, the first of every category among them.
        data.perks.chosen[0] = content.perks.iter().step_by(3).map(|p| p.number).collect();
        install.content = Arc::new(content);
        for screen in SCREENS {
            for (what, team, useless) in [
                ("chosen", Team::Team1, false),
                ("no-team", Team::None, false),
                ("useless", Team::Team1, true),
            ] {
                data.me.team = team;
                data.perks.useless = useless;
                let mut s = Shown::new(&install, language, screen, &data);
                s.click_text("disembarkpointsettings");
                let name = format!("perks-{what}-{language}-{}", screen.0);
                s.check(&name, &mut problems);
                s.picture(&mut painter, &name);
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The lobby's data in every shape that changes the layout.
fn shapes(i: &Install) -> Vec<(&'static str, LobbyData)> {
    let usual = lobby(i);
    let mut voting = usual.clone();
    voting.settings.vote_subs = true;
    voting.settings.vote_modes = true;
    voting.modes[1].votes = 12;
    voting.subs[1].votes = 10;
    voting.subs[3].votes = 1;
    voting.may = LobbyPermissions::default();
    voting.owner = false;
    let mut pvp = usual.clone();
    pvp.selected_mode = 2;
    pvp.settings.pvp_players_choose = true;
    pvp.settings.pvp_balance_threshold = 1;
    pvp.me.team = Team::Team1;
    pvp.clients[0].team = Team::Team1;
    pvp.clients[1].team = Team::Team1;
    pvp.clients[2].team = Team::Team2;
    pvp.team_sizes = [2, 1];
    pvp.selected_enemy_sub = Some(4);
    pvp.outposts = vec![Choice {
        identifier: "a".into(),
        name: "The very long name of an outpost station".into(),
    }];
    let mut campaign = usual.clone();
    campaign.selected_mode = 3;
    campaign.settings.respawn_mode = RespawnMode::Permadeath;
    campaign.selected_sub = Some(campaign.subs.len() - 1);
    let mut setup = campaign.clone();
    setup.may_set_up = true;
    setup.saves = Some(Arc::new(saves()));
    let mut going_on = setup.clone();
    going_on.campaign_running = true;
    let mut running = usual.clone();
    running.round_running = true;
    running.me.changes_pending = true;
    running.transfer = Some(FileTransfer {
        title: "The Unsinkable Molly Brown of the Deep II.sub".into(),
        progress_text: "1.23 / 23.45 MB".into(),
        progress: 0.4,
    });
    let mut spectator = usual.clone();
    spectator.me.spectate = true;
    vec![
        ("usual", usual),
        ("voting", voting),
        ("pvp", pvp),
        ("campaign", campaign),
        ("setup", setup),
        ("going-on", going_on),
        ("running", running),
        ("spectator", spectator),
    ]
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_lobby_fits_in_every_language() {
    let install = Install::load();
    let mut painter = cpu_paint::Painter::from_env();
    let mut problems = Vec::new();
    for language in LANGUAGES {
        for screen in SCREENS {
            for (shape, data) in shapes(&install) {
                let name = format!("lobby-{shape}-{language}-{}", screen.0);
                let mut s = Shown::new(&install, language, screen, &data);
                s.check(&name, &mut problems);
                s.picture(&mut painter, &name);
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn both_screens_fit_other_screen_shapes() {
    let install = Install::load();
    let mut painter = cpu_paint::Painter::from_env();
    let mut problems = Vec::new();
    for screen in [(2560, 1080), (1024, 768), (2560, 1440)] {
        let name = format!("shape-{}", screen.0 * 10000 + screen.1);
        let mut s = Shown::new(&install, "Russian", screen, &lobby(&install));
        s.click_text("clicktoselectjob");
        s.check(&name, &mut problems);
        s.picture(&mut painter, &name);
        let mut s = Listed::new(&install, "Russian", screen, &servers());
        s.click("14/16");
        for p in s.ui.text_problems() {
            problems.push(format!("servers-{name}: {p}"));
        }
        paint(&mut s.ui, &mut painter, &format!("servers-{name}"));
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn what_opens_over_the_lobby_fits_in_every_language() {
    let install = Install::load();
    let mut painter = cpu_paint::Painter::from_env();
    let data = lobby(&install);
    let mut problems = Vec::new();
    for language in LANGUAGES {
        for screen in SCREENS {
            let mut look = |s: &mut Shown, what: &str| {
                let name = format!("over-{what}-{language}-{}", screen.0);
                s.check(&name, &mut problems);
                s.picture(&mut painter, &name);
            };
            let mut s = Shown::new(&install, language, screen, &data);
            s.click_text("clicktoselectjob");
            look(&mut s, "jobs");
            // The mouse on a number: the items of that set.
            s.point("2");
            s.frames(2);
            look(&mut s, "items");
            let mut s = Shown::new(&install, language, screen, &data);
            s.click_text("CharacterAppearance");
            look(&mut s, "appearance");
            for (key, what) in [
                ("workshopitemdescription", "message"),
                ("disconnect", "leave"),
                ("StartGameButton", "starting"),
                ("random", "biomes"),
            ] {
                let mut s = Shown::new(&install, language, screen, &data);
                s.click_text(key);
                look(&mut s, what);
            }
            // Two speak, one of them loudly; the muted one is not heard.
            let mut s = Shown::new(&install, language, screen, &data);
            let voice = |client, amplitude| LobbyVoice {
                client,
                amplitude,
                speaks: true,
            };
            let voices = [voice(1, 0.0), voice(3, 1.0), voice(4, 0.9)];
            s.lobby.voices(&mut s.ui, 0.0, &voices);
            s.frames(1);
            look(&mut s, "voices");
            let mut s = Shown::new(&install, language, screen, &data);
            let at = s.place_of("Маша");
            s.click(at, MouseButton::Right);
            look(&mut s, "menu");
            // Away from the menu closes it.
            s.ui.input(&InputEvent::PointerMoved([5.0, 5.0]));
            s.frames(2);
            s.click(at, MouseButton::Left);
            look(&mut s, "player");
            s.click_text("Ban");
            s.click_text("BanPermanent");
            look(&mut s, "ban");
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

fn servers() -> ServerListData {
    let at = |host: &str, port: u16| ServerAddress {
        host: host.into(),
        port,
    };
    let full = ServerEntry {
        message: "Friendly crew, voice chat welcome. No clowns before noon. ".repeat(12),
        version: [1, 15, 41, 0],
        players: 14,
        has_password: true,
        game_started: true,
        play_style: PlayStyle::SomethingDifferent,
        tags: ServerTags {
            karma: true,
            modded: true,
            ..ServerTags::default()
        },
        game_mode: "multiplayercampaign".into(),
        language: "Deutsch".into(),
        submarine: "The Unsinkable Molly Brown of the Deep II".into(),
        sub_selection: SelectionMode::Vote,
        packages: vec![
            ServerPackage {
                name: "Vanilla".into(),
                installed: true,
            },
            ServerPackage {
                name: "A rather long name of a content package from the Workshop".into(),
                installed: false,
            },
        ],
        ping: Some(143),
        answered: true,
        favorite: true,
        ..ServerEntry::new(
            at("203.0.113.7", 27015),
            "Ünterseeboot Крабовая Банка — friendly crew wanted, EU 24/7",
        )
    };
    let old = ServerEntry {
        version: [1, 14, 0, 0],
        ping: Some(20),
        answered: true,
        recent: true,
        ..ServerEntry::new(at("198.51.100.4", 27020), "Old version")
    };
    let silent = ServerEntry {
        favorite: true,
        recent: true,
        ..ServerEntry::new(at("play.example.org", 27015), "Server")
    };
    ServerListData {
        player_name: "Nikita".into(),
        version: [1, 15, 41, 0],
        servers: vec![full, old, silent],
        filters: ServerFilters {
            same_version: false,
            ..ServerFilters::default()
        },
        ..ServerListData::default()
    }
}

/// Why there are no servers of Steam's list.
const NOTICES: [&str; 4] = [
    "steam-off-by-setting",
    "steam-off-no-library",
    "steam-off-failed",
    "steam-off-logged-off",
];

/// The game's texts and Abyssal's own.
struct WithOwn(Texts, Localizer);

impl MenuTexts for WithOwn {
    fn game(&self, key: &str) -> String {
        self.0.0.get(key).unwrap_or(key).to_owned()
    }
    fn game_opt(&self, key: &str) -> Option<String> {
        self.0.0.get(key).map(str::to_owned)
    }
    fn own(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.1.tr_args(key, args)
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_steam_switch_fits_in_every_language() {
    let install = Install::load();
    let mut painter = cpu_paint::Painter::from_env();
    let mut problems = Vec::new();
    for language in LANGUAGES {
        for (screen, size) in [((1920, 1080), [1152, 864]), ((1280, 720), [768, 576])] {
            let (mut ui, texts) = install.ui(language, screen);
            let texts = WithOwn(texts, Localizer::new(Some(language)));
            let root = ui.canvas();
            // As large as the frame in the main menu.
            let layout = Layout::abs(size[0], size[1]).anchor(Anchor::Center);
            let frame = ui.frame(Some(root), layout, StyleRef::None);
            let _menu = SettingsMenu::build(
                &mut ui,
                frame,
                &texts,
                &abyssal_config::Settings::default(),
                SettingsContext::default(),
                true,
                Tab::Gameplay,
            );
            for _ in 0..3 {
                ui.update(0.016);
            }
            let name = format!("settings-steam-{language}-{}", screen.0);
            for p in ui.text_problems() {
                problems.push(format!("{name}: {p}"));
            }
            // The rows are there and within the frame.
            for key in ["settings-use-steam", "settings-achievements"] {
                let words = texts.own(key, &[]);
                let at = place(&ui, &words);
                let r = ui.rect(frame);
                let inside = (r.x..r.right()).contains(&(at[0] as i32))
                    && (r.y..r.bottom()).contains(&(at[1] as i32));
                assert!(inside, "{name}: {at:?} is outside {r:?}");
            }
            paint(&mut ui, &mut painter, &name);
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The expansions (`docs/specs/settings-menu.md` §10): what each state shows, and that it fits.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_expansions_fit_and_can_be_switched() {
    let install = Install::load();
    let mut painter = cpu_paint::Painter::from_env();
    let root = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").expect("the game"));
    let cover = root.join("Data/DLCCoverArt/3714450.png");
    let cover: Option<Cover> = Some((Arc::from(cover), [374, 448]));
    let mut problems = Vec::new();
    for language in LANGUAGES {
        for screen in SCREENS {
            let states = [
                ("on", Some(DlcState::Here(4)), true),
                ("off", Some(DlcState::Here(4)), false),
                ("not-owned", Some(DlcState::NotOwned(Some(4))), false),
                ("not-owned-on", Some(DlcState::NotOwned(Some(4))), true),
                ("missing", Some(DlcState::Missing), false),
                ("none", None, false),
            ];
            for (what, state, on) in states {
                let (mut ui, texts) = install.ui(language, screen);
                let texts = WithOwn(texts, Localizer::new(Some(language)));
                let root = ui.canvas();
                let size = if screen.0 > 1500 {
                    [1150, 860]
                } else {
                    [860, 620]
                };
                let layout = Layout::abs(size[0], size[1]).anchor(Anchor::Center);
                let frame = ui.frame(Some(root), layout, StyleRef::None);
                let menu = SettingsMenu::build(
                    &mut ui,
                    frame,
                    &texts,
                    &abyssal_config::Settings::default(),
                    SettingsContext::default(),
                    true,
                    Tab::Dlc,
                );
                let dlc = state.map(|state| DlcInfo {
                    app: 3_714_450,
                    name: "Home & Harbor".to_owned(),
                    description: texts.game("dlcdescription.homeandharbor"),
                    covers: [cover.clone(), cover.clone()],
                    state,
                });
                let page = menu.page(Tab::Dlc).expect("the tab");
                let list = Vec::from_iter(dlc);
                let mut tab =
                    DlcPage::build(&mut ui, page, &texts, list.clone(), &|p| on && p == 4);
                assert!(tab.shows(&list, &|_| on));
                let mut look = |ui: &mut Ui, side: &str| {
                    let name = format!("dlc-{what}{side}-{language}-{}", screen.0);
                    for p in ui.text_problems() {
                        problems.push(format!("{name}: {p}"));
                    }
                    paint(ui, &mut painter, &name);
                };
                for _ in 0..3 {
                    ui.update(0.016);
                }
                look(&mut ui, "");
                let (Some(cover), Some(button)) = (
                    tab.covers().first().copied(),
                    tab.buttons().first().copied(),
                ) else {
                    assert_eq!(what, "none");
                    continue;
                };
                assert_eq!(tab.is_bright(0), what == "on");
                // Within the page, one under the other.
                let [all, top, low] = [page, cover, button].map(|n| ui.rect(n));
                assert!(
                    top.y >= all.y && low.bottom() <= all.bottom(),
                    "{what}: {top:?} {low:?}"
                );
                assert!(
                    low.y >= top.bottom() - 1 && low.h > 10,
                    "{what}: {top:?} {low:?}"
                );

                let point = |r: abyssal_ui::Rect| [r.center()[0] as f32, r.center()[1] as f32];
                ui.input(&InputEvent::PointerMoved(point(low)));
                let mut wants = Vec::new();
                for pressed in [None, Some(true), Some(false), None] {
                    if let Some(pressed) = pressed {
                        let button = MouseButton::Left;
                        ui.input(&InputEvent::Button { button, pressed });
                    }
                    let events = ui.update(0.016);
                    wants.extend(tab.update(&mut ui, &events, 0.016));
                }
                let wanted = match what {
                    "on" | "not-owned-on" => vec![DlcAction::Switch(4, false)],
                    "off" => vec![DlcAction::Switch(4, true)],
                    "missing" => vec![DlcAction::Install(3_714_450)],
                    // Nobody gets what they do not have.
                    _ => Vec::new(),
                };
                assert_eq!(wants, wanted, "{what}");

                // Under the mouse the cover turns and tells what it is.
                ui.input(&InputEvent::PointerMoved(point(top)));
                for _ in 0..30 {
                    let events = ui.update(0.016);
                    tab.update(&mut ui, &events, 0.016);
                }
                look(&mut ui, "-back");
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The server list or a joining box under test.
struct Listed {
    ui: Ui,
    texts: Texts,
    list: ServerListScreen,
}

impl Listed {
    fn new(i: &Install, language: &str, screen: (u32, u32), data: &ServerListData) -> Self {
        let (mut ui, texts) = i.ui(language, screen);
        let list = ServerListScreen::build(&mut ui, &texts, data);
        let mut it = Self { ui, texts, list };
        it.frames(3);
        it
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let events = self.ui.update(0.016);
            self.list.update(&mut self.ui, &events, 0.016, &self.texts);
        }
    }

    fn click(&mut self, words: &str) {
        let at = place(&self.ui, words);
        self.ui.input(&InputEvent::PointerMoved(at));
        self.frames(1);
        for pressed in [true, false] {
            self.ui.input(&InputEvent::Button {
                button: MouseButton::Left,
                pressed,
            });
            self.frames(1);
        }
        self.frames(3);
    }
}

fn paint(ui: &mut Ui, painter: &mut Option<cpu_paint::Painter>, name: &str) {
    let Some(p) = painter else { return };
    let mut list = UiDrawList::new(ui.screen());
    ui.draw(&mut list);
    p.save(&list, name);
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_server_list_fits_in_every_language() {
    let install = Install::load();
    let mut painter = cpu_paint::Painter::from_env();
    let data = servers();
    let mut problems = Vec::new();
    for language in LANGUAGES {
        for screen in SCREENS {
            let mut look = |ui: &mut Ui, what: &str| {
                let name = format!("servers-{what}-{language}-{}", screen.0);
                for p in ui.text_problems() {
                    problems.push(format!("{name}: {p}"));
                }
                paint(ui, &mut painter, &name);
            };
            let mut s = Listed::new(&install, language, screen, &data);
            look(&mut s.ui, "list");
            s.click("14/16");
            look(&mut s.ui, "info");
            let direct = s.texts.game("serverlistdirectjoin");
            s.click(&direct);
            look(&mut s.ui, "direct");
            s.ui.input(&InputEvent::Text("10.0.0.7:99999".into()));
            s.frames(1);
            let join = s.texts.game("ServerListJoin");
            s.click(&join);
            look(&mut s.ui, "bad-address");
            let mut s = Listed::new(&install, language, screen, &ServerListData::default());
            look(&mut s.ui, "empty");
            // Abyssal's own words below the list, in the languages it has.
            let own = Localizer::new(Some(language));
            for key in NOTICES {
                let noted = ServerListData {
                    notice: own.tr_args(key, &[]),
                    ..data.clone()
                };
                let mut s = Listed::new(&install, language, screen, &noted);
                look(&mut s.ui, key);
                s.click("14/16");
                look(&mut s.ui, &format!("{key}-info"));
            }
            for what in ["connecting", "password", "lost"] {
                let (mut ui, texts) = install.ui(language, screen);
                let t = &texts;
                let long = "Ünterseeboot Крабовая Банка — friendly crew wanted, EU 24/7";
                let mut b = match what {
                    "connecting" => JoinBox::connecting(&mut ui, t, long),
                    "password" => JoinBox::password(&mut ui, t, 2),
                    _ => JoinBox::lost(&mut ui, t, true, &t.game("ServerOffline")),
                };
                for _ in 0..3 {
                    let events = ui.update(0.4);
                    assert_eq!(b.update(&mut ui, &events, 0.4, t), None);
                }
                look(&mut ui, what);
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

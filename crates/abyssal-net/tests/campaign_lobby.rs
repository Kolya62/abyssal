// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A campaign between a server and its clients while everybody is in the lobby: setting it up,
//! the save on its way, changes, backups, leaving (`docs/specs/net-campaign.md` §2, §3, §11, §13).
//! Without the game: a small hand-written map and an in-memory network.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_l10n::TextStore;
use abyssal_net::bridge::campaign::request_of;
use abyssal_net::campaign::Place;
use abyssal_net::campaign::setup::{
    BackupList, CampaignRules, CampaignSetup, NewCampaign, NewCampaignNames, SaveList,
};
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{
    ClientCampaign, ClientSession, MyChoices, ServerCommand, SessionEvent,
};
use abyssal_net::round_messages::RoundSource;
use abyssal_net::server_campaign::prepare::rules_of;
use abyssal_net::server_campaign::saves::SaveShelf;
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::{HostEvent, ServerSession};
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_world::campaign::reputation;
use abyssal_world::campaign::transition::select_location;
use abyssal_world::round::{RoundContent, RoundTexts};
use abyssal_world::session::GameSession;
use abyssal_world::store::{CrateLine, Tab};

/// The small map of `abyssal-world`'s own tests.
#[path = "."]
mod small {
    pub use abyssal_world::map::{content, names};
    #[allow(dead_code)]
    #[path = "../../abyssal-world/src/map/fixtures.rs"]
    pub mod fixtures;
}

const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0" price="3000">
  <Hull ID="1" rect="-1000,200,2000,400"/>
</Submarine>"#;
/// The number of the campaign's mode.
const CAMPAIGN: u16 = 3;

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn content() -> Arc<RoundContent> {
    Arc::new(RoundContent {
        game_version: abyssal_core::TARGET_GAME_VERSION,
        prefabs: Arc::default(),
        characters: Arc::default(),
        crew: Arc::default(),
        outposts: Arc::default(),
        map: Arc::new(small::fixtures::content()),
        item_sets: Arc::default(),
        presets: Arc::default(),
        texts: Arc::new(RoundTexts {
            english: TextStore::default(),
            current: TextStore::default(),
        }),
        content_packages: vec!["Vanilla".to_owned()],
        level_objects: None,
        events: None,
    })
}

/// A folder of a test's own, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(tag: &str) -> Self {
        let name = format!("abyssal-campaign-lobby-{tag}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Multiplayer")).expect("a folder");
        let sub = abyssal_formats::save::write::gzip(SUB.as_bytes());
        std::fs::write(dir.join("Room.sub"), sub).expect("writes");
        Self(dir)
    }

    fn saves(&self) -> PathBuf {
        self.0.join("Multiplayer")
    }

    fn subs(&self) -> SubList {
        SubList::read(&[self.0.join("Room.sub")])
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A client and what its owner has seen.
struct Player {
    session: ClientSession<LoopbackEndpoint>,
    saves: Vec<SaveList>,
    backups: Vec<BackupList>,
    /// How many saves have come.
    received: usize,
    said: Vec<String>,
}

impl Player {
    fn campaign(&self) -> &ClientCampaign {
        self.session.campaign().expect("a campaign")
    }

    fn game(&self) -> &GameSession {
        self.campaign().session().expect("the save has come")
    }
}

struct Table {
    net: Loopback,
    content: Arc<RoundContent>,
    folder: Folder,
    server: ServerSession<LoopbackEndpoint>,
    players: Vec<Player>,
    /// How many rounds the server wanted to begin.
    rounds: usize,
    now: f64,
}

impl Table {
    fn new(tag: &str) -> Self {
        Self::with(tag, ServerSettings::default())
    }

    fn with(tag: &str, settings: ServerSettings) -> Self {
        let net = Loopback::new();
        let folder = Folder::new(tag);
        let content = content();
        let config = ServerConfig {
            owner_key: Some(7),
            ..ServerConfig::default()
        };
        let packages = vec!["Vanilla".to_owned()];
        let mut server = ServerSession::new(
            net.endpoint(addr(27015)),
            config,
            settings,
            folder.subs(),
            packages,
            0,
        );
        let shelf = SaveShelf {
            folder: Some(folder.saves()),
            read_only: Vec::new(),
        };
        server.offer_campaigns(Arc::clone(&content), shelf);
        Self {
            net,
            content,
            folder,
            server,
            players: Vec::new(),
            rounds: 0,
            now: 1.0,
        }
    }

    /// Somebody joins; the first may be the owner.
    fn join(&mut self, name: &str, owner: bool) -> usize {
        let port = 40000 + u16::try_from(self.players.len()).expect("few");
        let config = ClientConfig {
            name: name.to_owned(),
            owner_key: owner.then_some(7),
            ..ClientConfig::default()
        };
        let me = MyChoices {
            name: name.to_owned(),
            ..MyChoices::default()
        };
        let endpoint = self.net.endpoint(addr(port));
        let mut session = ClientSession::new(endpoint, addr(27015), config, me, self.folder.subs());
        session.start();
        self.players.push(Player {
            session,
            saves: Vec::new(),
            backups: Vec::new(),
            received: 0,
            said: Vec::new(),
        });
        self.run(3.0);
        self.players.len() - 1
    }

    /// Lets time pass; does what the owners of the sessions do.
    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.now += 0.02;
            self.server.update(None, self.now);
            while let Some(event) = self.server.poll_event() {
                match event {
                    HostEvent::PrepareCampaign(campaign) => {
                        self.server.campaign_ready(campaign.run());
                    }
                    // There is nothing a round could be built from.
                    HostEvent::BuildRound(start) => {
                        self.rounds += 1;
                        assert!(matches!(start.source, RoundSource::Campaign(_)));
                        self.server.round_failed("no rounds here");
                    }
                    _ => {}
                }
            }
            for player in &mut self.players {
                player.session.update(None, self.now);
                while let Some(event) = player.session.poll_event() {
                    match event {
                        SessionEvent::SavesOffered(saves) => player.saves.push(saves),
                        SessionEvent::Backups(backups) => player.backups.push(backups),
                        SessionEvent::Chat(message) => player.said.push(message.text),
                        SessionEvent::CampaignSave(bytes) => {
                            player.received += 1;
                            let read = GameSession::from_server(&bytes, &self.content, 1);
                            let read = read.map_err(|e| e.to_string());
                            let content = Arc::clone(&self.content);
                            player.session.campaign_loaded(read, content);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn new_campaign(&self) -> CampaignSetup {
        let subs = self.folder.subs();
        let sub = &subs.subs[0];
        let settings = abyssal_config::CampaignSettings::default();
        CampaignSetup::New(Box::new(NewCampaign {
            names: NewCampaignNames {
                save: "Trip".to_owned(),
                seed: "seed1".to_owned(),
                submarine: sub.info.name.clone(),
                hash: sub.hash.clone(),
            },
            rules: CampaignRules {
                radiation: false,
                ..rules_of(&settings)
            },
        }))
    }

    /// The owner begins a campaign.
    fn begin(&mut self) {
        let setup = self.new_campaign();
        self.players[0].session.begin_campaign(&setup);
        self.run(3.0);
    }

    fn game(&mut self) -> &mut GameSession {
        let campaign = self.server.campaign_mut().expect("a campaign");
        campaign.session_mut().expect("no round runs")
    }

    /// What the server does after a round.
    fn save(&mut self) {
        let content = Arc::clone(&self.content);
        let game = self.game();
        let bytes = game.pack(&content, 5000).expect("packs");
        game.write_packed(&bytes).expect("writes");
        let campaign = self.server.campaign_mut().expect("a campaign");
        campaign.saved(bytes.into());
    }

    fn mode(&self) -> &str {
        self.server.settings().text(Setting::GameModeIdentifier)
    }
}

#[test]
fn a_campaign_begins_and_everybody_gets_its_save() {
    let mut t = Table::new("begin");
    let ann = t.join("Ann", true);
    let bo = t.join("Bo", false);
    t.players[ann]
        .session
        .command(&ServerCommand::SelectMode(CAMPAIGN));
    t.run(1.0);
    assert_eq!(t.players[ann].saves, [SaveList(Vec::new())]);
    assert!(t.players[bo].saves.is_empty(), "somebody else is in charge");

    t.begin();
    assert_eq!(t.mode(), "multiplayercampaign");
    assert!(t.folder.saves().join("Trip.save").exists());
    assert!(t.folder.saves().join("Trip_CharacterData.xml").exists());
    assert_eq!(t.rounds, 1, "its first round begins by itself");
    let locations = t.game().map.locations.len();
    for k in [ann, bo] {
        let p = &t.players[k];
        assert_eq!(p.received, 1, "the save comes once");
        assert!(p.campaign().is_current() && p.campaign().first_round());
        assert_eq!(p.campaign().number(), 1);
        assert_eq!(p.game().map.locations.len(), locations);
        assert_eq!(p.game().map.seed, "seed1");
        assert_eq!(p.game().archive.session.submarine, "Room");
    }

    // Who comes later gets it too.
    let cy = t.join("Cy", false);
    assert!(t.players[cy].campaign().is_current());
    assert_eq!(t.players[cy].game().map.locations.len(), locations);
}

#[test]
fn changes_reach_the_clients_and_survive_the_next_save() {
    let mut t = Table::new("changes");
    t.join("Ann", true);
    t.join("Bo", false);
    t.begin();
    let content = Arc::clone(&t.content);
    let faction = &content.map.factions[0];

    let game = t.game();
    let here = game.map.current_location.expect("a place");
    let road = game.map.locations[here].connections[0];
    let there = game.map.connections[road].other(here);
    select_location(&mut game.map, there);
    let lines = vec![CrateLine {
        item: "tank".to_owned(),
        quantity: 3,
    }];
    let crates = vec![("merchant".to_owned(), lines)];
    game.trade.set_crates(Tab::Buy, crates);
    let campaign = game.campaign_mut().expect("a campaign");
    campaign.purchased_hull_repairs = true;
    reputation::set(campaign, faction, 12.0);
    t.run(1.0);
    let check = |t: &Table| {
        for p in &t.players {
            let game = p.game();
            assert_eq!(game.map.selected_location, Some(there));
            assert_eq!(game.map.selected_connection, Some(road));
            assert_eq!(game.trade.crate_quantity("merchant", Tab::Buy, "tank"), 3);
            let campaign = game.campaign().expect("a campaign");
            assert!(campaign.purchased_hull_repairs);
            assert_eq!(reputation::value(campaign, faction), 12.0);
        }
    };
    check(&t);
    assert!(t.players.iter().all(|p| p.received == 1));

    // The crates are not in the save, and yet nobody loses them by loading it.
    t.save();
    t.run(3.0);
    check(&t);
    assert!(
        t.players
            .iter()
            .all(|p| p.received == 2 && p.campaign().is_current())
    );

    // Back to nothing.
    let game = t.game();
    abyssal_world::campaign::transition::clear_selection(&mut game.map);
    game.trade.set_crates(Tab::Buy, Vec::new());
    t.run(1.0);
    for p in &t.players {
        assert_eq!(p.game().map.selected_location, None);
        assert_eq!(p.game().trade.crates(Tab::Buy).count(), 0);
    }
}

#[test]
fn a_saved_campaign_and_its_backup_can_be_chosen() {
    let mut t = Table::new("saved");
    let ann = t.join("Ann", true);
    t.begin();
    let campaign = t.game().campaign_mut().expect("a campaign");
    let money = campaign.wallet.balance;
    campaign.wallet.set_balance(77);
    t.save();
    t.run(3.0);
    let save = t.folder.saves().join("Trip.save");
    let bytes = |p: &Path| std::fs::read(p).expect("reads");
    let on_disk = bytes(&save);

    // Leaving it.
    let quit = ServerCommand::EndRound {
        save: false,
        quit_campaign: true,
    };
    t.players[ann].session.command(&quit);
    t.run(1.0);
    assert_eq!(t.mode(), "sandbox");
    assert!(t.server.campaign().is_none() && t.players[ann].session.campaign().is_none());

    let choose = ServerCommand::SelectMode(CAMPAIGN);
    t.players[ann].session.command(&choose);
    t.run(1.0);
    let offered = t.players[ann].saves.last().expect("a list").0.clone();
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].submarine, "Room");
    let path = offered[0].path.clone();
    t.players[ann].session.request_backups(&path);
    t.run(1.0);
    let backups = &t.players[ann].backups.last().expect("an answer").backups;
    assert_eq!(backups.len(), 1);
    let index = backups[0].index;

    // Who comes when the mode is chosen already is asked too, if it is theirs to decide.
    let bo = t.join("Bo", false);
    assert!(t.players[bo].saves.is_empty());

    let mut load = |backup| {
        let path = path.clone();
        let setup = CampaignSetup::Load { path, backup };
        t.players[ann].session.begin_campaign(&setup);
        t.run(3.0);
        let p = &t.players[ann];
        assert!(p.campaign().is_current());
        let bank = p.game().campaign().expect("a campaign").wallet.balance;
        (bank, p.campaign().number())
    };
    assert_eq!(load(None), (77, 2));
    // Another one takes the place of the first at once.
    assert_eq!(load(Some(index)), (money, 3));
    assert_eq!(bytes(&save), on_disk, "loading writes nothing");
    let campaign = t.server.campaign().expect("a campaign");
    assert_eq!(campaign.save_path(), save);

    // Back to the last save, which is the backup until somebody saves again.
    let again = ServerCommand::StartRound {
        continue_campaign: true,
    };
    t.players[ann].session.command(&again);
    t.run(3.0);
    assert_eq!(t.players[ann].campaign().number(), 4);
}

#[test]
fn nobody_begins_what_they_may_not() {
    let mut t = Table::new("refused");
    let ann = t.join("Ann", true);
    let bo = t.join("Bo", false);
    let setup = t.new_campaign();
    t.players[bo].session.begin_campaign(&setup);
    t.run(1.0);
    assert!(t.server.campaign().is_none());

    // A submarine the server does not have.
    let CampaignSetup::New(mut new) = setup else {
        unreachable!("a new campaign");
    };
    new.names.submarine = "Other".to_owned();
    let setup = CampaignSetup::New(new);
    t.players[ann].session.begin_campaign(&setup);
    t.run(1.0);
    assert!(t.server.campaign().is_none());
    let answer = t.players[ann].said.iter();
    let answer = answer.filter(|s| s.starts_with("CampaignStartFailedSubNotFound"));
    assert_eq!(answer.count(), 1);

    // A file that is no save of the server's.
    let outside = t.folder.0.join("Room.sub");
    for path in [
        outside.to_string_lossy().into_owned(),
        "../x.save".to_owned(),
    ] {
        t.players[ann].session.request_backups(&path);
        let setup = CampaignSetup::Load { path, backup: None };
        t.players[ann].session.begin_campaign(&setup);
    }
    t.run(1.0);
    assert!(t.server.campaign().is_none() && t.players[ann].backups.is_empty());
    assert_eq!(t.mode(), "sandbox");
}

/// The settings of a server that was closed with the campaign chosen.
fn campaign_chosen() -> ServerSettings {
    let mut settings = ServerSettings::default();
    let mode = Value::Text("multiplayercampaign".to_owned());
    settings.set(Setting::GameModeIdentifier, mode);
    settings
}

#[test]
fn the_owner_is_asked_when_the_mode_is_chosen_already() {
    let mut t = Table::with("chosen", campaign_chosen());
    let ann = t.join("Ann", true);
    let bo = t.join("Bo", false);
    assert_eq!(t.players[ann].saves.len(), 1);
    assert!(t.players[bo].saves.is_empty());
    // Once more on request.
    let choose = ServerCommand::SelectMode(CAMPAIGN);
    t.players[ann].session.command(&choose);
    t.run(1.0);
    assert_eq!(t.players[ann].saves.len(), 2);
}

#[test]
fn without_anybody_in_charge_everybody_is() {
    let mut t = Table::with("free", campaign_chosen());
    t.join("Ann", false);
    t.join("Bo", false);
    for p in &t.players {
        assert_eq!(p.saves.len(), 1, "once, not with every update");
    }
    let setup = t.new_campaign();
    t.players[1].session.begin_campaign(&setup);
    t.run(3.0);
    assert!(t.players.iter().all(|p| p.campaign().is_current()));
}

#[test]
fn only_who_may_chooses_the_way() {
    let mut t = Table::new("way");
    let ann = t.join("Ann", true);
    let bo = t.join("Bo", false);
    t.begin();
    let map = &t.game().map;
    let here = map.current_location.expect("a place");
    let road = map.locations[here].connections[0];
    let there = map.connections[road].other(here);
    let content = Arc::clone(&t.content);
    for (k, expected) in [(bo, None), (ann, Some(there))] {
        let mut request = request_of(t.players[k].game(), &content, &[]);
        request.selected = Place(u16::try_from(there).ok());
        let wish = ServerCommand::Campaign(Box::new(request));
        t.players[k].session.command(&wish);
        t.run(1.0);
        assert_eq!(t.game().map.selected_location, expected);
        for p in &t.players {
            assert_eq!(p.game().map.selected_location, expected);
        }
    }
    // A place that does not exist changes nothing, and nowhere means anywhere.
    for (selected, expected) in [(Some(9999), Some(there)), (None, Some(there))] {
        let mut request = request_of(t.players[ann].game(), &content, &[]);
        request.selected = Place(selected);
        let wish = ServerCommand::Campaign(Box::new(request));
        t.players[ann].session.command(&wish);
        t.run(1.0);
        let now = t.game().map.selected_location;
        assert!(now == expected || selected.is_none() && now.is_some());
    }
}

#[test]
fn a_campaign_without_a_running_round_is_not_asked_for_again() {
    // The mode alone is no campaign: ready players do not make the server complain all the time.
    let mut settings = campaign_chosen();
    settings.set(Setting::StartWhenClientsReady, Value::Bool(true));
    let mut t = Table::with("ready", settings);
    let ann = t.join("Ann", true);
    let ready = abyssal_net::vote::ClientVote::StartRound(true);
    t.players[ann].session.vote(&ready);
    t.run(2.0);
    assert_eq!(t.rounds, 0);
    assert!(t.players[ann].said.iter().all(|s| !s.contains("Error")));
}

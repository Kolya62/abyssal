// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A server plays with a mod one of its clients does not have: the client gets it, enables what the
//! server has enabled, and plays the same round. Needs the game install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-mods.md`.

#![allow(clippy::print_stderr)] // The numbers of the measurement.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_content::{ContentPackage, EnabledSet, Md5Hash, PackageOrigin};
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{ClientSession, MyChoices, Phase, ServerCommand, SessionEvent};
use abyssal_net::mods::compare::{Comparison, Remark};
use abyssal_net::mods::fetch::Fetch;
use abyssal_net::mods::shelf::Shelf;
use abyssal_net::mods::{Offer, describe, offered};
use abyssal_net::round_build::{build_client_round, build_server_round};
use abyssal_net::round_messages::{JobPreference, NetCharacterInfo, StartGame};
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::{HostEvent, ServerSession};
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_platform::GameInstall;
use abyssal_sim::Simulation;
use abyssal_world::round::{MultiplayerRound, RoundContent, round_content_of};

const TICK: f64 = 1.0 / 60.0;
const OWNER_KEY: i32 = 4711;
const LAMP: &str = "abyssaltestlamp";

/// An item that lies in every engineering cabinet, and a kind of level that is nearly always chosen.
const FILES: [(&str, &str); 5] = [
    (
        "filelist.xml",
        r#"<contentpackage name="Round test" modversion="1.2.3" gameversion="1.15.40.0">
  <Item file="%ModDir%/Items/lamp.xml"/>
  <LevelGenerationParameters file="%ModDir%/levels.xml"/>
  <Text file="%ModDir%/words.xml"/>
  <Other file="%ModDir%/Lua/init.lua"/>
</contentpackage>"#,
    ),
    (
        "Items/lamp.xml",
        r#"<Items>
  <Item name="Test lamp" identifier="abyssaltestlamp" category="Equipment" tags="smallitem">
    <Sprite texture="%ModDir%/Items/noise.png" sourcerect="0,0,32,32" depth="0.6"/>
    <Body width="20" height="20" density="15"/>
    <Holdable slots="Any,RightHand,LeftHand"/>
    <PreferredContainer primary="engcab" amount="2" spawnprobability="1"/>
  </Item>
</Items>"#,
    ),
    (
        "levels.xml",
        r#"<LevelGenerationParameters>
  <abyssaltest identifier="abyssaltest" type="LocationConnection" biomes="any" commonness="1000000"
    minwidth="90000" maxwidth="90000" height="60000" mintunnelradius="6500"/>
</LevelGenerationParameters>"#,
    ),
    (
        "words.xml",
        r#"<infotexts language="English" nowhitespace="false" translatedname="English">
  <entityname.abyssaltestlamp>Test lamp</entityname.abyssaltestlamp>
</infotexts>"#,
    ),
    ("Lua/init.lua", "error('nobody may run this')"),
];

fn write_mod(folder: &Path) {
    for (name, text) in FILES {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("writes");
    }
    // Something the packer cannot make small.
    let mut state = 7u32;
    let noise: Vec<u8> = (0..400_000)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        })
        .collect();
    std::fs::write(folder.join("Items/noise.png"), noise).expect("writes");
}

/// One machine: its packages and what it has built of them.
struct Machine {
    packages: Vec<ContentPackage>,
    enabled: EnabledSet,
    hashes: Vec<(usize, Md5Hash)>,
    content: Arc<RoundContent>,
}

impl Machine {
    fn new(install: &GameInstall, packages: Vec<ContentPackage>, enabled: EnabledSet) -> Self {
        let order: Vec<usize> = enabled.in_priority_order().collect();
        let list: Vec<ContentPackage> = order.iter().map(|&i| packages[i].clone()).collect();
        let since = Instant::now();
        let (content, hashes) = round_content_of(install, &packages, &list).expect("content");
        eprintln!(
            "the content of {} packages: {:?}",
            list.len(),
            since.elapsed()
        );
        Self {
            packages,
            enabled,
            hashes: order.into_iter().zip(hashes).collect(),
            content: Arc::new(content),
        }
    }

    /// The enabled packages with their hashes.
    fn hashed(&self) -> Vec<(&ContentPackage, Md5Hash)> {
        let hashes = self.hashes.iter();
        hashes.map(|(i, h)| (&self.packages[*i], *h)).collect()
    }
}

struct Guest {
    session: ClientSession<LoopbackEndpoint>,
    round: Option<MultiplayerRound>,
    start: Option<StartGame>,
}

struct Table {
    server: ServerSession<LoopbackEndpoint>,
    machine: Machine,
    subs: SubList,
    round: Option<MultiplayerRound>,
    log: Vec<String>,
    guests: Vec<Guest>,
    net: Loopback,
    now: f64,
}

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

impl Table {
    fn join(&mut self, name: &str, owner: bool) {
        let port = 40_000 + u16::try_from(self.guests.len()).expect("few");
        let mut session = ClientSession::new(
            self.net.endpoint(addr(port)),
            addr(27015),
            ClientConfig {
                name: name.to_owned(),
                owner_key: owner.then_some(OWNER_KEY),
                ..ClientConfig::default()
            },
            MyChoices {
                name: name.to_owned(),
                character: NetCharacterInfo {
                    head_tags: vec!["head1".to_owned(), "male".to_owned()],
                    jobs: vec![JobPreference {
                        job: "captain".to_owned(),
                        variant: 0,
                    }],
                    ..NetCharacterInfo::default()
                },
                ..MyChoices::default()
            },
            self.subs.clone(),
        );
        session.compare_mods();
        session.start();
        self.guests.push(Guest {
            session,
            round: None,
            start: None,
        });
    }

    /// One tick of everybody; `contents` are the guests'. Returns the news of files.
    fn step(&mut self, contents: &[&Arc<RoundContent>]) -> Vec<abyssal_net::files::FileNews> {
        self.now += TICK;
        let now = self.now;
        if let Some(built) = &mut self.round {
            self.server.before_tick(&mut built.round.sim, now);
            built.round.sim.tick();
            self.server.after_tick(&mut built.round, TICK as f32);
        }
        let round = self.round.as_mut().map(|r| &mut r.round);
        self.server.update(round, now);
        while let Some(event) = self.server.poll_event() {
            match event {
                HostEvent::BuildRound(start) => {
                    let (mut built, round, checks) = build_server_round(
                        &self.machine.content,
                        &self.subs,
                        &start,
                        1,
                        self.server.respawn_rules(),
                        self.server.settings().event_times(),
                        7,
                    )
                    .expect("the server's round");
                    self.server
                        .round_built(round, &mut built.round, &checks, now);
                    self.round = Some(built);
                }
                HostEvent::Log(line) => self.log.push(line),
                _ => {}
            }
        }
        let mut files = Vec::new();
        for (guest, content) in self.guests.iter_mut().zip(contents) {
            if *guest.session.phase() == Phase::Round
                && let Some(built) = &mut guest.round
            {
                if let Some(running) = guest.session.round_mut() {
                    running.before_tick(&mut built.round.sim, now);
                }
                built.round.sim.tick();
            }
            let sim = guest.round.as_mut().map(|r| &mut r.round.sim);
            guest.session.update(sim, now);
            while let Some(event) = guest.session.poll_event() {
                match event {
                    SessionEvent::BuildRound(start) => {
                        let subs = guest.session.subs();
                        let (built, running, checks) =
                            build_client_round(content, subs, &start, 99, None)
                                .expect("the client's round");
                        guest.start = Some(*start);
                        guest.round = Some(built);
                        guest.session.round_built(running, checks);
                    }
                    SessionEvent::File(news) => files.push(news),
                    SessionEvent::RoundFailed(why) => panic!("the round failed: {why}"),
                    SessionEvent::Disconnected(d) => panic!("disconnected: {d:?}"),
                    _ => {}
                }
            }
        }
        files
    }
}

/// Every item with its prefab's name.
fn items(sim: &Simulation, content: &RoundContent) -> Vec<(u16, String)> {
    let mut list: Vec<(u16, String)> = sim
        .net_items()
        .map(|i| {
            let prefab = &content.prefabs.items[i.prefab];
            (i.id.0, prefab.identifier.to_lowercase())
        })
        .collect();
    list.sort_unstable();
    list
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_client_without_the_mod_gets_it_and_plays() {
    let folder = std::env::temp_dir().join(format!("abyssal-mod-round-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    write_mod(&folder.join("mod"));
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let shipped: Vec<ContentPackage> = abyssal_content::discover(&install, None, &[])
        .packages
        .into_iter()
        .filter(|p| matches!(p.origin, PackageOrigin::Vanilla | PackageOrigin::Dlc))
        .collect();
    let core = shipped.iter().position(|p| p.is_core).expect("Vanilla");
    let others = |n: usize| (0..n).filter(|i| *i != core).collect::<Vec<_>>();
    let set = |regular| EnabledSet {
        core,
        regular,
        language: None,
        auto_order: false,
        notes: Vec::new(),
    };
    let mut with_mod = shipped.clone();
    with_mod.push(
        ContentPackage::read(&folder.join("mod/filelist.xml"), PackageOrigin::Local)
            .expect("the mod"),
    );
    let host = Machine::new(&install, with_mod, set(others(shipped.len() + 1)));
    let ben = Machine::new(&install, shipped.clone(), set(others(shipped.len())));

    let files: Vec<PathBuf> = ["Dugong", "Hemulen"]
        .iter()
        .map(|n| install.root.join(format!("Content/Submarines/{n}.sub")))
        .collect();
    let subs = SubList::read(&files);
    let mut settings = ServerSettings::default();
    settings.set(Setting::SelectedSubmarine, Value::Text("Dugong".to_owned()));
    settings.set(Setting::UseRespawnShuttle, Value::Bool(false));
    let net = Loopback::new();
    let mut server = ServerSession::new(
        net.endpoint(addr(27015)),
        ServerConfig {
            owner_key: Some(OWNER_KEY),
            content_packages: describe(&host.hashed()),
            ..ServerConfig::default()
        },
        settings,
        subs.clone(),
        host.packages.iter().map(|p| p.name.clone()).collect(),
        host.content.characters.species.len(),
    );
    let offer = Offer::new(offered(&host.hashed()), &folder.join("server"));
    let packed = offer.folder.clone();
    assert_eq!(offer.mods.len(), 1, "neither the game nor its DLC");
    server.offer_mods(offer);
    let mut t = Table {
        server,
        machine: host,
        subs: subs.clone(),
        round: None,
        log: Vec::new(),
        guests: Vec::new(),
        net,
        now: 1.0,
    };
    let host_content = Arc::clone(&t.machine.content);

    // Ann has the server's packages, which a glance at the known hashes shows; Ben has not.
    t.join("Ann", true);
    t.join("Ben", false);
    let both = [&host_content, &ben.content];
    for _ in 0..300 {
        t.step(&both);
    }
    assert!(t.guests.iter().all(|g| g.session.waits_for_mods()));
    let told = t.guests[1].session.server_packages().to_vec();
    let quick = Comparison::known(&told, t.machine.packages.clone(), &t.machine.hashes);
    let same = quick.enabled(&t.machine.enabled).expect("she has all");
    assert!(!quick.changes(&t.machine.enabled, &same));
    t.guests[0].session.mods_settled(subs.clone());

    // The round begins without waiting for him, and he takes no notice.
    t.guests[0].session.command(&ServerCommand::StartRound {
        continue_campaign: false,
    });
    while t.guests[0].session.round().and_then(|r| r.own()).is_none() {
        t.step(&both);
        assert!(t.now < 120.0, "Ann does not get into the round");
    }
    assert_eq!(*t.guests[1].session.phase(), Phase::Lobby);
    assert!(t.guests[1].session.lobby().round_running);
    assert!(t.guests[1].session.missing_subs().is_empty());

    // What he lacks, and getting it.
    let shelf = Shelf::new(folder.join("downloads"));
    let own = ben.packages.clone();
    let mut comparison = Comparison::new(&told, own, &ben.hashes, &shelf, &install.root);
    let missing = comparison.missing();
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].package.name, "Round test");
    assert_eq!(missing[0].remark, Remark::NotOnWorkshop);
    assert!(comparison.can_download() && comparison.enabled(&ben.enabled).is_none());
    assert!(t.guests[1].session.server_sends_mods());
    let mut fetch = Fetch::new(&comparison, shelf.clone(), install.root.clone());
    let from = t.now;
    loop {
        // Packing and unpacking take real time.
        std::thread::sleep(Duration::from_millis(1));
        for news in t.step(&both) {
            fetch.take(news, t.now);
        }
        let session = &mut t.guests[1].session;
        if let Some(done) = fetch.update(session, &mut comparison, t.now) {
            done.expect("the mod");
            break;
        }
        assert!(t.now < from + 600.0, "the mod does not come");
    }
    eprintln!("the mod took {:.1} s of the session's time", t.now - from);
    assert_eq!(fetch.code, ["Round test"], "there is a script in it");
    let enabled = comparison.enabled(&ben.enabled).expect("all there");
    assert!(comparison.changes(&ben.enabled, &enabled));
    let got = &comparison.packages[*enabled.regular.last().expect("the mod")];
    assert_eq!(got.origin, PackageOrigin::Downloaded);
    assert_eq!(got.dir.parent(), Some(folder.join("downloads").as_path()));
    let script = std::fs::metadata(got.dir.join("Lua/init.lua")).expect("a file");
    assert_eq!(script.len(), 0, "the script is not there");
    // The next time he need not ask.
    let again = Comparison::new(&told, shipped, &ben.hashes, &shelf, &install.root);
    assert!(again.missing().is_empty());

    // With the server's packages he joins the round and has the same in it.
    let new = Machine::new(&install, comparison.packages.clone(), enabled);
    assert_eq!(
        describe(&new.hashed()),
        told,
        "he plays with exactly the server's packages in their order"
    );
    t.guests[1].session.mods_settled(subs);
    let both = [&host_content, &new.content];
    t.guests[1].session.join_round();
    let from = t.now;
    while !{ t.guests[1].session.round() }.is_some_and(|r| r.synced()) {
        t.step(&both);
        assert!(t.now < from + 60.0, "Ben does not get into the round");
    }
    for _ in 0..180 {
        t.step(&both);
    }
    let there = items(&t.round.as_ref().expect("a round").round.sim, &host_content);
    let lamps = there.iter().filter(|i| i.1 == LAMP).count();
    eprintln!("{} items, {lamps} of them lamps", there.len());
    assert!(lamps >= 2, "the mod's item is in the submarine");
    for (guest, content) in t.guests.iter().zip(both) {
        let here = items(&guest.round.as_ref().expect("a round").round.sim, content);
        assert_eq!(here, there);
        let stats = guest.session.round().expect("a round").stats().clone();
        assert_eq!((stats.bad_events, stats.homeless), (0, 0));
    }

    // Without the mod it would have been another level: the check values see that.
    let start = t.guests[1].start.clone().expect("the start of the round");
    let checks = |content: &Arc<RoundContent>| {
        let subs = t.guests[1].session.subs();
        build_client_round(content, subs, &start, 5, None)
            .expect("a round")
            .2
    };
    let (with, without) = (checks(&new.content), checks(&ben.content));
    assert_eq!(with, checks(&host_content));
    assert_eq!(with.sub, without.sub);
    assert_ne!(with.level, without.level);

    drop(t);
    assert!(!packed.exists(), "the packed files are gone");
    std::fs::remove_dir_all(&folder).expect("removes");
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The flow's transition table with a synchronous fake builder (every
//! command in every state), the §25 error and panic paths, cancellation on
//! exit, waiting for pending writes and the save order (ADR 0021
//! "Consequences", tests 1–4).

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;

/// What a fake job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plan {
    Ok,
    FailSession,
    FailRound,
    PanicRound,
}

fn plan_of(path: &Path) -> Plan {
    match path.file_stem().and_then(|s| s.to_str()) {
        Some("fail_session") => Plan::FailSession,
        Some("fail_round") => Plan::FailRound,
        Some("panic_round") => Plan::PanicRound,
        _ => Plan::Ok,
    }
}

#[derive(Debug)]
struct FakeRound {
    paths: Option<(PathBuf, PathBuf)>,
}

/// Writes recorded by the fake payloads: (path, on-load).
type Log = Arc<Mutex<Vec<(PathBuf, bool)>>>;

#[derive(Default)]
struct Fake {
    log: Log,
    /// A payload waits until this is false.
    hold_writes: Arc<Mutex<bool>>,
}

struct Recording {
    log: Log,
    hold: Arc<Mutex<bool>>,
}

impl SavePayload for Recording {
    fn write(self: Box<Self>, path: &Path, on_load: bool) -> Result<Option<PathBuf>, String> {
        let started = Instant::now();
        while *self.hold.lock().unwrap() && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.log.lock().unwrap().push((path.to_path_buf(), on_load));
        Ok(None)
    }
}

impl RoundBuilder for Fake {
    type NewCampaign = Plan;
    type Test = Plan;
    type Session = (Plan, PathBuf, PathBuf);
    type Round = FakeRound;
    /// 0 = none; 9 = a transition without a next level.
    type EndKind = u8;
    type Summary = String;

    fn new_campaign(
        &self,
        plan: Plan,
        _seed: u32,
        cx: &JobContext,
    ) -> Result<Self::Session, BuildError> {
        cx.stage(BuildStage::Session)?;
        match plan {
            Plan::FailSession => Err(BuildError::Io("copy failed".into())),
            p => Ok((p, "new.save".into(), "new.save".into())),
        }
    }

    fn load_save(
        &self,
        load: &Path,
        save: &Path,
        _seed: u32,
        _cx: &JobContext,
    ) -> Result<Self::Session, BuildError> {
        match plan_of(load) {
            Plan::FailSession => Err(BuildError::Data("not a save".into())),
            p => Ok((p, load.to_path_buf(), save.to_path_buf())),
        }
    }

    fn start_round(
        &self,
        (plan, load, save): Self::Session,
        cx: &JobContext,
    ) -> Result<FakeRound, BuildError> {
        cx.stage(BuildStage::Submarine)?;
        cx.stage(BuildStage::Crew)?;
        match plan {
            Plan::FailRound => Err(BuildError::Data("no such sub".into())),
            Plan::PanicRound => panic!("boom"),
            _ => Ok(FakeRound {
                paths: Some((load, save)),
            }),
        }
    }

    fn start_test(&self, plan: Plan, cx: &JobContext) -> Result<FakeRound, BuildError> {
        cx.stage(BuildStage::Submarine)?;
        match plan {
            Plan::Ok => Ok(FakeRound { paths: None }),
            Plan::PanicRound => panic!("test boom"),
            _ => Err(BuildError::Data("no sub".into())),
        }
    }

    fn paths(&self, round: &FakeRound) -> Option<(PathBuf, PathBuf)> {
        round.paths.clone()
    }

    fn end_round(
        &self,
        round: &mut FakeRound,
        kind: u8,
        game_over: bool,
    ) -> Option<RoundEndOutcome<String>> {
        if kind == 9 && !game_over {
            return None;
        }
        let save = (!game_over)
            .then(|| self.capture_save(round).ok().flatten())
            .flatten();
        Some(RoundEndOutcome {
            summary: format!("kind {kind} over {game_over}"),
            save,
            next: !game_over,
            ending: kind == ENDING,
            feats: Vec::new(),
        })
    }

    fn take_session(&self, round: &mut FakeRound) -> Option<Self::Session> {
        round
            .paths
            .take()
            .map(|(load, save)| (Plan::Ok, load, save))
    }

    fn capture_save(&self, round: &mut FakeRound) -> Result<Option<SaveRequest>, BuildError> {
        Ok(round.paths.as_ref().map(|(_, save)| SaveRequest {
            path: save.clone(),
            on_load: false,
            payload: Box::new(Recording {
                log: Arc::clone(&self.log),
                hold: Arc::clone(&self.hold_writes),
            }),
        }))
    }
}

fn flow() -> RoundFlow<Fake> {
    let mut f = RoundFlow::new(Arc::new(Fake::default()), JobMode::Inline);
    f.set_seed_source(Box::new(|| 7));
    f
}

/// The commands, built fresh for each try.
fn commands() -> Vec<fn() -> FlowCommand<Fake>> {
    vec![
        || FlowCommand::NewCampaign(Plan::Ok),
        || FlowCommand::LoadSave {
            load: "a.save".into(),
            save: "a.save".into(),
        },
        || FlowCommand::StartTest(Plan::Ok),
        || FlowCommand::RoundShown,
        || FlowCommand::Reload,
        || FlowCommand::SaveAndQuit,
        || FlowCommand::Quit,
    ]
}

/// Drives a fresh flow into a state.
#[derive(Debug, Clone, Copy)]
enum Setup {
    MainMenu,
    LoadingCampaignReady,
    LoadingTestReady,
    RunningCampaign,
    RunningTest,
}

fn reach(s: Setup) -> RoundFlow<Fake> {
    let mut f = flow();
    let load = || FlowCommand::LoadSave {
        load: "a.save".into(),
        save: "a.save".into(),
    };
    match s {
        Setup::MainMenu => {}
        Setup::LoadingCampaignReady => f.command(load()).unwrap(),
        Setup::LoadingTestReady => f.command(FlowCommand::StartTest(Plan::Ok)).unwrap(),
        Setup::RunningCampaign => {
            f.command(load()).unwrap();
            f.command(FlowCommand::RoundShown).unwrap();
        }
        Setup::RunningTest => {
            f.command(FlowCommand::StartTest(Plan::Ok)).unwrap();
            f.command(FlowCommand::RoundShown).unwrap();
        }
    }
    f.take_events();
    f
}

const LOADING_C: FlowState = FlowState::LoadingRound {
    mode: RoundMode::Campaign,
    ready: true,
};
const LOADING_T: FlowState = FlowState::LoadingRound {
    mode: RoundMode::Test,
    ready: true,
};
/// The transition kind that ends the campaign.
const ENDING: u8 = 7;
const RUNNING_C: FlowState = FlowState::Running {
    mode: RoundMode::Campaign,
};
const RUNNING_T: FlowState = FlowState::Running {
    mode: RoundMode::Test,
};

#[test]
fn every_command_in_every_inline_state() {
    use FlowState::MainMenu as M;
    // Rows: state; columns: NewCampaign, LoadSave, StartTest, RoundShown,
    // Reload, SaveAndQuit, Quit. `None` = refused (state unchanged).
    let table: [(Setup, FlowState, [Option<FlowState>; 7]); 5] = [
        (
            Setup::MainMenu,
            M,
            [
                Some(LOADING_C),
                Some(LOADING_C),
                Some(LOADING_T),
                None,
                None,
                None,
                None,
            ],
        ),
        (
            Setup::LoadingCampaignReady,
            LOADING_C,
            [None, None, None, Some(RUNNING_C), None, None, None],
        ),
        (
            Setup::LoadingTestReady,
            LOADING_T,
            [None, None, None, Some(RUNNING_T), None, None, None],
        ),
        (
            Setup::RunningCampaign,
            RUNNING_C,
            [None, None, None, None, Some(LOADING_C), Some(M), Some(M)],
        ),
        (
            Setup::RunningTest,
            RUNNING_T,
            [None, None, None, None, None, None, Some(M)],
        ),
    ];
    for (setup, state, row) in table {
        for (k, make) in commands().into_iter().enumerate() {
            let mut f = reach(setup);
            assert_eq!(f.state(), state, "{setup:?}");
            let cmd = make();
            let name = cmd.name();
            let result = f.command(cmd);
            match row[k] {
                Some(next) => {
                    assert!(result.is_ok(), "{setup:?} {name}: {result:?}");
                    f.poll();
                    assert_eq!(f.state(), next, "{setup:?} {name}");
                }
                None => {
                    let e = result.expect_err(&format!("{setup:?} {name} must be refused"));
                    assert_eq!(e.state, state);
                    assert_eq!(f.state(), state, "{setup:?} {name} changed the state");
                }
            }
        }
    }
}

/// A flow on the build thread whose jobs block in their first stage until
/// `release` is called.
struct Gate {
    open: Arc<Mutex<bool>>,
}

impl Gate {
    fn release(&self) {
        *self.open.lock().unwrap() = true;
    }
}

fn gated_flow() -> (RoundFlow<Fake>, Gate) {
    let open = Arc::new(Mutex::new(false));
    let o = Arc::clone(&open);
    let mut f = RoundFlow::new(Arc::new(Fake::default()), JobMode::Thread);
    f.set_seed_source(Box::new(|| 7));
    f.set_stage_hook(Some(Arc::new(move |_| {
        let started = Instant::now();
        while !*o.lock().unwrap() && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(1));
        }
    })));
    (f, Gate { open })
}

fn wait_for(f: &mut RoundFlow<Fake>, want: FlowState) {
    let started = Instant::now();
    while f.state() != want {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            f.state()
        );
        f.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn every_command_while_a_job_or_a_write_runs() {
    // PreparingSession and LoadingRound (not ready): the job is held.
    for start in [
        FlowCommand::LoadSave {
            load: "a.save".into(),
            save: "a.save".into(),
        },
        FlowCommand::StartTest(Plan::Ok),
    ] {
        let (mut f, gate) = gated_flow();
        let test = matches!(start, FlowCommand::StartTest(_));
        f.command(start).unwrap();
        let state = f.state();
        assert_eq!(
            state,
            if test {
                FlowState::LoadingRound {
                    mode: RoundMode::Test,
                    ready: false,
                }
            } else {
                FlowState::PreparingSession
            }
        );
        assert_eq!(f.menu_input_blocked(), !test);
        for make in commands() {
            let e = f.command(make()).expect_err("refused while building");
            assert_eq!(e.state, state);
        }
        gate.release();
        wait_for(&mut f, if test { LOADING_T } else { LOADING_C });
        f.shutdown();
    }
    // Leaving: the save writer is held.
    let fake = Fake::default();
    *fake.hold_writes.lock().unwrap() = true;
    let hold = Arc::clone(&fake.hold_writes);
    let log = Arc::clone(&fake.log);
    let mut f = RoundFlow::new(Arc::new(fake), JobMode::Thread);
    f.set_seed_source(Box::new(|| 7));
    f.command(FlowCommand::LoadSave {
        load: "a.save".into(),
        save: "b.save".into(),
    })
    .unwrap();
    wait_for(&mut f, LOADING_C);
    f.command(FlowCommand::RoundShown).unwrap();
    f.command(FlowCommand::SaveAndQuit).unwrap();
    assert_eq!(f.state(), FlowState::Leaving);
    assert!(f.snapshot().saving);
    for make in commands() {
        assert!(f.command(make()).is_err());
    }
    f.poll();
    assert_eq!(f.state(), FlowState::Leaving, "waits for the writer");
    *hold.lock().unwrap() = false;
    wait_for(&mut f, FlowState::MainMenu);
    assert_eq!(*log.lock().unwrap(), [(PathBuf::from("b.save"), false)]);
    let events = f.take_events();
    assert!(events.contains(&FlowEvent::Saving(true)));
    assert!(events.contains(&FlowEvent::Saving(false)));
    assert_eq!(events.last(), Some(&FlowEvent::ToMainMenu));
}

#[test]
fn session_errors_stay_in_the_menu_without_a_box() {
    let mut f = flow();
    f.command(FlowCommand::LoadSave {
        load: "fail_session.save".into(),
        save: "fail_session.save".into(),
    })
    .unwrap();
    assert_eq!(f.state(), FlowState::MainMenu);
    let events = f.take_events();
    assert!(!events.iter().any(|e| matches!(e, FlowEvent::ErrorBox(_))));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, FlowEvent::OpenLoadingScreen { .. }))
    );
    f.command(FlowCommand::NewCampaign(Plan::FailSession))
        .unwrap();
    assert_eq!(f.state(), FlowState::MainMenu);
}

#[test]
fn round_errors_and_panics_return_to_the_menu_with_a_box() {
    for (file, needle) in [
        ("fail_round.save", "no such sub"),
        ("panic_round.save", "panicked: boom"),
    ] {
        let mut f = flow();
        f.command(FlowCommand::LoadSave {
            load: file.into(),
            save: file.into(),
        })
        .unwrap();
        assert_eq!(f.state(), FlowState::MainMenu);
        let events = f.take_events();
        assert_eq!(
            events.first(),
            Some(&FlowEvent::OpenLoadingScreen { wait_for_key: true }),
            "the loading screen opened after the session"
        );
        let text = events
            .iter()
            .find_map(|e| match e {
                FlowEvent::ErrorBox(t) => Some(t.clone()),
                _ => None,
            })
            .expect("error box");
        assert!(text.contains(needle), "{text}");
        assert_eq!(events.last(), Some(&FlowEvent::ToMainMenu));
        assert!(f.live().is_none());
    }
    // The test mode reports instead (the process exits).
    for plan in [Plan::FailRound, Plan::PanicRound] {
        let mut f = flow();
        f.command(FlowCommand::StartTest(plan)).unwrap();
        assert_eq!(f.state(), FlowState::MainMenu);
        assert!(
            f.take_events()
                .iter()
                .any(|e| matches!(e, FlowEvent::TestFailed(_)))
        );
    }
}

#[test]
fn a_lent_round_refuses_exits_until_returned() {
    let mut f = reach(Setup::RunningCampaign);
    let round = f.take_round().expect("lent");
    assert!(f.take_round().is_none());
    for cmd in [
        FlowCommand::Quit,
        FlowCommand::Reload,
        FlowCommand::SaveAndQuit,
    ] {
        assert!(f.command(cmd).is_err());
    }
    f.return_round(round);
    f.command(FlowCommand::Quit).unwrap();
    assert_eq!(f.state(), FlowState::MainMenu);
}

#[test]
fn reload_uses_the_load_path_and_save_and_quit_the_save_path() {
    let fake = Arc::new(Fake::default());
    let log = Arc::clone(&fake.log);
    let mut f = RoundFlow::new(Arc::clone(&fake), JobMode::Inline);
    f.command(FlowCommand::LoadSave {
        load: "backup.bk0".into(),
        save: "main.save".into(),
    })
    .unwrap();
    f.command(FlowCommand::RoundShown).unwrap();
    f.command(FlowCommand::Reload).unwrap();
    assert_eq!(
        f.live().and_then(|r| r.paths.clone()),
        Some(("backup.bk0".into(), "main.save".into()))
    );
    f.command(FlowCommand::RoundShown).unwrap();
    f.command(FlowCommand::SaveAndQuit).unwrap();
    assert_eq!(f.state(), FlowState::MainMenu);
    assert_eq!(*log.lock().unwrap(), [(PathBuf::from("main.save"), false)]);
    assert_eq!(f.snapshot().round, 2);
}

#[test]
fn exit_cancels_a_running_job() {
    let mut f = RoundFlow::new(Arc::new(Fake::default()), JobMode::Thread);
    f.set_stage_hook(Some(Arc::new(|_| {
        std::thread::sleep(Duration::from_millis(30))
    })));
    f.command(FlowCommand::NewCampaign(Plan::Ok)).unwrap();
    let started = Instant::now();
    f.shutdown();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "bounded by one stage"
    );
    assert_eq!(f.state(), FlowState::MainMenu);
    assert!(f.live().is_none());
    assert!(!f.building());
}

#[test]
fn exit_waits_for_a_pending_write() {
    let fake = Fake::default();
    *fake.hold_writes.lock().unwrap() = true;
    let hold = Arc::clone(&fake.hold_writes);
    let log = Arc::clone(&fake.log);
    let mut f = RoundFlow::new(Arc::new(fake), JobMode::Thread);
    f.command(FlowCommand::LoadSave {
        load: "a.save".into(),
        save: "a.save".into(),
    })
    .unwrap();
    wait_for(&mut f, LOADING_C);
    f.command(FlowCommand::RoundShown).unwrap();
    f.command(FlowCommand::SaveAndQuit).unwrap();
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        *hold.lock().unwrap() = false;
    });
    f.shutdown();
    releaser.join().unwrap();
    assert_eq!(
        log.lock().unwrap().len(),
        1,
        "the write finished before exit"
    );
}

#[test]
fn stages_are_published_and_cancellation_stops_at_the_next_stage() {
    let cx = JobContext::detached();
    cx.stage(BuildStage::Crew).unwrap();
    assert_eq!(cx.current(), BuildStage::Crew);
    cx.cancel_token().cancel();
    assert_eq!(cx.stage(BuildStage::Supplies), Err(BuildError::Cancelled));
}

#[test]
fn a_transition_saves_shows_the_summary_and_runs_the_next_round() {
    let mut f = reach(Setup::RunningCampaign);
    f.command(FlowCommand::EndRound(2)).unwrap();
    // Inline job: the next round is installed at once.
    assert_eq!(f.state(), FlowState::Summary { ready: true });
    assert_eq!(f.summary().map(String::as_str), Some("kind 2 over false"));
    let events = f.take_events();
    assert!(events.contains(&FlowEvent::ShowSummary));
    assert!(events.contains(&FlowEvent::Saving(true)));
    assert!(events.contains(&FlowEvent::RoundInstalled { round: 2 }));
    // Commands other than RoundShown wait.
    assert!(f.command(FlowCommand::Quit).is_err());
    f.command(FlowCommand::RoundShown).unwrap();
    assert_eq!(f.state(), RUNNING_C);
    f.shutdown();
    let log = f.builder().log.lock().unwrap().clone();
    assert_eq!(log, vec![(PathBuf::from("a.save"), false)]);
}

#[test]
fn a_transition_without_a_next_level_is_refused_and_keeps_the_round() {
    let mut f = reach(Setup::RunningCampaign);
    assert!(f.command(FlowCommand::EndRound(9)).is_err());
    assert_eq!(f.state(), RUNNING_C);
    assert!(f.live().is_some());
    // The test mode has no transitions.
    let mut t = reach(Setup::RunningTest);
    assert!(t.command(FlowCommand::EndRound(2)).is_err());
}

#[test]
fn game_over_offers_quit_and_reload_without_saving() {
    let mut f = reach(Setup::RunningCampaign);
    f.command(FlowCommand::CrewDead).unwrap();
    assert_eq!(f.state(), FlowState::GameOver);
    assert_eq!(f.summary().map(String::as_str), Some("kind 0 over true"));
    assert!(f.command(FlowCommand::RoundShown).is_err());
    f.command(FlowCommand::Reload).unwrap();
    assert_eq!(f.state(), LOADING_C);
    f.shutdown();
    assert!(f.builder().log.lock().unwrap().is_empty(), "nothing saved");

    let mut q = reach(Setup::RunningCampaign);
    q.command(FlowCommand::CrewDead).unwrap();
    q.command(FlowCommand::Quit).unwrap();
    q.poll();
    assert_eq!(q.state(), FlowState::MainMenu);
}

#[test]
fn the_end_of_the_campaign_waits_for_its_credits() {
    let end = || {
        let mut f = reach(Setup::RunningCampaign);
        f.command(FlowCommand::EndRound(ENDING)).unwrap();
        assert_eq!(f.state(), FlowState::CampaignEnd);
        let events = f.take_events();
        assert!(!events.contains(&FlowEvent::ShowSummary));
        assert!(events.contains(&FlowEvent::Saving(true)));
        assert!(f.command(FlowCommand::RoundShown).is_err());
        f
    };
    let mut f = end();
    f.command(FlowCommand::CampaignEndFinished).unwrap();
    assert_eq!(
        f.take_events(),
        [
            FlowEvent::OpenLoadingScreen { wait_for_key: true },
            FlowEvent::RoundInstalled { round: 2 }
        ]
    );
    f.command(FlowCommand::RoundShown).unwrap();
    assert_eq!(f.state(), RUNNING_C);

    let mut quit = end();
    quit.command(FlowCommand::Quit).unwrap();
    quit.poll();
    assert_eq!(quit.state(), FlowState::MainMenu);
    let mut retry = end();
    retry.command(FlowCommand::Reload).unwrap();
    assert_eq!(retry.state(), LOADING_C);
}

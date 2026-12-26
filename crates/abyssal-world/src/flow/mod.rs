// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round flow: the state machine that owns the game session and the
//! live round, takes commands from the client screens, runs the build jobs
//! and the save writer, and reports events and a snapshot back.
//!
//! Rules: `docs/adr/0021-round-flow-state-machine.md` §1–§8 and
//! `docs/specs/round-flow.md` §1–§5, §13.2, §14, §25.
//!
//! The network roles are hooks only (ADR §9): every round here is `Local`.
//!
//! The flow is generic over its [`RoundBuilder`], so its transition table
//! is tested with a synchronous fake builder; the real one is
//! [`crate::round::RoundBuilderImpl`].

pub mod build;
pub mod save_writer;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use build::{BuildError, BuildStage, CancelToken, JobContext, JobMode, StageHook};
pub use save_writer::{SavePayload, SaveRequest, SaveWriter, WriteOutcome};

use abyssal_sim::sim::feats::Feat;
use build::{Job, JobMsg, JobWork};

/// Builds sessions and rounds for the flow. Every method runs on the build
/// thread (or inline) and owns its inputs (ADR 0021 §4 "Inputs and
/// determinism"), except [`RoundBuilder::capture_save`], which runs on the
/// thread that owns the live round.
pub trait RoundBuilder: Send + Sync + 'static {
    /// What the New Game panel hands over (`campaign-setup.md` §7.2).
    type NewCampaign: Send + 'static;
    /// The test mode's setup (ADR 0021 §8).
    type Test: Send + 'static;
    /// A game session (round-flow §1).
    type Session: Send + 'static;
    /// A built round: the session and the staging world.
    type Round: Send + 'static;
    /// The transition kind that ends a round (round-flow §1).
    type EndKind: Send + Copy + std::fmt::Debug + Default + 'static;
    /// The round summary (round-flow §12).
    type Summary: Clone + Send + 'static;

    /// Creates a new campaign session (round-flow §2 steps 1–3);
    /// `unsynced_seed` seeds its client-only stream.
    fn new_campaign(
        &self,
        setup: Self::NewCampaign,
        unsynced_seed: u32,
        cx: &JobContext,
    ) -> Result<Self::Session, BuildError>;
    /// Loads a session from `load`, to be saved to `save` (round-flow §3,
    /// §13.2).
    fn load_save(
        &self,
        load: &Path,
        save: &Path,
        unsynced_seed: u32,
        cx: &JobContext,
    ) -> Result<Self::Session, BuildError>;
    /// Starts the session's round on a staging world (round-flow §4 step 1,
    /// §5), including the on-load save of a new campaign (§5.4 step 3c).
    fn start_round(
        &self,
        session: Self::Session,
        cx: &JobContext,
    ) -> Result<Self::Round, BuildError>;
    /// Starts the test mode's round (`character-info.md` §10).
    fn start_test(&self, setup: Self::Test, cx: &JobContext) -> Result<Self::Round, BuildError>;
    /// The round's save paths (*L*, *P*); `None` without a session (test).
    fn paths(&self, round: &Self::Round) -> Option<(PathBuf, PathBuf)>;
    /// Save and quit (round-flow §14.1 steps 2–5): captures the save from
    /// the live round. `None` when there is nothing to save.
    fn capture_save(&self, round: &mut Self::Round) -> Result<Option<SaveRequest>, BuildError>;
    /// Ends the live round (round-flow §8, §9; §13.1 with `game_over`):
    /// summary, map effects, world steps and the round-end save. `None`
    /// when the transition cannot start (no next level): nothing changed.
    fn end_round(
        &self,
        round: &mut Self::Round,
        kind: Self::EndKind,
        game_over: bool,
    ) -> Option<RoundEndOutcome<Self::Summary>>;
    /// The session of an ended round, for the next round's build (round-flow
    /// §11 step 2).
    fn take_session(&self, round: &mut Self::Round) -> Option<Self::Session>;
}

/// What ending a round produced (for the flow).
#[derive(Debug)]
pub struct RoundEndOutcome<S> {
    /// The round summary.
    pub summary: S,
    /// The round-end save (success only, round-flow §10).
    pub save: Option<SaveRequest>,
    /// The next round can be built.
    pub next: bool,
    /// The campaign ended: the next round waits for the end screen
    /// (round-flow §15).
    pub ending: bool,
    /// What the end has earned the player (`achievements.md` §4).
    pub feats: Vec<Feat>,
}

/// The kind of round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoundMode {
    /// A single-player campaign round.
    Campaign,
    /// The test mode (`play --sub`, later the sub editor's Test).
    Test,
}

/// The flow's state (ADR 0021 §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlowState {
    /// No session, no world.
    MainMenu,
    /// A job creates or loads the session (round-flow §2, §3, §13.2); the
    /// menu stays drawn and ignores input (ADR decision 3).
    PreparingSession,
    /// The job starts the round on a staging world; the loading screen is
    /// up. `ready` = the round is installed and waits for `RoundShown`.
    LoadingRound {
        /// Campaign or test.
        mode: RoundMode,
        /// The round is installed.
        ready: bool,
    },
    /// The round runs.
    Running {
        /// Campaign or test.
        mode: RoundMode,
    },
    /// A save is written; the main menu follows (round-flow §14.1).
    Leaving,
    /// A level transition ended the round; the summary screen is up while
    /// the next round builds (round-flow §8, §11). `ready` = the next round
    /// is installed and waits for `RoundShown`.
    Summary {
        /// The next round is installed.
        ready: bool,
    },
    /// The crew died: the game-over summary offers Quit and Load
    /// (round-flow §13.1).
    GameOver,
    /// The campaign ended: slideshow and credits (round-flow §15). The next
    /// run's first round is built when they are over.
    CampaignEnd,
}

/// A command from a client screen (ADR 0021 §2 transition table).
pub enum FlowCommand<B: RoundBuilder> {
    /// New Game panel, Start (`campaign-setup.md` §7.2 step 4).
    NewCampaign(B::NewCampaign),
    /// Load Game panel (`save-list.md` §3.12): read `load`, save to `save`.
    LoadSave {
        /// The file read (the save or one of its backups).
        load: PathBuf,
        /// The save path *P*.
        save: PathBuf,
    },
    /// The test mode (`play --sub`).
    StartTest(B::Test),
    /// The loading screen closed and the round can be drawn (ADR §5).
    RoundShown,
    /// Pause-menu Retry: reload the last save (round-flow §14.2, §13.2).
    Reload,
    /// Pause-menu Save and Quit (§14.1).
    SaveAndQuit,
    /// Pause-menu Main Menu (§14.3), summary `QuitButton` (§13.1).
    Quit,
    /// The game screen ends the round with a transition (round-flow §7.3
    /// step 6, §7.6 "End the round now"); the round was returned first.
    EndRound(B::EndKind),
    /// The crew-dead timer ran out (§7.8, §13.1); the round was returned
    /// first.
    CrewDead,
    /// The end screen's credits are over (§15).
    CampaignEndFinished,
}

impl<B: RoundBuilder> FlowCommand<B> {
    /// A short name for logs and tests.
    pub fn name(&self) -> &'static str {
        match self {
            Self::NewCampaign(_) => "NewCampaign",
            Self::LoadSave { .. } => "LoadSave",
            Self::StartTest(_) => "StartTest",
            Self::RoundShown => "RoundShown",
            Self::Reload => "Reload",
            Self::SaveAndQuit => "SaveAndQuit",
            Self::Quit => "Quit",
            Self::EndRound(_) => "EndRound",
            Self::CrewDead => "CrewDead",
            Self::CampaignEndFinished => "CampaignEndFinished",
        }
    }
}

/// Why a command was not taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{command} refused in {state:?}: {reason}")]
pub struct Refused {
    /// The command.
    pub command: &'static str,
    /// The state it arrived in.
    pub state: FlowState,
    /// Why.
    pub reason: &'static str,
}

/// A one-shot event for the client, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowEvent {
    /// Open the in-game loading screen (round-flow §4 step 2;
    /// `loading-screen.md` §2.3).
    OpenLoadingScreen {
        /// Wait for a key at the end (campaign rounds).
        wait_for_key: bool,
    },
    /// The staging round was installed; the client prepares its scene.
    RoundInstalled {
        /// The round number (the scene generation follows it).
        round: u32,
    },
    /// The round runs.
    RoundStarted,
    /// A round build failed: show an error box over the main menu (§25,
    /// ADR §6).
    ErrorBox(String),
    /// The test round failed to build: `play --sub` exits with this error
    /// (ADR §6).
    TestFailed(String),
    /// The main menu is selected again.
    ToMainMenu,
    /// The end of a round has earned the player something.
    Feats(Vec<Feat>),
    /// The saving indicator (round-flow §18.2).
    Saving(bool),
    /// A round ended: show its summary ([`RoundFlow::summary`]); the summary
    /// screen while the next round builds, or the game-over summary.
    ShowSummary,
}

/// The latest state for the client screens (latest wins).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowSnapshot {
    /// The state.
    pub state: FlowState,
    /// Rounds installed so far.
    pub round: u32,
    /// A save is being written.
    pub saving: bool,
    /// The running job's stage.
    pub stage: Option<BuildStage>,
}

/// The round flow.
pub struct RoundFlow<B: RoundBuilder> {
    builder: Arc<B>,
    mode: JobMode,
    state: FlowState,
    job: Option<Job<B>>,
    /// Work waiting for the save writer before it may start (reload reads
    /// the file being written, ADR §7).
    deferred: Option<(JobWork<B>, FlowState)>,
    /// The installed round while it is not lent to the game screen.
    live: Option<B::Round>,
    /// The live round is lent to the game screen.
    lent: bool,
    events: Vec<FlowEvent>,
    round: u32,
    writer: SaveWriter,
    hook: Option<StageHook>,
    /// Seeds of the client-only stream of new and loaded sessions, taken on
    /// the owner thread (the jobs read no clock, ADR §4 rule 2).
    seeds: Box<dyn FnMut() -> u32 + Send>,
    /// Rounds dropped off the owner thread (joined on shutdown).
    droppers: Vec<std::thread::JoinHandle<()>>,
    /// The summary of the last round end (summary and game-over screens).
    summary: Option<B::Summary>,
    /// The session paths of a round that is gone (the game-over summary's
    /// Load button, §13.1; Retry on the end screen, §15).
    ended_paths: Option<(PathBuf, PathBuf)>,
    /// The campaign that ended, for its next run (§15).
    ended: Option<B::Session>,
}

/// A seed from the clock (the original seeds its client-only stream from
/// the time).
pub fn clock_seed() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u32)
}

impl<B: RoundBuilder> std::fmt::Debug for RoundFlow<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoundFlow")
            .field("state", &self.state)
            .field("round", &self.round)
            .field("lent", &self.lent)
            .finish_non_exhaustive()
    }
}

impl<B: RoundBuilder> RoundFlow<B> {
    /// A flow at the main menu.
    pub fn new(builder: Arc<B>, mode: JobMode) -> Self {
        Self {
            builder,
            mode,
            state: FlowState::MainMenu,
            job: None,
            deferred: None,
            live: None,
            lent: false,
            events: Vec::new(),
            round: 0,
            writer: SaveWriter::new(mode),
            hook: None,
            seeds: Box::new(clock_seed),
            droppers: Vec::new(),
            summary: None,
            ended_paths: None,
            ended: None,
        }
    }

    /// Replaces the seed source of the client-only stream (tests and
    /// reproducible runs).
    pub fn set_seed_source(&mut self, seeds: Box<dyn FnMut() -> u32 + Send>) {
        self.seeds = seeds;
    }

    /// Runs `hook` at every build stage boundary (determinism tests).
    pub fn set_stage_hook(&mut self, hook: Option<StageHook>) {
        self.hook = hook;
    }

    /// The builder.
    pub fn builder(&self) -> &Arc<B> {
        &self.builder
    }

    /// Replaces the builder (new content or language) while no job and no
    /// round exist; false otherwise.
    pub fn set_builder(&mut self, builder: Arc<B>) -> bool {
        if self.state != FlowState::MainMenu || self.job.is_some() || self.live.is_some() {
            return false;
        }
        self.builder = builder;
        true
    }

    /// The state.
    pub fn state(&self) -> FlowState {
        self.state
    }

    /// The snapshot for the client.
    pub fn snapshot(&mut self) -> FlowSnapshot {
        FlowSnapshot {
            state: self.state,
            round: self.round,
            saving: self.writer.busy(),
            stage: self.job.as_ref().map(|j| j.context.current()),
        }
    }

    /// Events since the last call, in order.
    pub fn take_events(&mut self) -> Vec<FlowEvent> {
        std::mem::take(&mut self.events)
    }

    /// The menu ignores input (ADR decision 3).
    pub fn menu_input_blocked(&self) -> bool {
        self.state == FlowState::PreparingSession
    }

    fn tell_feats(&mut self, feats: Vec<Feat>) {
        if !feats.is_empty() {
            self.events.push(FlowEvent::Feats(feats));
        }
    }

    fn refuse(&self, command: &'static str, reason: &'static str) -> Result<(), Refused> {
        Err(Refused {
            command,
            state: self.state,
            reason,
        })
    }

    /// Takes a command (ADR §2 transition table). Refused commands change
    /// nothing.
    pub fn command(&mut self, command: FlowCommand<B>) -> Result<(), Refused> {
        let name = command.name();
        match (self.state, command) {
            (FlowState::MainMenu, FlowCommand::NewCampaign(setup)) => {
                let seed = (self.seeds)();
                self.start_job(
                    JobWork::NewCampaign(setup, seed),
                    FlowState::PreparingSession,
                );
                Ok(())
            }
            (FlowState::MainMenu, FlowCommand::LoadSave { load, save }) => {
                if load.as_os_str().is_empty() {
                    // save-list §3.12 step 1: a blank path does nothing.
                    return self.refuse(name, "blank path");
                }
                let seed = (self.seeds)();
                self.start_job(
                    JobWork::Load { load, save, seed },
                    FlowState::PreparingSession,
                );
                Ok(())
            }
            (FlowState::MainMenu, FlowCommand::StartTest(setup)) => {
                self.events.push(FlowEvent::OpenLoadingScreen {
                    wait_for_key: false,
                });
                self.start_job(
                    JobWork::Test(setup),
                    FlowState::LoadingRound {
                        mode: RoundMode::Test,
                        ready: false,
                    },
                );
                Ok(())
            }
            (FlowState::LoadingRound { mode, ready: true }, FlowCommand::RoundShown) => {
                self.state = FlowState::Running { mode };
                self.events.push(FlowEvent::RoundStarted);
                Ok(())
            }
            (FlowState::LoadingRound { .. }, FlowCommand::RoundShown) => {
                self.refuse(name, "the round is not built yet")
            }
            (FlowState::Running { .. }, FlowCommand::Quit) => {
                if self.lent {
                    return self.refuse(name, "the round is lent to the game screen");
                }
                self.drop_live();
                self.leave_to_menu();
                Ok(())
            }
            (FlowState::Running { mode }, FlowCommand::Reload) => {
                if self.lent {
                    return self.refuse(name, "the round is lent to the game screen");
                }
                if mode != RoundMode::Campaign {
                    return self.refuse(name, "no save to reload in the test mode");
                }
                let Some((load, save)) = self.live.as_ref().and_then(|r| self.builder.paths(r))
                else {
                    return self.refuse(name, "the round has no session");
                };
                self.drop_live();
                // §13.2 reads the load path: wait for pending writes first.
                let seed = (self.seeds)();
                self.start_job(
                    JobWork::Load { load, save, seed },
                    FlowState::PreparingSession,
                );
                Ok(())
            }
            (FlowState::Running { mode }, FlowCommand::SaveAndQuit) => {
                if self.lent {
                    return self.refuse(name, "the round is lent to the game screen");
                }
                if mode != RoundMode::Campaign {
                    return self.refuse(name, "the test mode does not save");
                }
                let Some(mut round) = self.live.take() else {
                    return self.refuse(name, "no live round");
                };
                // Capture on the owner thread (ADR §7 part 1); a failure is a
                // console error and the flow continues (save-format §8.5).
                match self.builder.capture_save(&mut round) {
                    Ok(Some(request)) => {
                        self.events.push(FlowEvent::Saving(true));
                        self.writer.submit(request);
                    }
                    Ok(None) => {}
                    Err(e) => tracing::error!("save and quit: {e}"),
                }
                self.drop_round(round);
                self.state = FlowState::Leaving;
                self.poll();
                Ok(())
            }
            (FlowState::Running { mode }, FlowCommand::EndRound(kind)) => {
                if self.lent {
                    return self.refuse(name, "the round is lent to the game screen");
                }
                if mode != RoundMode::Campaign {
                    return self.refuse(name, "the test mode has no transitions");
                }
                let Some(mut round) = self.live.take() else {
                    return self.refuse(name, "no live round");
                };
                let Some(out) = self.builder.end_round(&mut round, kind, false) else {
                    self.live = Some(round);
                    return self.refuse(name, "no transition available");
                };
                self.summary = Some(out.summary);
                self.tell_feats(out.feats);
                if let Some(request) = out.save {
                    self.events.push(FlowEvent::Saving(true));
                    self.writer.submit(request);
                }
                let paths = self.builder.paths(&round);
                match self.builder.take_session(&mut round).filter(|_| out.next) {
                    Some(session) if out.ending => {
                        self.ended_paths = paths;
                        self.ended = Some(session);
                        self.drop_round(round);
                        self.state = FlowState::CampaignEnd;
                    }
                    Some(session) => {
                        // §11 step 2: the next round builds behind the
                        // summary screen; the old world goes into the job.
                        self.events.push(FlowEvent::ShowSummary);
                        // The job reads no file: it need not wait for the
                        // round-end save (ADR 0021 §7).
                        self.state = FlowState::Summary { ready: false };
                        self.launch(JobWork::Next(session, Some(Box::new(round))));
                    }
                    None => {
                        self.drop_round(round);
                        self.state = FlowState::GameOver;
                        self.events.push(FlowEvent::ShowSummary);
                    }
                }
                Ok(())
            }
            (FlowState::Running { mode }, FlowCommand::CrewDead) => {
                if self.lent {
                    return self.refuse(name, "the round is lent to the game screen");
                }
                if mode != RoundMode::Campaign {
                    return self.refuse(name, "the test mode has no game over");
                }
                let Some(mut round) = self.live.take() else {
                    return self.refuse(name, "no live round");
                };
                // The paths stay for the reload (§13.2).
                let paths = self.builder.paths(&round);
                if let Some(out) = self
                    .builder
                    .end_round(&mut round, B::EndKind::default(), true)
                {
                    self.summary = Some(out.summary);
                    self.tell_feats(out.feats);
                }
                self.ended_paths = paths;
                self.drop_round(round);
                self.state = FlowState::GameOver;
                self.events.push(FlowEvent::ShowSummary);
                Ok(())
            }
            (FlowState::Summary { ready: true }, FlowCommand::RoundShown) => {
                self.state = FlowState::Running {
                    mode: RoundMode::Campaign,
                };
                self.events.push(FlowEvent::RoundStarted);
                Ok(())
            }
            (FlowState::CampaignEnd, FlowCommand::CampaignEndFinished) => {
                let Some(session) = self.ended.take() else {
                    return self.refuse(name, "no campaign");
                };
                self.ended_paths = None;
                self.events
                    .push(FlowEvent::OpenLoadingScreen { wait_for_key: true });
                self.state = FlowState::LoadingRound {
                    mode: RoundMode::Campaign,
                    ready: false,
                };
                self.launch(JobWork::Next(session, None));
                Ok(())
            }
            (FlowState::GameOver | FlowState::CampaignEnd, FlowCommand::Quit) => {
                self.ended = None;
                self.ended_paths = None;
                self.leave_to_menu();
                Ok(())
            }
            (FlowState::GameOver | FlowState::CampaignEnd, FlowCommand::Reload) => {
                let Some((load, save)) = self.ended_paths.take() else {
                    return self.refuse(name, "no save to reload");
                };
                self.ended = None;
                let seed = (self.seeds)();
                self.start_job(
                    JobWork::Load { load, save, seed },
                    FlowState::PreparingSession,
                );
                Ok(())
            }
            (FlowState::Summary { .. }, _) => self.refuse(name, "the next round is being built"),
            (FlowState::GameOver, _) => self.refuse(name, "game over"),
            (FlowState::CampaignEnd, _) => self.refuse(name, "the campaign ended"),
            (FlowState::PreparingSession, _) => self.refuse(name, "the session is being prepared"),
            (FlowState::Leaving, _) => self.refuse(name, "a save is being written"),
            (FlowState::MainMenu, _) => self.refuse(name, "no round"),
            (FlowState::LoadingRound { .. }, _) => self.refuse(name, "the round is loading"),
            (FlowState::Running { .. }, _) => self.refuse(name, "a round is running"),
        }
    }

    fn start_job(&mut self, work: JobWork<B>, next: FlowState) {
        self.state = next;
        if self.writer.busy() {
            self.deferred = Some((work, next));
            return;
        }
        self.launch(work);
    }

    fn launch(&mut self, work: JobWork<B>) {
        let job = build::spawn(self.mode, &self.builder, work, self.hook.clone());
        self.job = Some(job);
        self.poll_job();
    }

    fn leave_to_menu(&mut self) {
        if self.writer.busy() {
            self.state = FlowState::Leaving;
        } else {
            self.state = FlowState::MainMenu;
            self.events.push(FlowEvent::ToMainMenu);
        }
    }

    /// Drops a round off the owner thread (ADR §3: a large drop never stalls
    /// the owner).
    fn drop_round(&mut self, round: B::Round) {
        match self.mode {
            JobMode::Inline => drop(round),
            JobMode::Thread => {
                let spawned = std::thread::Builder::new()
                    .name("round-drop".into())
                    .spawn(move || drop(round));
                match spawned {
                    Ok(h) => self.droppers.push(h),
                    Err(e) => tracing::warn!("cannot drop the round on a worker: {e}"),
                }
            }
        }
        self.droppers.retain(|h| !h.is_finished());
    }

    fn drop_live(&mut self) {
        if let Some(round) = self.live.take() {
            self.drop_round(round);
        }
    }

    /// Checks the job and the save writer; call at the start of every
    /// update, before any tick (ADR §4 "Result and hand-over").
    pub fn poll(&mut self) {
        let finished = self.writer.take_finished();
        let busy = self.writer.busy();
        if !finished.is_empty() && !busy {
            // The saving indicator goes off after the writes, failed or not
            // (failures were logged as console errors, save-format §8.5).
            self.events.push(FlowEvent::Saving(false));
        }
        if !busy {
            if let Some((work, _)) = self.deferred.take() {
                self.launch(work);
            }
            if self.state == FlowState::Leaving {
                self.state = FlowState::MainMenu;
                self.events.push(FlowEvent::ToMainMenu);
            }
        }
        self.poll_job();
    }

    fn poll_job(&mut self) {
        loop {
            let Some(job) = self.job.as_mut() else {
                return;
            };
            let msg = match job.rx.try_recv() {
                Ok(m) => m,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    // The job ended; join its thread.
                    if let Some(mut j) = self.job.take()
                        && let Some(h) = j.handle.take()
                        && h.join().is_err()
                    {
                        tracing::error!("the round build thread panicked outside its guard");
                    }
                    return;
                }
            };
            self.on_job_msg(msg);
        }
    }

    fn on_job_msg(&mut self, msg: JobMsg<B>) {
        match msg {
            JobMsg::SessionReady => {
                if self.state == FlowState::PreparingSession {
                    self.state = FlowState::LoadingRound {
                        mode: RoundMode::Campaign,
                        ready: false,
                    };
                    self.events
                        .push(FlowEvent::OpenLoadingScreen { wait_for_key: true });
                }
            }
            JobMsg::Ready(round) => {
                if self.state == (FlowState::Summary { ready: false }) {
                    self.live = Some(*round);
                    self.lent = false;
                    self.round += 1;
                    self.state = FlowState::Summary { ready: true };
                    self.events
                        .push(FlowEvent::RoundInstalled { round: self.round });
                } else if let FlowState::LoadingRound { mode, ready: false } = self.state {
                    // Install between two ticks (ADR §5).
                    self.live = Some(*round);
                    self.lent = false;
                    self.round += 1;
                    self.state = FlowState::LoadingRound { mode, ready: true };
                    self.events
                        .push(FlowEvent::RoundInstalled { round: self.round });
                } else {
                    self.drop_round(*round);
                }
            }
            JobMsg::Failed {
                before_session,
                error,
            } => {
                let test = matches!(
                    self.state,
                    FlowState::LoadingRound {
                        mode: RoundMode::Test,
                        ..
                    }
                );
                if error == BuildError::Cancelled {
                    tracing::info!("round build cancelled");
                } else if before_session {
                    // As the original: a console error, the menu stays
                    // (round-flow §2 step 1, save-list §3.12, ADR §6).
                    tracing::error!("starting the game failed: {error}");
                } else if test {
                    tracing::error!("the test round failed: {error}");
                    self.events.push(FlowEvent::TestFailed(error.to_string()));
                } else {
                    // §25 rule for every round build (ADR decision 2).
                    tracing::error!("the round could not be started: {error}");
                    self.events.push(FlowEvent::ErrorBox(error.to_string()));
                }
                self.state = FlowState::MainMenu;
                self.events.push(FlowEvent::ToMainMenu);
            }
        }
    }

    /// Lends the live round to the game screen (it ticks it on this thread).
    /// `None` unless a round runs and is not lent already.
    pub fn take_round(&mut self) -> Option<B::Round> {
        if !matches!(self.state, FlowState::Running { .. }) || self.lent {
            return None;
        }
        let round = self.live.take()?;
        self.lent = true;
        Some(round)
    }

    /// The game screen gives the round back (before an exit command).
    pub fn return_round(&mut self, round: B::Round) {
        if self.lent && self.live.is_none() {
            self.live = Some(round);
            self.lent = false;
        } else {
            tracing::warn!("a round was returned that the flow did not lend");
            self.drop_round(round);
        }
    }

    /// The summary of the last round end.
    pub fn summary(&self) -> Option<&B::Summary> {
        self.summary.as_ref()
    }

    /// The live round (not while lent).
    pub fn live(&self) -> Option<&B::Round> {
        self.live.as_ref()
    }

    /// The live round, mutably (not while lent).
    pub fn live_mut(&mut self) -> Option<&mut B::Round> {
        self.live.as_mut()
    }

    /// Application exit (ADR §4 "Cancellation", §7): cancels and joins the
    /// job, waits for the save writer and drops the round.
    pub fn shutdown(&mut self) {
        if let Some(mut job) = self.job.take() {
            job.cancel_and_join();
        }
        self.deferred = None;
        self.writer.wait();
        if !self.writer.take_finished().is_empty() {
            self.events.push(FlowEvent::Saving(false));
        }
        self.live = None;
        for h in self.droppers.drain(..) {
            let _ = h.join();
        }
        self.state = FlowState::MainMenu;
    }

    /// The job is still running or waiting for the writer.
    pub fn building(&self) -> bool {
        self.job.is_some() || self.deferred.is_some()
    }
}

impl<B: RoundBuilder> Drop for RoundFlow<B> {
    fn drop(&mut self) {
        if let Some(mut job) = self.job.take() {
            job.cancel_and_join();
        }
        self.writer.wait();
    }
}

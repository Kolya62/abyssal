// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Background build jobs: the one ordered procedure that prepares a session
//! and starts its round on a staging world, the cancel token, the stage
//! cell and panic containment.
//!
//! Rules: `docs/adr/0021-round-flow-state-machine.md` §4 (jobs, thread,
//! inputs and determinism, result, progress, cancellation, panics).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc;

use super::RoundBuilder;

/// Why a build failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    /// Content or save data refused the build (an ordinary error, never a
    /// panic, `AGENTS.md` §3).
    #[error("{0}")]
    Data(String),
    /// A file could not be read or written.
    #[error("{0}")]
    Io(String),
    /// The job panicked; the panic was contained (ADR 0021 §4 "Panics").
    #[error("the round build panicked: {0}")]
    Panicked(String),
    /// The job was cancelled (application exit).
    #[error("cancelled")]
    Cancelled,
}

/// Set when the application exits; checked between the steps of a build.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// A token that is not set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks the job to stop at its next step.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// The job should stop.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Where a build is (for logs and spans; never shown as a percentage,
/// `loading-screen.md` §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BuildStage {
    /// Not started.
    Idle = 0,
    /// Creating or loading the session (round-flow §2, §3).
    Session = 1,
    /// Unloading the previous round (§5.1 step 3).
    Unloading = 2,
    /// Round missions (§5.1 step 4).
    Missions = 3,
    /// Loading the main submarine (§5.1 step 5).
    Submarine = 4,
    /// Level generation (§5.1 step 7).
    Level = 5,
    /// Outposts and sub placement (§5.2 step 3).
    Outposts = 6,
    /// Game mode start (§5.4).
    ModeStart = 7,
    /// Crew spawn (§5.3).
    Crew = 8,
    /// Outpost NPCs (§5.2 step 11).
    Npcs = 9,
    /// Automatic item placement (§5.2 step 11).
    Supplies = 10,
    /// Finished.
    Done = 11,
}

impl BuildStage {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Session,
            2 => Self::Unloading,
            3 => Self::Missions,
            4 => Self::Submarine,
            5 => Self::Level,
            6 => Self::Outposts,
            7 => Self::ModeStart,
            8 => Self::Crew,
            9 => Self::Npcs,
            10 => Self::Supplies,
            11 => Self::Done,
            _ => Self::Idle,
        }
    }
}

/// A callback run at every stage boundary (tests inject delays with it to
/// show that results do not depend on timing).
pub type StageHook = Arc<dyn Fn(BuildStage) + Send + Sync>;

/// What a job body gets besides its owned inputs: the cancel token and the
/// stage cell.
#[derive(Clone)]
pub struct JobContext {
    cancel: CancelToken,
    stage: Arc<AtomicU8>,
    hook: Option<StageHook>,
}

impl std::fmt::Debug for JobContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobContext")
            .field("cancelled", &self.cancel.is_cancelled())
            .field("stage", &self.current())
            .finish()
    }
}

impl JobContext {
    /// A context for running a build directly (tools and tests).
    pub fn detached() -> Self {
        Self {
            cancel: CancelToken::new(),
            stage: Arc::new(AtomicU8::new(0)),
            hook: None,
        }
    }

    /// Enters `stage`: publishes it, runs the hook, and stops the build if it
    /// was cancelled.
    pub fn stage(&self, stage: BuildStage) -> Result<(), BuildError> {
        if self.cancel.is_cancelled() {
            return Err(BuildError::Cancelled);
        }
        self.stage.store(stage as u8, Ordering::Relaxed);
        tracing::debug!("round build: {stage:?}");
        if let Some(hook) = &self.hook {
            hook(stage);
        }
        if self.cancel.is_cancelled() {
            return Err(BuildError::Cancelled);
        }
        Ok(())
    }

    /// The cancel flag itself, for work that checks it between its own
    /// steps (level generation, `level::RoundRequest::cancel`).
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel.0)
    }

    /// The stage last entered.
    pub fn current(&self) -> BuildStage {
        BuildStage::from_u8(self.stage.load(Ordering::Relaxed))
    }

    /// The cancel token.
    pub fn cancel_token(&self) -> &CancelToken {
        &self.cancel
    }
}

/// Where jobs run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobMode {
    /// On the calling thread, at once (tests; ADR 0021 "synchronous fake
    /// builder").
    Inline,
    /// On a named `round-build` thread, at most one at a time.
    Thread,
}

/// The work of one job.
pub(super) enum JobWork<B: RoundBuilder> {
    /// New campaign (round-flow §2), then its first round.
    NewCampaign(B::NewCampaign, u32),
    /// Load a save (§3) or reload (§13.2), then its round.
    Load {
        /// Read from.
        load: PathBuf,
        /// Save to.
        save: PathBuf,
        /// Seed of the client-only stream, taken by the owner.
        seed: u32,
    },
    /// The test mode's round (ADR 0021 §8).
    Test(B::Test),
    /// The next round after a level transition (round-flow §11 step 2):
    /// the old round is dropped first (§5.1 step 3, ADR 0021 §3).
    Next(B::Session, Option<Box<B::Round>>),
}

/// What a job reports, in order.
pub(super) enum JobMsg<B: RoundBuilder> {
    /// The session exists; the round start follows (§4 step 1 done).
    SessionReady,
    /// The staging round is complete.
    Ready(Box<B::Round>),
    /// The job failed; `before_session` = no session was created.
    Failed {
        /// No session existed yet (§6 of the ADR: console error only).
        before_session: bool,
        /// Why.
        error: BuildError,
    },
}

/// A running (or finished) job.
pub(super) struct Job<B: RoundBuilder> {
    pub rx: mpsc::Receiver<JobMsg<B>>,
    pub handle: Option<std::thread::JoinHandle<()>>,
    pub context: JobContext,
}

impl<B: RoundBuilder> Job<B> {
    /// Cancels the job and waits for its thread (bounded by one stage).
    pub fn cancel_and_join(&mut self) {
        self.context.cancel.cancel();
        if let Some(h) = self.handle.take()
            && h.join().is_err()
        {
            tracing::error!("the round build thread panicked outside its guard");
        }
    }
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_owned()
    }
}

/// Runs `f` with panics turned into [`BuildError::Panicked`]. Sound because
/// the job owns everything it touches (ADR 0021 §4).
fn guarded<T>(f: impl FnOnce() -> Result<T, BuildError>) -> Result<T, BuildError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|p| Err(BuildError::Panicked(panic_text(p.as_ref()))))
}

/// The job body: one ordered procedure (ADR 0021 §4 "Jobs").
fn run_job<B: RoundBuilder>(
    builder: &B,
    work: JobWork<B>,
    cx: &JobContext,
    tx: &mpsc::Sender<JobMsg<B>>,
) {
    let session = match work {
        JobWork::Test(setup) => {
            let msg = match guarded(|| builder.start_test(setup, cx)) {
                Ok(round) => JobMsg::Ready(Box::new(round)),
                Err(error) => JobMsg::Failed {
                    before_session: false,
                    error,
                },
            };
            let _ = tx.send(msg);
            return;
        }
        JobWork::Next(session, old) => {
            drop(old);
            let msg = match guarded(|| builder.start_round(session, cx)) {
                Ok(round) => {
                    let _ = cx.stage(BuildStage::Done);
                    JobMsg::Ready(Box::new(round))
                }
                Err(error) => JobMsg::Failed {
                    before_session: false,
                    error,
                },
            };
            let _ = tx.send(msg);
            return;
        }
        JobWork::NewCampaign(setup, seed) => guarded(|| {
            cx.stage(BuildStage::Session)?;
            builder.new_campaign(setup, seed, cx)
        }),
        JobWork::Load { load, save, seed } => guarded(|| {
            cx.stage(BuildStage::Session)?;
            builder.load_save(&load, &save, seed, cx)
        }),
    };
    let session = match session {
        Ok(s) => s,
        Err(error) => {
            let _ = tx.send(JobMsg::Failed {
                before_session: true,
                error,
            });
            return;
        }
    };
    let _ = tx.send(JobMsg::SessionReady);
    let msg = match guarded(|| builder.start_round(session, cx)) {
        Ok(round) => {
            let _ = cx.stage(BuildStage::Done);
            JobMsg::Ready(Box::new(round))
        }
        Err(error) => JobMsg::Failed {
            before_session: false,
            error,
        },
    };
    let _ = tx.send(msg);
}

/// Starts a job (inline: runs it to the end before returning).
pub(super) fn spawn<B: RoundBuilder>(
    mode: JobMode,
    builder: &Arc<B>,
    work: JobWork<B>,
    hook: Option<StageHook>,
) -> Job<B> {
    let (tx, rx) = mpsc::channel();
    let context = JobContext {
        cancel: CancelToken::new(),
        stage: Arc::new(AtomicU8::new(0)),
        hook,
    };
    let handle = match mode {
        JobMode::Inline => {
            run_job(builder.as_ref(), work, &context, &tx);
            None
        }
        JobMode::Thread => {
            let builder = Arc::clone(builder);
            let cx = context.clone();
            let spawned = std::thread::Builder::new()
                .name("round-build".into())
                .spawn(move || run_job(builder.as_ref(), work, &cx, &tx));
            match spawned {
                Ok(h) => Some(h),
                Err(e) => {
                    // The work moved into the failed closure; report it.
                    let (tx2, rx2) = mpsc::channel();
                    let _ = tx2.send(JobMsg::Failed {
                        before_session: true,
                        error: BuildError::Io(format!("cannot start the round build thread: {e}")),
                    });
                    return Job {
                        rx: rx2,
                        handle: None,
                        context,
                    };
                }
            }
        }
    };
    Job {
        rx,
        handle,
        context,
    }
}

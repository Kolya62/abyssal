// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The hitch detector (`docs/adr/0027-interface-hitches.md`): a `tracing`
//! layer that times the stages of each frame and logs, for every frame
//! longer than twice its budget, which stage took the time.
//!
//! Instrumented code opens TRACE spans with the target [`TARGET`]:
//!
//! - one span named [`FRAME`] per frame of a thread, with the fields
//!   `thread` (a name) and `budget_us` (the frame budget in microseconds);
//! - stage spans (any other name, e.g. [`TEXTURE_LOAD`]) inside it. A stage's
//!   time is counted without the stages nested inside it, so the stages of a
//!   frame add up to at most the frame.
//!
//! An INFO event with the target [`TARGET`] and a `phase` field ends the
//! current measuring phase: the worst frame of each thread since the last
//! phase event is logged under the old phase's name (the scripted interface
//! tour marks each interface this way).
//!
//! The layer is installed only when `RUST_LOG` names the target
//! (`RUST_LOG=abyssal::hitch=info`), so normal runs create none of these
//! spans.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tracing::span::{Attributes, Id};
use tracing::{Metadata, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::{FilterFn, Filtered};
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

/// The target of every hitch span and report.
pub const TARGET: &str = "abyssal::hitch";
/// The name of the per-frame span.
pub const FRAME: &str = "frame";
/// Stage: loading a texture (decode and upload) a frame needs.
pub const TEXTURE_LOAD: &str = "texture_load";
/// Stage: opening a font face or rasterising and uploading glyphs.
pub const GLYPHS: &str = "glyphs";
/// Stage: building an interface's layout.
pub const LAYOUT: &str = "layout";
/// Stage: creating GPU pipelines.
pub const PIPELINES: &str = "pipelines";
/// Stage: simulation ticks.
pub const SIM: &str = "sim";

/// True when `RUST_LOG` asks for hitch reports.
pub fn requested() -> bool {
    std::env::var("RUST_LOG").is_ok_and(|v| v.contains(TARGET))
}

/// The hitch layer with its filter (only hitch spans and events reach it),
/// or `None` when [`requested`] is false.
pub fn layer<S>() -> Option<Filtered<HitchLayer, FilterFn, S>>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    requested().then(|| HitchLayer::default().with_filter(hitch_filter()))
}

fn hitch_filter() -> FilterFn {
    FilterFn::new(|meta: &Metadata<'_>| meta.target() == TARGET)
}

/// Time of one stage within a frame: total and number of spans.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StageTime {
    /// Exclusive time (nested stages not counted).
    pub time: Duration,
    /// Spans of this stage in the frame.
    pub count: u32,
}

/// One finished frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameReport {
    /// The thread's name from the frame span.
    pub thread: String,
    /// Busy time of the frame span.
    pub total: Duration,
    /// The budget from the frame span.
    pub budget: Duration,
    /// Stages in first-seen order.
    pub stages: Vec<(&'static str, StageTime)>,
}

impl FrameReport {
    /// The frame's time not inside any stage.
    pub fn other(&self) -> Duration {
        let staged: Duration = self.stages.iter().map(|(_, s)| s.time).sum();
        self.total.saturating_sub(staged)
    }

    /// Is this frame a hitch (longer than twice its budget)?
    pub fn is_hitch(&self) -> bool {
        !self.budget.is_zero() && self.total > self.budget * 2
    }
}

impl std::fmt::Display for FrameReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        write!(
            f,
            "{} frame {:.1} ms (budget {:.1} ms):",
            self.thread,
            ms(self.total),
            ms(self.budget)
        )?;
        let mut stages = self.stages.clone();
        stages.sort_by_key(|s| std::cmp::Reverse(s.1.time));
        for (name, s) in stages
            .iter()
            .filter(|(_, s)| s.time >= Duration::from_micros(50))
        {
            write!(f, " {name} {:.1} ms", ms(s.time))?;
            if s.count > 1 {
                write!(f, " ({}×)", s.count)?;
            }
            f.write_str(",")?;
        }
        write!(f, " other {:.1} ms", ms(self.other()))
    }
}

/// Per-span timing kept in the span's extensions.
#[derive(Debug)]
struct Timing {
    name: &'static str,
    frame: Option<FrameMeta>,
    entered: Option<Instant>,
    busy: Duration,
    children: Duration,
    stages: Vec<(&'static str, StageTime)>,
}

#[derive(Debug, Clone)]
struct FrameMeta {
    thread: String,
    budget: Duration,
}

/// Reads the frame span's fields.
#[derive(Default)]
struct FrameFields {
    thread: Option<String>,
    budget_us: Option<u64>,
    phase: Option<String>,
}

impl tracing::field::Visit for FrameFields {
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        if field.name() == "budget_us" {
            self.budget_us = Some(value);
        }
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        if field.name() == "budget_us" {
            self.budget_us = u64::try_from(value).ok();
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        match field.name() {
            "thread" => self.thread = Some(value.to_owned()),
            "phase" => self.phase = Some(value.to_owned()),
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "thread" => self.thread = Some(format!("{value:?}").trim_matches('"').to_owned()),
            "phase" => self.phase = Some(format!("{value:?}").trim_matches('"').to_owned()),
            _ => {}
        }
    }
}

/// The worst frame of each thread in the current phase.
#[derive(Debug, Default)]
struct Phase {
    name: String,
    worst: Vec<FrameReport>,
    frames: Vec<(String, u32)>,
}

impl Phase {
    fn add(&mut self, report: &FrameReport) {
        match self.frames.iter_mut().find(|(t, _)| *t == report.thread) {
            Some((_, n)) => *n += 1,
            None => self.frames.push((report.thread.clone(), 1)),
        }
        match self.worst.iter_mut().find(|w| w.thread == report.thread) {
            Some(w) if w.total < report.total => *w = report.clone(),
            Some(_) => {}
            None => self.worst.push(report.clone()),
        }
    }
}

#[derive(Debug, Default)]
struct Phases {
    current: Phase,
    pending: Vec<String>,
}

/// The hitch detector layer (see the module docs).
#[derive(Debug, Default)]
pub struct HitchLayer {
    /// The current phase and reports not logged yet. Locked once per frame
    /// per thread and per phase event, only while hitch reports are on;
    /// never on a hot path of a normal run (the layer is not installed
    /// then).
    phase: Mutex<Phases>,
}

impl HitchLayer {
    /// Ends the current phase. Called from `on_event`, where `tracing`
    /// drops nested events, so the report waits for the next span close.
    fn finish_phase(&self, next: String) {
        let Ok(mut phase) = self.phase.lock() else {
            return;
        };
        let done = std::mem::replace(
            &mut phase.current,
            Phase {
                name: next,
                ..Phase::default()
            },
        );
        let name = if done.name.is_empty() {
            "start"
        } else {
            done.name.as_str()
        };
        let mut worst = done.worst.clone();
        worst.sort_by(|a, b| a.thread.cmp(&b.thread));
        for w in &worst {
            let frames = done
                .frames
                .iter()
                .find(|(t, _)| *t == w.thread)
                .map_or(0, |(_, n)| *n);
            phase
                .pending
                .push(format!("phase \"{name}\": worst of {frames} {w}"));
        }
    }

    /// Logs the phase reports waiting since the last phase event.
    fn flush(&self) {
        let pending = match self.phase.lock() {
            Ok(mut p) if !p.pending.is_empty() => std::mem::take(&mut p.pending),
            _ => return,
        };
        for line in pending {
            tracing::info!(target: TARGET, "{line}");
        }
    }
}

impl<S> Layer<S> for HitchLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let name = attrs.metadata().name();
        let frame = (name == FRAME).then(|| {
            let mut fields = FrameFields::default();
            attrs.record(&mut fields);
            FrameMeta {
                thread: fields.thread.unwrap_or_else(|| "?".to_owned()),
                budget: Duration::from_micros(fields.budget_us.unwrap_or(0)),
            }
        });
        span.extensions_mut().insert(Timing {
            name,
            frame,
            entered: None,
            busy: Duration::ZERO,
            children: Duration::ZERO,
            stages: Vec::new(),
        });
    }

    fn on_enter(&self, id: &Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id)
            && let Some(t) = span.extensions_mut().get_mut::<Timing>()
        {
            t.entered = Some(Instant::now());
        }
    }

    fn on_exit(&self, id: &Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id)
            && let Some(t) = span.extensions_mut().get_mut::<Timing>()
            && let Some(at) = t.entered.take()
        {
            t.busy += at.elapsed();
        }
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else { return };
        let Some(timing) = span.extensions_mut().remove::<Timing>() else {
            return;
        };
        if let Some(meta) = timing.frame {
            let report = FrameReport {
                thread: meta.thread,
                total: timing.busy,
                budget: meta.budget,
                stages: timing.stages,
            };
            if let Ok(mut phase) = self.phase.lock() {
                phase.current.add(&report);
            }
            self.flush();
            if report.is_hitch() {
                tracing::info!(target: TARGET, "hitch: {report}");
            }
            return;
        }
        let exclusive = timing.busy.saturating_sub(timing.children);
        // The nearest enclosing hitch span takes this one's time as a
        // child; the enclosing frame counts it under the stage's name.
        let mut parent_done = false;
        for ancestor in span.scope().skip(1) {
            let mut ext = ancestor.extensions_mut();
            let Some(t) = ext.get_mut::<Timing>() else {
                continue;
            };
            if !parent_done {
                t.children += timing.busy;
                parent_done = true;
            }
            if t.frame.is_some() {
                match t.stages.iter_mut().find(|(n, _)| *n == timing.name) {
                    Some((_, s)) => {
                        s.time += exclusive;
                        s.count += 1;
                    }
                    None => t.stages.push((
                        timing.name,
                        StageTime {
                            time: exclusive,
                            count: 1,
                        },
                    )),
                }
                break;
            }
        }
    }

    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        let mut fields = FrameFields::default();
        event.record(&mut fields);
        if let Some(phase) = fields.phase {
            self.finish_phase(phase);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;

    /// A layer that records the hitch reports it sees.
    struct Reports(std::sync::Arc<Mutex<Vec<String>>>);

    impl<S: Subscriber> Layer<S> for Reports {
        fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
            #[derive(Default)]
            struct Message(String);
            impl tracing::field::Visit for Message {
                fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
                    if f.name() == "message" {
                        self.0 = format!("{v:?}");
                    }
                }
            }
            let mut m = Message::default();
            event.record(&mut m);
            if let Ok(mut r) = self.0.lock() {
                r.push(m.0);
            }
        }
    }

    fn busy(ms: u64) {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            std::hint::spin_loop();
        }
    }

    #[test]
    fn a_long_frame_names_its_stages_without_double_counting() {
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry()
            .with(HitchLayer::default().with_filter(hitch_filter()))
            .with(Reports(std::sync::Arc::clone(&seen)));
        tracing::subscriber::with_default(subscriber, || {
            {
                let _f = tracing::trace_span!(target: TARGET, FRAME, thread = "client", budget_us = 2000_u64)
                    .entered();
                let _l = tracing::trace_span!(target: TARGET, LAYOUT).entered();
                busy(3);
                {
                    let _g = tracing::trace_span!(target: TARGET, GLYPHS).entered();
                    busy(4);
                }
            }
            {
                // A short frame is no hitch.
                let _f = tracing::trace_span!(target: TARGET, FRAME, thread = "client", budget_us = 100_000_u64)
                    .entered();
            }
            tracing::info!(target: TARGET, phase = "end");
            // The report is logged at the next span close.
            drop(tracing::trace_span!(target: TARGET, FRAME, thread = "client", budget_us = 100_000_u64).entered());
        });
        let seen = seen.lock().map(|s| s.clone()).unwrap_or_default();
        let hitches: Vec<&String> = seen.iter().filter(|m| m.starts_with("hitch:")).collect();
        assert_eq!(hitches.len(), 1, "{seen:?}");
        let h = hitches[0];
        assert!(h.contains("client frame"), "{h}");
        // Glyphs (4 ms) nested in layout (3 ms + 4 ms) count once each.
        let stage = |name: &str| -> f64 {
            let at = h.find(&format!(" {name} ")).expect("stage listed") + name.len() + 2;
            h[at..]
                .split(' ')
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(-1.0)
        };
        assert!((3.0..6.0).contains(&stage(LAYOUT)), "{h}");
        assert!((4.0..7.0).contains(&stage(GLYPHS)), "{h}");
        let phase: Vec<&String> = seen.iter().filter(|m| m.starts_with("phase")).collect();
        assert_eq!(phase.len(), 1, "{seen:?}");
        assert!(phase[0].contains("worst of 2 client frame"), "{}", phase[0]);
    }
}

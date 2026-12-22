// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Logging setup shared by the binary and tools.
//!
//! The game also feeds its debug console from `tracing`
//! (`docs/specs/debug-console.md` §13, decision 4 of §18): a second layer
//! with its own filter sends INFO and above (DEBUG/TRACE of Abyssal's own
//! crates while verbose logging is on) into a bounded channel that the
//! client thread drains.

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};

use tracing::level_filters::LevelFilter;
use tracing::{Level, Metadata, Subscriber};
use tracing_subscriber::layer::{Context, Filter, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, registry::LookupSpan};

/// Installs the global `tracing` subscriber that writes to stderr.
///
/// `RUST_LOG` overrides `default_filter` (e.g. `"info"` or `"abyssal_content=debug"`).
/// Calling it twice is harmless: the second call is ignored.
pub fn init(default_filter: &str) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));
    // An error here only means a subscriber is already installed (e.g. in tests).
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}

/// Records kept in the console channel before new ones are dropped (the
/// launcher never drains it).
pub const CONSOLE_CHANNEL: usize = 4096;

/// One log event for the debug console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleRecord {
    /// Event level.
    pub level: Level,
    /// The message and its other fields (`key=value`).
    pub text: String,
}

/// The receiving end of the console layer.
#[derive(Debug)]
pub struct ConsoleLog {
    /// Events in creation order (per thread).
    pub records: Receiver<ConsoleRecord>,
    /// Shared with the layer: DEBUG/TRACE of Abyssal's crates pass while
    /// set (`verboselogging`).
    pub verbose: Arc<AtomicBool>,
}

/// Installs stderr logging (as [`init`]) plus the console layer. `None`
/// when a subscriber was already installed.
pub fn init_with_console(default_filter: &str) -> Option<ConsoleLog> {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));
    let wanted = filter.max_level_hint().unwrap_or(LevelFilter::TRACE);
    let (tx, rx) = std::sync::mpsc::sync_channel(CONSOLE_CHANNEL);
    let verbose = Arc::new(AtomicBool::new(false));
    let stderr = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_filter(filter);
    let console = ConsoleLayer { tx }.with_filter(ConsoleFilter {
        verbose: Arc::clone(&verbose),
    });
    tracing_subscriber::registry()
        .with(stderr)
        .with(console)
        .with(crate::hitch::layer())
        .with(profiler())
        .try_init()
        .ok()?;
    // The console may ask for the details of our own crates, which speak
    // `tracing`. The `log` records of others (the graphics library writes
    // thousands of trace lines per frame) stop at what is shown at all.
    log::set_max_level(match wanted {
        LevelFilter::TRACE => log::LevelFilter::Trace,
        LevelFilter::DEBUG => log::LevelFilter::Debug,
        _ => log::LevelFilter::Info,
    });
    Some(ConsoleLog {
        records: rx,
        verbose,
    })
}

/// The Tracy profiler layer with the `tracy` feature: every `tracing` span
/// (the engine's per-stage spans) becomes a Tracy zone. Without the feature
/// it is an empty layer.
#[cfg(feature = "tracy")]
fn profiler() -> Option<tracing_tracy::TracyLayer> {
    Some(tracing_tracy::TracyLayer::default())
}

#[cfg(not(feature = "tracy"))]
fn profiler() -> Option<tracing_subscriber::layer::Identity> {
    None
}

/// Is a target one of Abyssal's crates?
fn own_target(target: &str) -> bool {
    target.starts_with("abyssal")
}

/// The console layer's filter: INFO and above always, DEBUG/TRACE of
/// Abyssal's crates while verbose.
struct ConsoleFilter {
    verbose: Arc<AtomicBool>,
}

/// Targets kept out of the console feed (stderr still gets them): the
/// PulseAudio client logs "Reactor error: Client disconnected" at ERROR
/// every time an audio device list or stream is dropped, which would pop
/// the console open over the settings and on every exit.
fn console_muted(target: &str) -> bool {
    target.starts_with("pulseaudio")
}

impl ConsoleFilter {
    fn passes(&self, meta: &Metadata<'_>) -> bool {
        if console_muted(meta.target()) {
            return false;
        }
        *meta.level() <= Level::INFO
            || (own_target(meta.target()) && self.verbose.load(Ordering::Relaxed))
    }
}

impl<S> Filter<S> for ConsoleFilter {
    fn enabled(&self, meta: &Metadata<'_>, _cx: &Context<'_, S>) -> bool {
        self.passes(meta)
    }

    fn callsite_enabled(&self, meta: &'static Metadata<'static>) -> tracing::subscriber::Interest {
        use tracing::subscriber::Interest;
        if console_muted(meta.target()) {
            Interest::never()
        } else if *meta.level() <= Level::INFO {
            Interest::always()
        } else if own_target(meta.target()) {
            // Depends on the verbose flag at the time of the event.
            Interest::sometimes()
        } else {
            Interest::never()
        }
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::TRACE)
    }
}

struct ConsoleLayer {
    tx: SyncSender<ConsoleRecord>,
}

/// Collects an event's message first, then its other fields.
#[derive(Default)]
struct Fields {
    message: String,
    rest: String,
}

impl tracing::field::Visit for Fields {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            let _ = write!(self.rest, " {}={value}", field.name());
        }
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.rest, " {}={value:?}", field.name());
        }
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for ConsoleLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _cx: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        let mut text = fields.message;
        text.push_str(&fields.rest);
        let record = ConsoleRecord {
            level: *event.metadata().level(),
            text,
        };
        // A full channel (nobody drains it) drops the record.
        let _: Result<(), TrySendError<_>> = self.tx.try_send(record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_layer_collects_messages_and_honours_verbose() {
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        let verbose = Arc::new(AtomicBool::new(false));
        let subscriber =
            tracing_subscriber::registry().with(ConsoleLayer { tx }.with_filter(ConsoleFilter {
                verbose: Arc::clone(&verbose),
            }));
        tracing::subscriber::with_default(subscriber, || {
            tracing::error!(target: "abyssal_test", "broken {}", 1);
            tracing::debug!(target: "abyssal_test", "hidden");
            verbose.store(true, Ordering::Relaxed);
            tracing::debug!(target: "abyssal_test", count = 3, "shown");
            tracing::debug!(target: "wgpu_core", "never");
        });
        let got: Vec<ConsoleRecord> = rx.try_iter().collect();
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].level, Level::ERROR);
        assert_eq!(got[0].text, "broken 1");
        assert_eq!(got[1].text, "shown count=3");
    }
}

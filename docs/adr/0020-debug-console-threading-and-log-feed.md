# ADR 0020: Debug console threading and its `tracing` feed

Status: accepted (2026-12-20, implementation of `docs/specs/debug-console.md`)

## Context

`debug-console.md` §13 asks for an ADR on where console commands run and how Abyssal's own
log reaches the console. The original runs commands on its main thread, inside the frame that
also updates the world. Abyssal's simulation runs on the client thread (the submarine view
owns its `Simulation` there; ADR 0005, ADR 0013), and Abyssal reports problems through
`tracing` from any thread.

## Decision

- The console lives on the **client thread** of each screen (menu client, submarine view),
  next to the GUI it draws with. Its core (`abyssal-ui::console::ConsoleCore`) only parses,
  gates and dispatches: executing a line returns `Invocation`s; the screen that owns the
  world applies them in its frame, before the simulation ticks, and prints the results back
  into the console. No command touches the world from another thread.
- `tracing` reaches the console through a second subscriber layer with its own filter
  (`abyssal-core::logging::init_with_console`): INFO and above always, DEBUG/TRACE of
  Abyssal's crates only while `verboselogging` is on (a shared atomic flag). Records go into
  a bounded channel (4096; full = dropped) that the client thread drains each frame. stderr
  logging keeps its `RUST_LOG` filter.
- Records logged while content loads are added inside an error catcher, so loading errors do
  not leave the console open (§6.6).

## Consequences

- When the simulation moves to its own thread, `Invocation`s become messages to it and the
  replies come back over a channel; the console core does not change.
- Completion lists are built on demand from the screen's own data (items, characters).
- The launcher and tools log to stderr only (no console channel).

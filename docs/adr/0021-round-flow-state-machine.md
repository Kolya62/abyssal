# ADR 0021: Round-flow state machine and background round builds

Status: accepted (2026-12-21, needed by `docs/specs/round-flow.md` §22 before code); the three
"Decisions for the user" at the end are open.

## Context

`docs/specs/round-flow.md` fixes the order of a single-player campaign session: the
session is created or loaded (§2, §3), the initial level loads behind the loading screen
(§4, §5), the round runs (§7), a level transition ends it (§8, §9) and the next round
starts in the background while the summary screen is up (§11). There are also game over
and reload (§13), the pause-menu exits (§14) and the campaign end (§15). §22 of the spec
asks for an ADR on two points before any code is written:

1. the state machine: who owns it, its states and transitions, how single player,
   multiplayer host and client, the test mode and the sub editor's Test entry fit in;
2. building the next round (level generation, outposts, submarine loading, content
   preparation) without blocking the main thread or the simulation, with results that do
   not depend on thread timing (`AGENTS.md` §4), and how the finished round reaches the
   simulation.

What the original does (from the specs, not from code): the initial level is built in
one coroutine step, so its loading screen freezes (`loading-screen.md` §2.3). The next
round after a transition runs on a worker task, with the shared random generators bound
to that task (round-flow §11 step 2, §20). An exception there is rethrown and crashes the
game. §25 of the spec changes that: Abyssal shows an error, returns to the main menu and
keeps the round-end save (decided 2026-12-21).

What Abyssal has today:

- `ARCHITECTURE.md` §3: the main thread only pumps window events, the simulation owns the
  ECS `World`, the renderer reads snapshots and heavy work runs on the `rayon` pool. In
  practice the `Simulation` runs inside the client thread's loop (ADR 0005), and the
  debug console already relies on that (ADR 0020).
- Two separate client programs, picked at startup: the menu (`crates/abyssal/src/play/
  client.rs`) and the test view (`crates/abyssal/src/view/viewer.rs`, `abyssal play
  --sub`), which owns its `Simulation` directly. The New Game and Load Game panels end
  with "not implemented" (`campaign-setup.md` §7.2 step 4, `save-list.md` §3.12).
- The save reader and writer exist (`abyssal-formats::save`, `save-format.md` §12.11) but
  nothing saves yet. Outpost generation exists; level generation and the campaign map are
  being written. There is no game session or campaign model, and there is no
  `abyssal-world` crate yet.
- The startup loading screen loads content on a separate `loader` thread and gets
  progress over a channel (`play/loading.rs`). `LoadingScreen::open_for_round` already
  exists for in-game loads (`abyssal-ui/src/screens/loading.rs`).

Constraints: entity ids, the synced random stream and content order must match the
original exactly (`ARCHITECTURE.md` §8.3). Save points must match `save-format.md` §8.1
and §12.10. Mod code runs only in the scripting stage on the simulation thread (§7.4).
`abyssal-sim`, `abyssal-ai` and `abyssal-world` never depend on render, audio or UI (§4).
Multiplayer comes later (§12, phase 6).

## Decision

### 1. Two layers and the threads that own them

- **The round flow** (`RoundFlow`, in `abyssal-world`) owns the game session and the
  live `Simulation`, and makes every decision the spec gives to the session or the game
  mode: transitions, prompts and their answers, save points, game over. It runs on the
  thread that owns the live `Simulation`, which is the simulation thread of
  `ARCHITECTURE.md` §3. Until the simulation gets its own thread, that is the client
  thread (ADR 0005), as for the console (ADR 0020). It never runs on the main or render
  thread.
- The flow's interface is the same on either thread: **commands** come in (player
  choices, entry points, later network messages), and **events** (ordered, one-shot:
  message boxes, centred messages, music overrides, sounds) and a **snapshot** (latest
  wins: current state, saving indicator, end-round button label, summary data) go out.
  While the flow runs on the client thread these are plain function calls and return
  values. After the thread split they become a command channel, an event channel and the
  triple buffer. The flow itself does not change.
- **Client screens** (`crates/abyssal/src/play/flow.rs` and `abyssal-ui::screens`) pick
  the screen to show from the snapshot: main menu, loading screen, game, summary screen,
  campaign end screen, and later the server lobby and the sub editor. They show the
  prompts that events ask for and send the player's answers back as commands. They hold
  no session state.
- The menu client and the test view become two screens of **one** client program
  driven by the flow. Starting a game no longer means choosing a program at startup.

### 2. States

```
MainMenu ─► PreparingSession ─► LoadingRound ─► Running ─► Transition ─► Summary ─► Running …
   │                                ▲            │   │          │
   └──────── StartTest ─────────────┘            │   │          └─ kind end ─► CampaignEnd ─► LoadingRound
                                                 │   ├─► GameOver ─► MainMenu, or PreparingSession (reload)
                                                 │   └─► PreparingSession (pause-menu Retry)
                                                 └─► Leaving (save and quit) ─► MainMenu
any building state ── error or panic (§25) ──► MainMenu
```

| State | What happens | Spec | World ticks? | Client screen |
|---|---|---|---|---|
| `MainMenu` | no session, no world | §1, §13.1 Quit, §14.3 | no | main menu |
| `PreparingSession { entry }` | a build job creates the session: new campaign (§2 steps 1–3), loaded save (§3), reload (§13.2); then §4 step 1 | §2, §3, §4, §13.2 | no | the screen that asked for it; its input is ignored (decision 3 below) |
| `LoadingRound { mode }` | the same job continues with the round start §5 on a staging world, then the flow installs it | §4 step 2, §5, `loading-screen.md` §2.3 | no | loading screen (waits for a key in the campaign; test: see §8) |
| `Running { mode }` | the round runs; pausing (§7.1) only stops ticks, it is not a state; prompts and the end-round button (§7.6) are commands and events within this state | §5.2 step 13, §6, §7 | yes, unless paused | game |
| `GameOver` | the crew-dead timer ran out: round ended with kind *none*, nothing saved, game-over summary | §7.8, §13.1 | yes, without the game-mode update | game with the game-over summary |
| `Transition { kind, phase }` | the level-transition coroutine: end the round (§9, §9.1, summary data), map effects, world steps, fade, round-end save | §8, §9, §10 | no (paused), the coroutine steps at 60 Hz | game under the fade |
| `Summary` | a build job runs the next round start (§5); the old world was moved into the job | §11 | no world | summary screen |
| `CampaignEnd` | the end slideshow and credits run on the client; their finish action starts the reset map's initial level | §15 | no | campaign end screen |
| `Leaving { then }` | a save is being written; the flow goes to `MainMenu` (or exits) when it is done | §14.1, §14.3 | no | game with the saving indicator |

`mode` is `Campaign` or `Test`. Exiting the application is possible from every state
(§4 of this ADR, cancellation). The multiplayer states are hooks only (§9 of this ADR).

Transitions, with the commands that trigger them:

| From | Trigger | Action | To |
|---|---|---|---|
| `MainMenu` | `NewCampaign(setup)` (New Game Start, `campaign-setup.md` §7.2 step 4) | start a preparation job | `PreparingSession` |
| `MainMenu` | `LoadSave { load, save }` (`save-list.md` §3.12) | start a preparation job | `PreparingSession` |
| `MainMenu` | `StartTest(setup)` (§8) | start a test build job | `LoadingRound { Test }` |
| `PreparingSession` | job milestone `SessionReady` | event "open loading screen" (§4 step 2) | `LoadingRound { Campaign }` |
| `PreparingSession` | job error before `SessionReady` | console error, as in the original (§2 step 1, save-list §3.12) | `MainMenu` |
| `LoadingRound` | job result `Ready` | install (§5 of this ADR); the loading screen may go to 100 % | same, until `RoundShown` |
| `LoadingRound` | `RoundShown` (the loading screen closed, §6.2 can start) | ticking starts at the next tick | `Running` |
| `Running` | the trigger rules of §7.3 step 6, or "end the round now" (§7.6) | "load a new level" (§7.5) | `Transition` |
| `Running` | the crew-dead timer runs out (§7.8) | §13.1 steps 1–3 | `GameOver` |
| `Running` / `GameOver` | `Reload` (pause-menu Retry §14.2, summary `LoadGameButton` §13.1) | wait for pending writes; preparation job from the load path | `PreparingSession` |
| `Running` | `SaveAndQuit` (§14.1; refused unless still allowed) | capture the save, start writing | `Leaving { MainMenu }` |
| `Running` / `GameOver` | `Quit` (§14.3, summary `QuitButton`) | drop the session and world off the owner thread | `MainMenu` (after pending writes) |
| `Transition` | kind ≠ *end*, coroutine finished (§8 step 11e) | start the next round job with the old world and session | `Summary` |
| `Transition` | kind *end* (§8 step 8) | §15 steps 1–6, including the campaign-end save | `CampaignEnd` |
| `Summary` | job result `Ready`, then `RoundShown` | §11 step 3; the summary stays open over the running round | `Running` |
| `CampaignEnd` | `CampaignEndFinished` (credits done, §15) | "campaign reset", round start job for the initial level (§4) | `LoadingRound { Campaign }` |
| `Leaving` | the save writer is done | — | `MainMenu` |
| any building state | job `Failed` or panic | §6 of this ADR (§25) | `MainMenu` |

### 3. Who owns the session and the world

- `GameSession` holds the load and save paths, the campaign (map, wallet, factions,
  metadata), the crew manager, the event manager state, the current and owned submarine
  documents, the random streams (round-flow §20, `random.md` §3.1) and the round summary
  record. It is owned by **exactly one** party at a time:
  1. the flow, between rounds;
  2. the live `World`, as an ECS resource, while a round runs, so that the session
     systems in `TickSet::Session` (ADR 0011, ADR 0013) can reach it; the flow takes it
     back out at round end;
  3. a build job, while that job runs.
  Ownership passes by move. Nothing is shared and there is no `Mutex`.
- The **live** world is owned by the simulation thread, as `ARCHITECTURE.md` §3 says.
  The next round is built in a **staging** `Simulation` that the build job creates,
  fills and changes alone, and then hands over by move. The job never sees the live
  world. `ARCHITECTURE.md` §3 is updated with this exception.
- The old round's `Simulation` is moved into the next round's job. The job drops it
  first, which is the spec's "unload every loaded submarine" (§5.1 step 3), so a large
  drop never stalls the owner thread. Quitting to the main menu also drops the session
  and the world on a worker.
- The staging world starts from an empty id space, which is what §5.1 step 3 leaves.
  The entity-id parity test of a round start checks this.

### 4. Background builds

**Jobs.** Each job is one ordered procedure taken from the spec:

- `PrepareSession`: new campaign (§2 steps 1–3: copy the sub, create the session,
  generate the map, set up the crew), loaded save (§3, with `save-format.md` §7 steps
  1–5), or reload (§13.2). It ends with §4 step 1 (level data and mirror flag) and the
  milestone `SessionReady`, then continues as `StartRound` on the same thread. This keeps
  the original's order: the loading screen opens only after map generation (§21 item 2).
- `StartRound`: the whole round start of §5 (§5.1, §5.2 including §5.4 and §5.3, §5.5)
  on the staging world. The steps that only present something (the docking-refusal box
  of §5.2 step 3, mission start messages, centred messages, the item-relocated box, the
  diving-suit warning and its delay, the new summary record) are recorded as ordered
  events in the result, not shown from the job.
- `StartTest`: the test-mode round start (`character-info.md` §10), plus Abyssal's
  development options (§8).

**Thread.** A job runs on its own named thread (`round-build`), at most one at a time,
like the startup `loader` thread. Work inside it that the specs allow to run in parallel
(level generation stages, outpost module placement, sprite and sound lookups) uses the
shared `rayon` pool and merges results in list order, as everywhere else. A dedicated
thread keeps a long sequential procedure from blocking a pool worker, gives a join handle
for cancellation and names the work in profiles.

**Inputs and determinism.** A job gets only owned values, taken at a defined step of the
spec: the session (with its random streams), the old `Simulation`, the level data and
mirror flag, the round seed (multiplayer, taken before the job starts), and read-only
`Arc`s of the content registries. The rules:

1. The job shares no mutable state with any other thread. It talks to the owner only
   through its result channel and the milestone atomic.
2. The job never reads the clock or anything else that depends on timing. The one
   exception is the save time that the on-load save writes, which the original also
   takes from the clock.
3. The synced and client-only streams move with the session. While the job owns the
   session, it is the only one that can draw from them. This replaces the original's
   "bind the generators to the worker" (§20). Abyssal's version of `random.md` §3.2
   therefore reads "only the thread that owns the session" (follow-up for that spec).
4. Parallel stages inside the job merge in a fixed order (`ARCHITECTURE.md` §7.2, §8.2).
5. Commands that arrive while a job runs are queued by the flow. None of them changes the
   job's inputs. The few that matter (quit, exit) cancel it.

So the result is a function of the inputs alone. A determinism test (§Consequences)
checks this.

**Result and hand-over.** The job sends a `BuildResult` over a `crossbeam-channel`:

- `Ready(Box<BuiltRound>)`: the session, the staging `Simulation`, the ordered
  presentation events, an `Arc<RoundStatic>` (submarines, level geometry and the prefab
  handles the client needs to build its scene and prefetch textures and sounds), and the
  deferred hook calls (below);
- `Failed(BuildError)`;
- `Cancelled`.

The owner polls the channel at the start of each update, before any tick, and installs a
`Ready` result between two ticks (§5 of this ADR).

**Progress.** The job publishes its stage (`BuildStage`: unloading, missions, submarine,
level, outposts, mode start, crew, NPCs, supplies, done) in an atomic. The stage is used
for `tracing` spans, logs and the dedicated server's console. It is **not** shown as a
percentage: in-game loads show no percentage and no progress bar (`loading-screen.md`
§3.2). The existing loading screen is opened with `open_for_round` (state −1, new tip
and background) and set to 100 when the flow reports the round installed and the
client's scene is ready (`loading-screen.md` §2.3 step 4). Then the close rule (§2.4)
applies. The summary screen's dots depend only on time (§11 step 1). No new progress UI
is added.

**Cancellation.** A `CancelToken` (`Arc<AtomicBool>`) is checked between the steps of §5
and between level generation stages. It is set when the application exits (window closed:
the `closing` flag that `Running::join` already sets), when the dedicated server shuts
down, and (hook) when a multiplayer client disconnects during a round load. The owner then
joins the job thread; the wait is bounded by one stage. A cancelled job drops everything
it owns. Only a save that was already written stays (the on-load save; writes are atomic,
`save-format.md` §12.9). The player has no cancel action during a load, because the
original offers none.

**Panics.** The job body runs inside `catch_unwind`. A panic becomes
`BuildError::Panicked` and is handled by the §25 rule. This is sound because the job owns
everything it touched, so no shared state can be left half-changed. Errors from content
data are ordinary `BuildError` values (`thiserror`) and never panics (`AGENTS.md` §3).

**Mod hooks inside a build** (phase 7). Hook points that fall inside a job, such as the
"campaign loaded" hooks of §2 and §3, must still run on the simulation thread in the
scripting stage (`ARCHITECTURE.md` §7.4). The job lends the staging world and the session
to the owner thread by move, the owner runs the hook and sends them back, and the job
continues. Without code mods the hooks are empty and nothing is lent. Hooks at the very
end of §5 ("round started", "entered outpost", §5.5 step 7) may instead be deferred to the
install, because nothing follows them.

### 5. Installing the round and starting it

- **Install** (owner thread, between ticks): put the session into the staging world as a
  resource, make the staging `Simulation` the live one, increase the round number (the
  client's `WorldScene.generation` follows it, so the render thread uploads again),
  forward the recorded events to the client in order, and publish the `RoundStatic`.
- **Client preparation**: the client builds the new scene on the `rayon` pool and starts
  texture and sound prefetching. When the round can be drawn, it sends `RoundShown`:
  - after the loading screen has closed (§4: key wait),
  - after it has left the summary screen and selected the game screen (§11 step 3),
  - at once in the test mode.
- **Start**: the flow starts ticking the new round at the first tick boundary after
  `RoundShown`. A dedicated server does not wait for this (§9).
- Difference from the original: there, the round runs as soon as the game screen is
  selected. Abyssal waits until the client can draw it. The player sees no difference and
  the results do not change, because the number of ticks before the player's first input
  depends on timing in both games.
- The initial camera sequence (§6.2) and the event manager's round-start processing wait
  for the loading screen to close. That holds automatically, because nothing ticks before
  `RoundShown`. The flow still keeps a "loading screen closed" flag in the session for
  these systems.

### 6. Errors (the §25 rule)

| Where | What happens |
|---|---|
| A preparation job fails before `SessionReady` (copy failure §2 step 1, load errors §3, save-list §3.12) | As in the original: a console error (`tracing::error!`), no session, and the menu stays as it was. |
| `StartRound` fails or panics: the next round behind the summary (§11), the initial level (§4), a reload, the restart after the campaign end | Go to `MainMenu` and show an error message box with the details (one new Abyssal string in every language, `AGENTS.md` §6). Anything the job held is dropped. The round-end save was written before the job started and stays as it is. A save that is still being written finishes first. Applying this to builds other than §11 is decision 2. |
| `StartTest` fails | `abyssal play --sub`: the process exits with the error, as startup errors do today. Sub editor Test: the error box, then back to the editor. |
| Writing a save fails | A console error and the flow continues (`save-format.md` §8.5). |

### 7. Save points

Saving has two parts:

1. The **capture** runs on the thread that owns the world, because it changes the world
   (`save-format.md` §8.2: items deleted from the world, crew captured, dead crew
   removed). It produces a plain `SaveDocument`.
2. **Encoding, compression, backup and the atomic replace** (`save-format.md` §8.3, §8.4,
   §12.9) run as a background job on a `save-writer` thread, at most one write at a time,
   in order.

| `save-format.md` §8.1 trigger | round-flow | Captured in |
|---|---|---|
| 1. On-load save of a new campaign | §5.4 step 3c (before crew spawn) | the `StartRound` job, which owns the session at that point |
| 2. Round end with success | §8 step 11c, after the world steps and the fade | `Transition`, on the owner thread |
| 3. Campaign end | §15 step 3 | `Transition` → `CampaignEnd`, on the owner thread |
| 4. Save and quit | §14.1 | `Running` → `Leaving`, on the owner thread |

Rules:

- The next round job can start right after the round-end capture, because it never reads
  the file.
- Entering `MainMenu`, reloading (§13.2 reads the load path) and exiting the application
  all wait for the writer.
- No other save points exist. Closing the window during a round does not save
  (`save-format.md` §8.1).
- The saving indicator (§18.2) comes from the snapshot.

### 8. Entry points

| Entry | Command | Notes |
|---|---|---|
| `abyssal play` | — | after the startup loading screen: `MainMenu` |
| New Game panel, Start | `NewCampaign(setup)` | replaces "not implemented" (`campaign-setup.md` §7.2 step 4) |
| Load Game panel | `LoadSave { load, save }` | replaces "not implemented" (`save-list.md` §3.12) |
| `abyssal play --save <file>` | `LoadSave` | round-flow §22 |
| `abyssal play --new-campaign …` (development hook) | `NewCampaign` | round-flow §22 |
| `abyssal play --sub X [--reactor-on, --outpost, --supplies…, --seed, --biome, --dev]` | `StartTest(TestSetup { source: File, return_to: Exit, options })` | The startup loading screen stays open until `RoundShown` and does not wait for a key (`loading-screen.md` §13). The test round has no saves, no summary (§9 step 3e) and no transitions. Escape or closing the window ends the process, as today. The development options are fields of `TestSetup`, and the dev keys stay console invocations applied by the owner (ADR 0020). |
| Sub editor, Test (phase 8) | `StartTest(TestSetup { source: EditorDocument, return_to: SubEditor })` | No loading screen (`loading-screen.md` §1). The editor stays visible and ignores input until `RoundShown`. Ending the test returns to the editor. |
| Tutorials (later) | their own mode on the same machinery | — |

### 9. Network roles (hooks only; multiplayer is phase 6)

The flow has a role: `Local` (single player and test; implemented now), `Server` and
`Client`. The transition table has a role column from the start, so the multiplayer rows
can be added without restructuring.

- **`Server`** (`abyssal server`, `ARCHITECTURE.md` §3 and §12): the same flow on the
  server's simulation thread, with no client screens. The loop is `game-loop.md` §1.7.
  Round builds use the same job mechanism; the round seed is taken from the clock before
  the job starts and is part of its inputs. The server never waits for `RoundShown`.
  Added states: `Lobby` and the multiplayer campaign's round end and save points (their
  own spec).
- **`Client`**: does not decide transitions and never writes campaign saves. It follows
  the server's round-start and round-end messages, which `abyssal-net` turns into flow
  inputs during the network-apply stage (`TickSet::NetworkApply`, ADR 0011). It builds the
  round from the inputs it received with the same job mechanism. The loading screen closes
  by itself, or does not open for a new round in a multiplayer campaign
  (`loading-screen.md` §1). The end-round button sends a request to the server instead of
  "load a new level". Added states: `Lobby` and the client's round loading.
- **Listen host**: the hosting client starts `abyssal server` as a child process and joins
  it as a `Client` (`ARCHITECTURE.md` §12.2). There is no server role inside the client
  process.
- Hook points defined now: `FlowInput::Net(…)` and `FlowEvent::Net(…)` placeholders, and
  the cancel trigger for a client disconnect.

### 10. Where each part lives

| Part | Crate / module |
|---|---|
| `GameSession`, campaign model (§1–§3 data) | `abyssal-world::session` (new crate, created with this work; `ARCHITECTURE.md` §4 already plans it) |
| Round procedures: start (§5), per-tick session systems (§7.2–§7.8, registered in `TickSet::Session`), exits and available transition (§7.4–§7.5), transition (§8), round end (§9, §9.1), campaign end (§15), crew management (§16) | `abyssal-world::round` |
| `RoundFlow`: states, commands, events, snapshot, save-point order, role hooks | `abyssal-world::flow` (`flow::net` for the role hooks) |
| Build jobs, `CancelToken`, `BuildStage`, panic containment | `abyssal-world::flow::build` |
| Save writer job | `abyssal-world::flow::save_writer`; the bytes come from `abyssal-formats::save` |
| Level generation, campaign map, missions, events | `abyssal-world` (`ARCHITECTURE.md` §4) |
| Building a `Simulation` for a round, registering outside systems into `TickSet`s, `Send` for everything the `Simulation` holds, `RoundStatic` extraction | `abyssal-sim` |
| Outpost generation | stays in `abyssal-sim::outpost` and `abyssal-content::outposts` |
| Round summary frame (§12), summary screen (§11), campaign end screen (§15), loading screen (exists), message boxes | `abyssal-ui::screens`: plain data in, actions out; `abyssal-ui` does **not** depend on `abyssal-world` |
| Choosing the screen, turning flow snapshots and events into UI data, preparing the scene, sending commands; the game view (`view/`) becomes the game screen | `crates/abyssal/src/play/flow.rs` |
| Dedicated server loop | `crates/abyssal`, `server` subcommand (phase 6) |

Dependency direction (`ARCHITECTURE.md` §4): `abyssal-world` → `abyssal-sim` (and
`abyssal-ai` once it is split out), `abyssal-content`, `abyssal-formats`, `abyssal-core`.
Nothing in it depends on render, audio or UI. The binary connects the flow to the UI.

## Decisions for the user

1. **`AGENTS.md` §4 wording.** It says "Only the simulation thread mutates the ECS
   `World`". This ADR lets the round builder change a *staging* world that is not live
   yet and is handed over by move, and `ARCHITECTURE.md` §3 now says so. Should
   `AGENTS.md` be reworded to match ("only the thread that owns a `World` mutates it; the
   live world belongs to the simulation thread")? `AGENTS.md` is the user's file, so this
   ADR does not edit it.
   **Decided by the user 2026-12-21: yes**; `AGENTS.md` §4 reworded accordingly.
2. **Error rule for builds other than §11.** §25 decided the rule only for the next round
   behind the summary screen. The spec does not say what the original does on an error
   while loading the initial level, a reload or the restart after the campaign end.
   Proposal: the same rule for all of them (error box, main menu, saves untouched).
   Alternative: first find the original's behaviour (a round-flow.md UNVERIFIED item) and
   reproduce it.
   **Decided 2026-12-21 (coordinator, under the user's standing delegation of non-legal
   design questions): the proposal** — the same rule for every build.
3. **Menu freeze during new-campaign preparation** (§21 item 2). The order is kept: the
   loading screen opens only after map generation. The proposal does not reproduce the
   freeze itself: the menu stays drawn and animated but ignores input until
   `SessionReady`. This is the same kind of difference that `loading-screen.md` §13
   already accepts for in-game loads. Alternative: stop updating the menu during
   preparation.
   **Decided 2026-12-21 (coordinator): the proposal** — the menu keeps animating and
   ignores input until `SessionReady`.

## Addendum (2026-12-21): tutorial mode

`tutorial-runtime.md` §2 and §11.1 need a `Tutorial` entry: `StartTutorial {identifier}` from
the main menu's Tutorials panel builds a session with the `tutorial` preset and runs
`LoadingRound {Tutorial}` → `Running {Tutorial}`; completion, death and quitting follow
`tutorial-runtime.md` §5–§7 (end message with Continue/Restart, return to the main menu).
No other state changes.

## Consequences

- A new crate, `abyssal-world`. No new external dependencies: `crossbeam-channel` and
  `rayon` are already used.
- Everything in a `Simulation` (ECS resources, the physics scene) must be `Send`, because
  staging worlds move between threads. The compiler enforces this.
- `ARCHITECTURE.md` §3 gains the staging-world exception and the round-builder and
  save-writer jobs. §4 lists the session and the round flow under `abyssal-world`.
- Follow-up for `random.md` §3.2 (not edited here): the Abyssal note should say that
  synced draws happen only on the thread that owns the session.
- `loading-screen.md` §13 already accepts a loading screen that keeps animating; nothing
  changes there. `round-flow.md` §22 points to this ADR.
- The two client programs (menu, test view) are merged into one client loop. `play --sub`
  goes through `StartTest` and keeps its options and behaviour.
- When the simulation moves to its own thread, the flow moves with the `Simulation`. Its
  commands, events and snapshot become channels and the triple buffer, as ADR 0020
  already describes for the console.
- Tests:
  - the transition table, with a synchronous fake builder: every command in every state,
    including ignored ones;
  - the §25 path, for an error and for a panic;
  - cancellation on exit, and exit, the main menu and reload waiting for a pending write;
  - the save-point order with a recording writer (round-flow §23.1 item 16);
  - a **determinism test**: one `StartRound` input run inline, then on the build thread
    with a 1-thread pool, then with an N-thread pool and random sleeps injected between
    stages. Entity ids, random stream states and entity positions must be equal.
  - The integration tests of round-flow §23.2 drive `RoundFlow` through its commands.
- Suggested order: create `abyssal-world` with `RoundFlow` and the test entry, and move
  `play --sub` onto it (no new behaviour). Then the campaign session with save and load
  (needs level generation and the campaign map). Then transitions and the summary path.

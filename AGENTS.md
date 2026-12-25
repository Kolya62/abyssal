# AGENTS.md — rules for AI agents working on Abyssal

Abyssal is a Rust reimplementation of the Barotrauma engine. It loads all game
content from the user's own install. Licence: **GPL-3.0-or-later** (with Steamworks, Barotrauma-mods and Abyssal-mods exceptions).

Read these before doing anything:

1. `HANDOFF.md` — current state, what the last session did, what is next.
2. `docs/ARCHITECTURE.md` — the design. Do not contradict it silently: change it
   (with an ADR in `docs/adr/`) when a decision changes.
3. The ledger entries (`ledger/*.toml`) for the subsystem you touch.

---

## 1. Communication

- Talk to the user in **Russian**.
- Everything in the repository is in **English**: code, comments, doc comments,
  commit messages, docs, ledger notes, log messages.
- User-facing strings are never hardcoded; see §6.
- When a decision belongs to the user (scope, priorities, legal questions,
  dependencies with licence impact), ask before acting.

---

## 2. Legal rules (mandatory)

The original game's source is published under a restrictive EULA, not an open
licence. Abyssal is our own implementation that reproduces the original's
behaviour. These rules keep it that way.

### 2.1 Reading the original

- **Allowed**: read the public reference source (`FakeFishGames/Barotrauma`,
  checked out at the pinned tag in `$ABYSSAL_REFERENCE_SRC`, outside this repo)
  to understand behaviour, formulas, data formats and UI layouts. This holds for every
  agent, also while writing or debugging the code (user decision 2026-12-22): look things
  up as often as needed, but never copy (§2.2).
- **Allowed**: read and parse the install's data files (XML, `.sub`, saves,
  textures, sounds) at runtime and while investigating.
- **Allowed, with a reason**: decompile shipped binaries **only to obtain
  information needed for interoperability that is not in the public source**,
  e.g. the Home & Harbor DLC plugin assemblies or differences between the shipped
  build and the public source. Record it in the ledger entry with
  `source = "decompiled"` and the reason. Do not decompile `Barotrauma.dll`
  for things the public source already shows. **Code for such behaviour is written from
  the spec only**: whoever implements it does not look at the binary or its decompiled
  output (§8.1 step 4).
- **Runtime reads of installed binaries** are allowed only as ADR 0018 describes:
  read-only extraction of display strings from the player's own installed assembly,
  selected by stored hashes (never the text itself), with a harmless fallback. ADR 0019
  adds loading the install's .NET runtime (for C# mods) and Valve's Steam API library
  (found by file name; Steam emulators are accepted). Any other runtime use of
  the install's executables needs the user's decision.

### 2.2 Writing our code

- **Never copy** original code, in any amount, including "small" helpers.
- **Never translate line by line** from C# to Rust. Understand the behaviour and write
  an idiomatic Rust design in your own structure (ECS components and systems, not a
  mirror of the original class hierarchy). Reading the reference while you work is fine;
  typing it over in another language is not.
- **Never copy comments, doc comments or identifiers** that exist only in the
  original code. Names that are part of the **data format** (XML element and
  attribute names, content type names, identifiers used in content files) are
  interoperability facts and may be used.
- Third-party libraries inside the reference repo (`Libraries/`: Lidgren,
  Farseer, Concentus, …) have their own licences. Code under MIT/BSD/Zlib may be
  ported closely, with attribution in `THIRD_PARTY_NOTICES.md` and the licence
  noted in the ledger. Code under any other licence (e.g. Ms-PL) is reference only,
  like the game code. Check the actual licence file before relying on this.
- Constants and formulas that the behaviour depends on may be reproduced; note
  where they come from in a short comment (`// Matches original behaviour: <what>`)
  and in the ledger.
- **Spec first, then code** (see §8.1). Every ported behaviour is written down
  in `docs/specs/<subsystem>.md` before any Rust code for it exists.

### 2.3 Files and branding

- **Never commit** any original file or excerpt: XML, `.sub`, textures, sounds,
  fonts, texts/translations, shaders, decompiled output, or the reference source.
  Test fixtures must be written by us from scratch (minimal hand-written XML).
- `.gitignore` excludes `reference/`, `decompiled/`, `game/` and `*.sub`/`*.save`
  outside `crates/*/tests/fixtures/`.
- Do not use the Barotrauma name, logo or art as Abyssal's branding. Saying it is
  "a reimplementation of the Barotrauma engine; requires the original game" is fine.
  Keep the disclaimer in `README.md` and the launcher's About tab.
- Steam emulators are accepted: Abyssal loads the Steam API library from the
  install without checking whether it is Valve's genuine file or an emulator
  replacement. Steam features that require a running Steam client will naturally
  be unavailable with an emulator.
- The licence is `GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception`
  (`LICENSE-EXCEPTIONS.md`). It has three exceptions: the Steamworks SDK; mods made
  for the original game (content packages, C# plugins, Lua scripts); and Abyssal's own
  Rust/WebAssembly mods, including the mod SDK built into them (user decisions
  2026-12-21, ADR 0025). Do not extend them to other proprietary libraries without
  the user's decision.
- New dependencies must have a licence compatible with GPL-3.0-or-later
  (MIT, Apache-2.0, BSD, Zlib, MPL-2.0, LGPL, GPL-3.0…; not GPL-2.0-only).
  Run `cargo deny check licenses` once it is set up. Ask the user before adding
  anything else.

---

## 3. Rust rules

- **Always the newest stable Rust.** `rust-toolchain.toml` uses
  `channel = "stable"` (rustup keeps it current). The workspace `rust-version`
  is raised to the current stable when a newer language or library feature is
  useful; do not keep compatibility with older compilers.
- **Newest stable edition**: currently 2024 (rustc 1.100.1 knows nothing newer).
  When a new edition is stabilized, migrate with `cargo fix --edition` in a
  separate commit.
- Prefer the newest stable std APIs over older crates that only fill gaps in
  std.
- Must pass before handing off: `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- Errors: `thiserror` in library crates, `anyhow` only in the binary and xtask.
  No `unwrap()`/`expect()` on data that comes from the install or mods; such
  data is untrusted. Broken content produces a reported error (handled as in
  §5), never a panic.
- Logging: `tracing`. No `println!` outside CLI output.
- **Avoid `unsafe`.** The workspace denies `unsafe_code`. Use it only where no
  safe alternative exists at all (FFI to .NET in `abyssal-dotnet`, Steamworks,
  a Vulkan feature that wgpu does not expose, via `wgpu-hal`). Prefer a safe crate, even a
  slightly slower one, over writing `unsafe` ourselves. Each exception is a
  small, isolated module with `#[allow(unsafe_code)]`, a `// SAFETY:` comment on
  every block, and tests; mention it in `HANDOFF.md`.
- No global mutable state. No `static mut`. Configuration is passed explicitly
  or through ECS resources.
- **Every source file starts with the licence header** (Rust, C#, shaders,
  Fluent, scripts), in the file's comment syntax:
  ```
  // Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
  // SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception
  ```
  `cargo xtask license-check` (also in CI) fails without it.
- Public items have doc comments. Comments explain *why*, not *what*.
- Respect the crate dependency direction in `docs/ARCHITECTURE.md` §4. In
  particular, `abyssal-sim`, `abyssal-ai` and `abyssal-world` never depend on
  rendering, audio or UI crates.

---

## 4. Multithreading and GPU rules

- The main thread only pumps window events. Never block it.
- Only the thread that owns a `World` mutates it; the live `World` belongs to the
  simulation thread. A round being built in the background owns its own staging
  `World` until it is handed over by move (ADR 0021). Parallelism inside the
  simulation comes from the `bevy_ecs` scheduler and `rayon`, not from ad-hoc
  threads.
- The renderer reads only `RenderSnapshot`s. It never touches the `World`.
- Use channels or the triple buffer between threads. No `Mutex` on hot paths;
  if you need one, justify it in a comment.
- Results must not depend on thread timing: anything that fills registries or
  generates content in parallel merges results in a deterministic order.
- Heavy per-frame visual work (lighting, shadows, LOS, particles, water,
  post-processing) belongs on the GPU. CPU fallbacks are allowed only for debugging.
- Vulkan: validation layers must be clean in debug builds. Every new pass is
  declared in the frame graph; no manual barriers outside it.
- Measure before and after performance changes (`tracing` spans, `cargo xtask bench`)
  and put the numbers in the commit message.

---

## 5. Compatibility rules

- Target game version: **1.15.41.0** (see `HANDOFF.md` if it changes); 1.15.40.0 is played too.
- Content loading must accept everything vanilla and common mods use: lenient
  case-insensitive XML names, `%ModDir%`, `<Override>`, `variantof`/`inherit`, load
  order. On errors the original refuses the **whole** package
  (`docs/specs/content-packages.md` §6). Abyssal reports every error and, by
  default, refuses the package the same way, so behaviour (and multiplayer
  content) matches; a lenient mode may skip only the broken element, and the
  launcher must say that the original would refuse the mod.
- File lookups go through the case-insensitive resolver (`abyssal-platform`).
  Never build paths to content with plain `std::fs` calls.
- Never write into the game install. Original saves are written only through the
  save writer, and only after it passes round-trip tests.
- The UI must look like the original. Prefer reading layouts and styles from data.
  Reproduce code-built layouts from the reference and check them with a
  screenshot parity test.
- Text and numbers never overflow their UI element (user rule, 2026-12-21): no
  label, price, value or name may stick out of its row, frame, button or window,
  or be cut off where the original shows it whole. Long content follows the
  original's rule for that element (truncation with "…", wrapping, a smaller
  font, scrolling). Every screen or widget that shows text gets a layout test
  that asserts its text rectangles lie inside their parents, at least at
  1920×1080 and 1280×720, in English, Russian and German (long words), with long
  values (big prices, long item and character names). Look at a screenshot
  before reporting UI work as done.

### 5.1 Saves (must work both ways)

- Saves made by the original load in Abyssal; saves made by Abyssal load in the
  original. Breaking either direction is a blocking bug.
- Keep unknown XML elements and attributes and write them back unchanged.
- Back up a save before overwriting it.

### 5.2 Multiplayer with original clients

- Abyssal speaks the original's protocol exactly (`docs/ARCHITECTURE.md` §12).
  There is no abyssal-only protocol; never "improve" the wire format.
- Every message serializer needs a byte-parity test before it is marked `parity`.
- Anything that affects entity ids, RNG streams, content order or content hashes
  is compatibility-critical: change it only with a parity test that proves it
  still matches.
- Compatibility is pinned to the target game version. When it changes, update
  everything as `docs/ARCHITECTURE.md` §1.1 describes, and note there what differs.

### 5.3 Physics

- Physics must behave like the original (Farseer 3.5, Box2D 2.x family). Do not
  swap in another engine or solver to "look similar". Parallelism is allowed
  only where it does not change results (independent islands, sorted merges).

### 5.4 Code mods (C# and Lua)

- The compat layer lives in `compat/` (C#, GPL-3.0-or-later, same comment and
  language rules as Rust). It reproduces the public API shape mods compile
  against; member bodies forward to Rust. It must not contain original code.
- Mod code runs only in the scripting stage on the simulation thread.
- A Harmony patch on a method without a hook point is reported to the user,
  never silently ignored.
- Prioritize API coverage by `cargo xtask mod-api-usage`, not by guesswork.
- When a mod for the original game is rewritten in Rust/WASM (folder `mods/`), the
  Steam Workshop page of the first, original mod (not of a copy or continuation) is linked
  in `mods/WORKSHOP_SOURCES.md`, in the same change (user rule, 2026-12-22). The link does
  not permit copying: the original mod's code and files follow §2.2 and §2.3 unless its
  licence allows more.

---

## 6. Localization rules

- Game texts come from the install via `abyssal-l10n`. Never copy them into the repo.
- Our own user-visible strings (launcher, new settings, errors) live in
  `i18n/<lang>/*.ftl`. Add the key to **every** supported language in the same change.
  If you cannot translate it properly, add a machine draft marked with a
  `# review` comment above the message.
- `cargo xtask i18n-check` must pass.
- Supported languages: see `docs/ARCHITECTURE.md` §13.

---

## 7. Testing and parity

- Unit tests use hand-written fixtures only.
- Tests that need the install are `#[ignore]` and read `ABYSSAL_GAME_DIR`.
  Run them with `cargo test --workspace -- --ignored` when the install is available.
- Every ported behaviour gets a parity test (`crates/abyssal-parity`) when the
  behaviour can be observed: data loading, formulas, generation from seeds,
  component simulation, UI screenshots.
- Update the ledger entry status (`todo → studying → implemented → parity`) in
  the same change.

---

## 8. Workflow

- Work in small, coherent steps; each step builds and passes the checks in §3.
- **Sound comes with the feature.** When you implement something that makes a sound
  in the original (an item component, a character action, a machine state, an
  effect, a UI control), implement its sounds in the same change, through the world
  audio of `docs/specs/world-audio.md` (or `audio.md` for UI sounds). Do not leave
  sound as a later hook unless the audio path it needs does not exist yet; then say
  so in the report and in `HANDOFF.md`. Specs list the sounds of what they describe.
- Commit only when the user asks. Commit messages: Conventional Commits
  (`feat(sim): …`, `fix(render): …`), in English.
- Claude is a co-author of the project (`AUTHORS.md`). Every commit an AI agent
  writes ends with a co-author trailer, e.g.
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (use the model that
  actually wrote it).
- Git identity of the project lead is set in the repository config (GitHub
  noreply address). Do not change it and never put a personal email in commits.
- Record significant design decisions as ADRs (`docs/adr/NNNN-title.md`:
  context, decision, consequences).
- Do not leave the repository in a broken state between sessions. If you must
  stop mid-task, describe exactly where in `HANDOFF.md`.

### 8.1 Spec first, then code (mandatory)

No code that reproduces original behaviour is written before its spec.

1. **Spec**: write or extend `docs/specs/<subsystem>.md` from the reference
   source, the install's data and observation of the game:
   - in our own words: rules, inputs, outputs, order, edge cases, error
     handling; no code, no line-by-line pseudocode, no copied comments;
   - a **Sources** list at the top (original file paths, relative to the
     reference repo root) for the ledger;
   - anything not confirmed is marked **UNVERIFIED**, with how to verify it;
   - a short test plan (fixtures, parity checks);
   - **no open questions left behind**: before handing a spec off, settle every
     question that the reference source, the install's data or the runtime's own
     source can answer. Only two kinds may remain: points that need the running
     game (marked **UNVERIFIED** with the exact check), and decisions that belong
     to the user (listed under "Decisions for the user", raised with the user, not
     decided silently).
2. **Code**: implement from the spec. The public reference source may be consulted for
   behaviour (§2.1); what it adds or corrects goes into the spec first. Behaviour
   learned from binaries: from the spec only. Module docs name the spec
   (`//! Rules: docs/specs/<subsystem>.md §N`). Tests cover the spec's rules and
   edge cases.
3. **Changes**: when behaviour turns out different (parity test, new finding),
   fix the spec first, then the code, in the same change.
4. **Split work for binaries (mandatory)**: for behaviour learned from decompiled
   binaries one agent writes the spec, and another, who has not seen the binary or its
   decompiled output, implements it from the spec alone. For the public source the split
   is optional.
5. Behaviour that is purely Abyssal's own (launcher, renderer internals,
   threading) needs an ADR or a section in `docs/ARCHITECTURE.md` instead of a spec.

### End of every session: update `HANDOFF.md`

Before you finish, update `HANDOFF.md`:
- **State**: what works now (with the commands to see it).
- **Done this session**: a short list.
- **In progress**: unfinished work, file paths, what is left.
- **Next steps**: ordered, concrete.
- **Open questions** for the user.
- **Gotchas** discovered (things the next agent would otherwise waste time on).

Keep it short and current: replace stale content instead of appending a diary.
What is finished moves unchanged into `docs/handoff-archive/` (its `README.md` says how) and leaves at
most one line behind; what is still open always stays in `HANDOFF.md`.

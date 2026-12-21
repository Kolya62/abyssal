# Contributing to Abyssal

Thank you for helping. Abyssal reimplements the Barotrauma engine from scratch,
so contributions come with a few rules that ordinary projects do not have. Please
read this file and [`AGENTS.md`](AGENTS.md) before you start: `AGENTS.md` is the
binding rule book for every contributor, human or AI.

Discussion in issues and pull requests is in English or Russian. Everything that
goes into the repository (code, comments, docs, commit messages) is in English.

## 1. Requirements to become a contributor

You can contribute when all of these hold:

1. **You can test against Barotrauma 1.15.40.0** (the target version) installed on
   your machine. Abyssal never ships game files.
2. **You agree to license your contribution** under
   `GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception`
   (see [`LICENSE-EXCEPTIONS.md`](LICENSE-EXCEPTIONS.md)). You certify this with the
   [Developer Certificate of Origin](https://developercertificate.org/): every commit
   carries a `Signed-off-by: Your Name <email>` line (`git commit -s`). Use an
   address you are happy to make public, e.g. your GitHub noreply address.
3. **You follow the legal rules** of `AGENTS.md` §2:
   - never copy the original's code, comments or identifiers that exist only in its
     code, in any amount, and never translate it line by line;
   - never commit original files or excerpts: XML, `.sub`, textures, sounds, fonts,
     texts and translations, shaders, decompiled output, the reference source;
   - behaviour is written down as a spec in `docs/specs/` **before** code is written
     for it (§8.1). The person who reads the reference writes the spec; code is
     written from the spec;
   - decompiling shipped binaries is allowed only for interoperability information
     the public source does not have, recorded in the ledger with the reason.
4. **Your work passes the project checks** (section 4).

AI-assisted contributions are welcome under the same rules. The human who opens the
pull request is responsible for it, reviews every line, and keeps the AI's
co-author trailer (`Co-Authored-By: …`) in the commits it wrote.

New contributors are added to [`AUTHORS.md`](AUTHORS.md) when their first pull
request is merged.

## 2. Finding something to do

- [`HANDOFF.md`](HANDOFF.md) lists the current state, the queue and open issues.
- The ledger (`ledger/*.toml`) shows which parts of the original are `todo`,
  `studying`, `implemented` or at `parity`.
- Specs (`docs/specs/`) marked **UNVERIFIED** need checks in the running original
  game; screenshots and measurements from the original are very welcome.
- Before large work, open an issue or comment on one so work is not duplicated.

## 3. How to work

- **Spec first.** For a new behaviour: write or extend `docs/specs/<subsystem>.md`
  in your own words (rules, order, edge cases, a test plan, a Sources list, no open
  questions left behind), then implement from it. If behaviour turns out different,
  fix the spec first, then the code, in the same change.
- **Small, coherent pull requests.** One subsystem or fix per pull request.
- **Rust rules** (`AGENTS.md` §3): newest stable Rust and edition, no `unsafe`
  (the workspace denies it), `thiserror` in libraries, `tracing` for logs, no
  `unwrap()` on data from the install or mods, doc comments on public items.
- **Licence header** at the top of every source file (Rust, C#, shaders, Fluent,
  scripts):
  ```
  // Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
  // SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception
  ```
- **Texts:** game texts come from the install. Our own user-visible strings live in
  `i18n/<lang>/*.ftl` and are added to **every** language in the same change; mark
  machine drafts with `# review`.
- **Sound comes with the feature** (`AGENTS.md` §8).
- **Tests:** unit tests use hand-written fixtures only. Tests that need the game are
  `#[ignore]` and read `ABYSSAL_GAME_DIR`.
- **Ledger and docs:** update the ledger entry status and notes, the spec's
  implementation-status section, and record design decisions as ADRs in `docs/adr/`.
- **Commits:** [Conventional Commits](https://www.conventionalcommits.org/)
  (`feat(sim): …`, `fix(render): …`), in English, signed off (`-s`).

## 4. Checks before you open a pull request

All of these must pass (CI runs them on Linux and Windows):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask license-check
cargo xtask i18n-check
```

If you touched behaviour that has install tests, also run them with your own copy
of the game:

```bash
ABYSSAL_GAME_DIR=/path/to/Barotrauma cargo test --workspace -- --ignored
```

## 5. Reporting bugs

Use the issue forms. A bug report must say **how to reproduce it**: the exact
command line, the submarine, the steps in order, what you expected and what
happened. Reports that cannot be reproduced are hard to fix and may be closed after
a reminder.

Useful extras: the log (run from a terminal, or `RUST_LOG=debug`), the console log
from the debug console (F3, `dumptofile`), screenshots, and — for "differs from the
original" reports — a screenshot of the original in the same situation.

## 6. What will not be accepted

- Original game files, excerpts of them, or code derived from the original line by
  line.
- Changes that break saves in either direction (`AGENTS.md` §5.1) or change the
  multiplayer wire format (§5.2).
- Dependencies whose licence is not GPL-3.0-or-later compatible.
- Secrets, personal data, or anything that impersonates the original's makers.

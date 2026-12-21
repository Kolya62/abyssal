<!-- Please read CONTRIBUTING.md and AGENTS.md first. Write in English. -->

## What and why

<!-- What does this change do, and why? Link the issue: "Fixes #123". -->

## Spec

<!-- Which spec does this implement or change? e.g. docs/specs/repair.md §8.
     New behaviour needs a spec first (AGENTS.md §8.1). -->

## How it was tested

<!-- Tests added or changed, install tests run (with ABYSSAL_GAME_DIR),
     and how to see it in the game (exact command and steps). -->

## Screenshots

<!-- For visible changes: Abyssal, and the original in the same situation if relevant. -->

## Checklist

- [ ] I tested against Barotrauma version 1.15.40.0.
- [ ] No original code, comments, files or excerpts (XML, `.sub`, textures, sounds, texts, shaders, decompiled output) are included; nothing is translated line by line from the original (AGENTS.md §2).
- [ ] The behaviour is described in `docs/specs/` before/with the code; the spec's implementation-status section is updated.
- [ ] Every new source file has the licence header.
- [ ] New user-visible strings are in `i18n/<lang>/*.ftl` for every language (machine drafts marked `# review`).
- [ ] Sounds of the feature are included (or the missing audio path is noted).
- [ ] Ledger entries are updated (status and notes).
- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo xtask license-check` and `cargo xtask i18n-check` pass.
- [ ] Saves still load in both directions and the multiplayer wire format is unchanged (or this PR is not related).
- [ ] Commits follow Conventional Commits and are signed off (`git commit -s`); AI co-author trailers are kept.

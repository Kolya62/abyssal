# ADR 0018: Reading a few display strings from the installed game assembly at runtime

Status: accepted (decided by the user, 2026-12-20)

## Context

The loading screen (`docs/specs/loading-screen.md` §5.4, decision D1) shows a flickering
"readout" that sometimes picks one of five fixed strings. These strings exist only as
literals in the original's code, not in the install's data files; one of them quotes
another game. AGENTS.md §2 forbids copying any original code or text into the repository,
so the strings cannot be written into Abyssal's sources. The user wants the original
strings on screen.

## Decision

- Abyssal never stores those strings. It stores only a hash of each (UTF-16LE bytes,
  SHA-256), computed once from notes kept outside the repository.
- At runtime Abyssal opens the player's own `Barotrauma.dll` from the configured install,
  read-only, parses just enough of the PE / .NET metadata to reach the user-string heap
  (`#US`), hashes each entry and keeps the entries whose hash matches. Nothing is executed,
  patched or written; the file is not copied.
- If the file is missing, unreadable, from another game version, or no entry matches, the
  readout uses its normal random characters instead (no error dialog; one log line).
- The parser is our own minimal, safe Rust code (no `unsafe`), with unit tests on
  hand-built byte fixtures; no original bytes are committed.

## Consequences

- The screen matches the original for players who own the game, and the repository stays
  free of original text.
- This is the first runtime read of an executable file of the install. It is limited to
  this kind of use: read-only extraction of display strings selected by hash, with a
  harmless fallback. Any other use of the installed binaries at runtime needs a new
  decision of the user.
- A game update that changes the strings makes them fall back to random characters until
  the hashes are refreshed (`cargo xtask version-diff` should report it).

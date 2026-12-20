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
- The hashes (lowercase hex; SHA-256 of the UTF-16LE bytes of a `#US` entry, without its
  length prefix and its trailing flag byte), in the original's list order, each checked to
  occur in the `#US` heap of the 1.15.40.0 `Barotrauma.dll`:
  1. `7c7841fddeb4b784a9179e419c74762b56db8972cbbb28df7438fa003b18f5cb`
  2. `896756a6673d81eea77ea4adfb2317fb738a66f6d86e1a361c82442d76c50c48`
  3. `aca3774f4ddf84860c9ab3e131e1c6f6c2d87dbb0e81fae0974dcd20dba611f6`
  4. `75d97e6f404928175eeb68d8117b1f28454c230c2ecb957d627cb4ecfeec1111`
  5. `aad5e19c2798c3b197058693385a0e76ad858939102f2b02295940441e273d78`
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

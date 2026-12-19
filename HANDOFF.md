# HANDOFF

Read `AGENTS.md` first, then this file, then `docs/ARCHITECTURE.md`.
Update this file at the end of every session (rules in `AGENTS.md` §8).

_Last updated: 2026-12-20 (session 1: setup, architecture, phase 0 done)._

---

## State

**Phase 0 is done.** What works:

```bash
cargo test --workspace                     # unit tests
cargo xtask i18n-check && cargo xtask license-check
ABYSSAL_GAME_DIR="/home/nikolai/Загрузки/Barotrauma.v1.15.40.0/game" \
ABYSSAL_TEST_MODS_DIR=~/src/abyssal-test-mods \
  cargo test -p abyssal-content --test real_install -- --ignored   # 3 install/mod tests
cargo run --release -p abyssal -- check-install \
  --game-dir "/home/nikolai/Загрузки/Barotrauma.v1.15.40.0/game" --mods-dir ~/src/abyssal-test-mods
ABYSSAL_REFERENCE_SRC=~/src/barotrauma-reference cargo xtask ledger sync
```

- `check-install`: finds Vanilla, the Home & Harbor DLC, local/Workshop mods
  and `--mods-dir` folders; loads 1129 files (XML and gzip `.sub`) with 0 errors
  in ~0.45 s on 12 threads; prints each package's hash, `expectedhash` check and
  a verdict ("the original would accept/refuse", with reasons: fatal manifest
  errors, failed files, XML errors, hash mismatch, missing dependencies); reads
  the enabled set and order from `config_player.xml` and prints the merged hash.
- **Package hash verified against a real value**: Workshop mod DynamicEuropa
  (2532991202) → `4134FBBB0423CD3E40BCCA4A8FDFE831` = its `expectedhash`.
- Crates: `abyssal-core`, `abyssal-platform`, `abyssal-xml`, `abyssal-formats`,
  `abyssal-content` (manifests, discovery, `%ModDir%`, parallel loading, hash,
  enabled set, assessment), `abyssal-l10n`, `abyssal` (CLI), `xtask`
  (`i18n-check`, `ledger sync`, `license-check`).
- Specs (spec-first rule, `AGENTS.md` §8.1): `docs/specs/content-packages.md`,
  `content-hash.md`, `xml-reading.md`, `texts.md`.
- Ledger: 1295 file-level entries; hash entries at `parity`.
- Every source file carries the GPL-3.0-or-later header (checked by
  `cargo xtask license-check`, also in CI).
- CI workflow (Linux + Windows) exists but has not run yet (no remote).
- No `unsafe` anywhere.
- Git: local repository (branch `main`), no remote yet. Author identity in the
  repo config: Nikolai / GitHub noreply address of `Kolya62`. Claude is a
  co-author (`AUTHORS.md`, commit trailers).

### Not done in phase 0 (moved to later phases)

- Dependency-based auto-ordering of the mod list (spec §1.4 `order`), file
  group conditionals evaluation, prefab-level overrides/variants (§5).
- Colours, enums, rectangles in `abyssal-xml` (needed by the UI in phase 1).

## Decisions made with the user

| Decision | Value |
|---|---|
| Project name | `abyssal` |
| Licence | GPL-3.0-or-later + Steamworks exception (`COPYING` downloaded from gnu.org); header in every source file |
| Porting model | like the Horizon project (Minecraft in Rust): read the original as a reference, write our own implementation, port ledger, parity tests against the original |
| Decompilation | allowed for interoperability when the info is not in the public source (user is in Sweden; EU Directive 2009/24/EC art. 6). See `AGENTS.md` §2.1 |
| Copying original code / line-by-line translation | forbidden (`AGENTS.md` §2.2) |
| Renderer | Vulkan via `vulkano` (safe wrapper) |
| Main technical goals | multithreading and GPU usage |
| Platforms | Linux (AppImage only) and Windows |
| Mods | content packages, **C# mods** (vanilla `PluginInfo.xml` plugins, Harmony patches) and **Lua mods** (LuaCs API) — via a .NET compat facade (`docs/ARCHITECTURE.md` §7.4) |
| Saves | original saves must work **both ways** (abyssal reads and writes the original format) |
| Multiplayer | must work **with original clients** and original servers, same game version (original protocol: Lidgren UDP + Steam P2P, Steam auth) |
| Physics | as close to the original as possible: own Farseer/Box2D-2.x-style solver, parallel by island |
| Repository | local git for now; will be pushed to a git host later |
| Wine / Proton | available on the user's machine (for running the original in parity tests) |
| Languages | all UI languages of the original (13, `i18n/languages.toml`) |
| UI | same as the original |
| Launcher | yes, with settings (`docs/ARCHITECTURE.md` §14) |
| Repo language | English for code, comments and docs; talk to the user in Russian |
| Rust | always the newest stable toolchain and edition (`channel = "stable"`, edition 2024 today, `rust-version` = current stable) |
| Steamworks | the licence grants an additional permission to combine with the Steamworks SDK (`LICENSE-EXCEPTIONS.md`) |
| `unsafe` | avoid; only where no safe alternative exists, isolated (`AGENTS.md` §3) |
| Spec first | every ported behaviour gets a spec in `docs/specs/` before code (`AGENTS.md` §8.1) |
| Broken mods | refused as a whole like the original by default; a lenient mode may exist |

## Environment

- OS: CachyOS (Arch-based) Linux, shell fish. `rustc 1.100.1`, `cargo` in `/usr/bin`.
- Project folder: `/home/nikolai/Рабочий стол/abyssal` (the path contains Cyrillic
  and a space: always quote it).
- **Game install** (version **1.15.40.0**, Windows build, includes the Home &
  Harbor DLC): `/home/nikolai/Загрузки/Barotrauma.v1.15.40.0/game`.
  Use it as `ABYSSAL_GAME_DIR`.
- Original user data folder (saves, Workshop mods):
  `~/.local/share/Daedalic Entertainment GmbH/Barotrauma/` — contains one save
  and an empty `WorkshopMods/Installed`.
- Test mods (outside the repo, never commit them): `~/src/abyssal-test-mods/`
  — DynamicEuropa (Workshop 2532991202), downloaded with
  `steamcmd +login anonymous +workshop_download_item 602960 <id>` (anonymous
  Workshop downloads work for this game). steamcmd itself is not installed
  system-wide; get it from Valve's CDN when needed.
- Reference source: `~/src/barotrauma-reference` (shallow clone of `master`,
  commit `0ff1b79`, 2026-12-16; its `.csproj` say **1.15.40.0**). The repo has no
  tag for 1.15.40.0 (latest tag v1.12.7.0), so pin by commit. → `ABYSSAL_REFERENCE_SRC`.

## Facts found in the install (1.15.40.0)

- `Content/ContentPackages/Vanilla.xml`: core package, ~45 content file types
  (`Item`, `Character`, `Text`, `UIStyle`, `OutpostModule`, `Submarine`, …).
- `.sub` and `.save` are gzip-compressed (sub = XML, save = archive of files).
- XML files start with a UTF-8 BOM. Boolean attributes appear as `true`, `True`
  and `False`: parsing must be case-insensitive.
- Mod features used by vanilla itself: `variantof=` (26 files), `inherit=`
  (15 files), `<Override>` (21 files).
- Shaders are compiled MonoGame `.xnb` (`Content/Effects`): not usable, we write
  our own.
- UI languages (loaded by Vanilla.xml): English, Russian, German, French, Polish,
  Turkish, Japanese, Korean, Simplified Chinese, Traditional Chinese, Brazilian
  Portuguese, Castilian Spanish, Latin American Spanish. `FinnishVanilla.xml`
  ships but is not referenced. `Data/languageoptions.xml` is the *server*
  language list, not the UI list.
- DLC `DLC/Home & Harbor/filelist.xml` has `checksteamappownership="true"`
  (app id 3714450) and C# plugin assemblies per OS (`PluginInfo.xml`).
- Game Steam app id: 602960.

## Next steps

1. Write ADRs for the open choices marked *(ADR)* in `docs/ARCHITECTURE.md`
   (Vulkan baseline with vulkano, shader language, .NET runtime bundling).
2. Early spikes to de-risk the hard requirements (each: spec first, then a
   small prototype): `.save` archive read/write round trip (the user's save is
   in the original user data folder); Lidgren handshake with an original
   dedicated server under Wine; hosting CoreCLR from Rust; Farseer-style
   physics step parity.
3. Phase 1 (`docs/ARCHITECTURE.md` §18): launcher window (egui on vulkano),
   install detection UI, settings, Fluent strings; Vulkan bootstrap; text
   rendering for all 13 languages. Needs specs first: colours
   (`xml-reading.md` §4.5; XNA colour names), UI styles (`Content/UI/style.xml`).
4. More test mods with `expectedhash` (especially ones with UTF-16 files or
   Lua/C# code) in `~/src/abyssal-test-mods`.

## Open questions for the user

- Git hosting later: GitHub? Public from the start?

## Gotchas

- The original refuses a whole package on any console error while it loads
  (`content-packages.md` §6.3), and duplicate text keys are random variants,
  not overrides (`texts.md` §3).
- `roxmltree::Document::text_pos_at` is O(n) per call; `abyssal-xml` uses its
  own line index instead (was 7.4 s → 0.3 s for loading all content).
- Numbers: `,` is a group separator, `"1,5"` parses as 15 (`xml-reading.md` §4.3).

- The game in `~/Загрузки` is a Windows build; `Barotrauma.exe` and the DLLs will
  not run natively on Linux. The parity probe (`tools/parity-probe`) will need
  the .NET runtime with the managed assemblies, or Wine/Proton.
- Never commit anything from the install or the reference source (`AGENTS.md` §2.3).
- The copy in `~/Загрузки` has `steam_api64.dll.bak` and a `steam_settings`
  folder, i.e. a Steam emulator replaced the Steam library. Content files are
  fine as a data source, but Steam auth, P2P and the DLC ownership check will
  not behave like a genuine install, so multiplayer compatibility tests need a
  genuine Steam install (Steam is installed in `~/.local/share/Steam`).
  abyssal must not rely on or support emulators (`AGENTS.md` §2.3).
- The install ships HarmonyX, MonoMod, Roslyn (Microsoft.CodeAnalysis) and
  ICSharpCode.Decompiler: vanilla supports C# plugins itself. Lua comes from the
  LuaCs Workshop mod, not vanilla.
- Libraries in 1.15.40.0 (from `Barotrauma.deps.json`): Farseer.NetStandard 3.5.0,
  Lidgren.NetStandard 2012.1.7, Concentus 1.1.6 (Opus), Facepunch.Steamworks 2.4.1,
  HarmonyX 2.16.0, MonoGame 3.7.0, NVorbis 0.8.6, System.Data.SQLite.

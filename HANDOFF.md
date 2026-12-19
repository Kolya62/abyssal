# HANDOFF

Read `AGENTS.md` first, then this file, then `docs/ARCHITECTURE.md`.
Update this file at the end of every session (rules in `AGENTS.md` §8).

_Last updated: 2026-12-20 (session 1: project setup and architecture plan)._

---

## State

- **Documents only. No code yet.** Files: `AGENTS.md`, `CLAUDE.md`, `HANDOFF.md`,
  `README.md`, `docs/ARCHITECTURE.md`, `COPYING` (GPL-3.0 text),
  `COPYING.LESSER` (LGPL-3.0 text), `LICENSE-EXCEPTIONS.md` (Steamworks
  exception), `.gitignore`.
- Local git repository (branch `main`), no remote yet. Author identity is set in
  the repo config: Nikolai / GitHub noreply address of `Kolya62`. Claude is a
  co-author (`AUTHORS.md`, commit trailers).
- Nothing builds yet; there is no `Cargo.toml`.

## Decisions made with the user

| Decision | Value |
|---|---|
| Project name | `abyssal` |
| Licence | LGPL-3.0-or-later + Steamworks exception |
| Porting model | like the Horizon project (Minecraft in Rust): read the original as a reference, write our own implementation, port ledger, parity tests against the original |
| Decompilation | allowed for interoperability when the info is not in the public source (user is in Sweden; EU Directive 2009/24/EC art. 6). See `AGENTS.md` §2.1 |
| Copying original code / line-by-line translation | forbidden (`AGENTS.md` §2.2) |
| Renderer | Vulkan |
| Main technical goals | multithreading and GPU usage |
| Platforms | Linux (AppImage only) and Windows |
| Mods | content packages, **C# mods** (vanilla `PluginInfo.xml` plugins, Harmony patches) and **Lua mods** (LuaCs API) — via a .NET compat facade (`docs/ARCHITECTURE.md` §7.4) |
| Saves | original saves must work **both ways** (abyssal reads and writes the original format) |
| Multiplayer | must work **with original clients** and original servers, same game version (original protocol: Lidgren UDP + Steam P2P, Steam auth) |
| Physics | as close to the original as possible: own Farseer/Box2D-2.x-style solver, parallel by island |
| Repository | local git for now; will be pushed to a git host later |
| Wine / Proton | available on the user's machine (for running the original in parity tests) |
| Languages | all languages of the original |
| UI | same as the original |
| Launcher | yes, with settings (`docs/ARCHITECTURE.md` §14) |
| Repo language | English for code, comments and docs; talk to the user in Russian |
| Rust | always the newest stable toolchain and edition (`channel = "stable"`, edition 2024 today, `rust-version` = current stable) |
| Steamworks | the licence grants an additional permission to combine with the Steamworks SDK (`LICENSE-EXCEPTIONS.md`) |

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
- Reference source: **not cloned yet**. Planned location outside the repo, e.g.
  `~/src/barotrauma-reference`, at the tag matching 1.15.40.0 → `ABYSSAL_REFERENCE_SRC`.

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
- Text languages (`Content/Texts`): English, Russian, German, French, Polish,
  Turkish, Japanese, Korean, Simplified Chinese, Traditional Chinese, Brazilian
  Portuguese, Castilian Spanish, Latin American Spanish, Finnish.
- DLC `DLC/Home & Harbor/filelist.xml` has `checksteamappownership="true"`
  (app id 3714450) and C# plugin assemblies per OS (`PluginInfo.xml`).
- Game Steam app id: 602960.

## Next steps

1. Clone the reference source at the tag matching 1.15.40.0, outside the repo.
2. Write ADRs for the open choices marked *(ADR)* in `docs/ARCHITECTURE.md`
   (Vulkan baseline, shader language, .NET runtime bundling).
3. Phase 0 (see `docs/ARCHITECTURE.md` §18):
   - workspace `Cargo.toml`, `rust-toolchain.toml`, shared lints, CI (GitHub Actions,
     Linux + Windows);
   - crates `abyssal-core`, `abyssal-platform` (install discovery,
     case-insensitive resolver), `abyssal-xml`, `abyssal-content` (package
     loading, no typed prefabs yet), `abyssal-l10n` (infotexts);
   - binary `abyssal check-install`: report of packages, mods, languages, counts
     of entries per content type, load errors;
   - `xtask` with `i18n-check` and `ledger sync` stubs.
4. Start `ledger/` from the reference source.
5. Early spikes to de-risk the hard requirements (each a small prototype + spec):
   content hash algorithm, `.save` archive read/write round trip, Lidgren
   handshake with an original dedicated server under Wine, hosting CoreCLR from
   Rust and calling a facade method.

## Open questions for the user

- Git hosting later: GitHub? Public from the start?

## Gotchas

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

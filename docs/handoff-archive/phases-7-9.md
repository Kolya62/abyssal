# Phases 7 to 9: code mods, editors, release

What `HANDOFF.md` said while they were made, unchanged. Newest first.

## 2026-12-26: as the live file had it before the release

1. **Phase 7 (code mods)**: done in code. All tests of the workspace passed on 2026-12-26 (3 729, without those that need the game), clippy too; with
   the game the suites of the mods ran. What is left is in the "Known limits" of `lua-mods.md` and `csharp-mods.md`.
   - **Lua: done as far as the test mods need it** (ADR 0035, `docs/specs/lua-mods.md`, its "Status" says what is missing). Crates `abyssal-lua`,
     `abyssal-modding`; `abyssal-sim/src/sim/scripting.rs`; in the game `view/scripts.rs`, `view/mod_windows.rs`. Seen in the game window (own invisible
     display): the settings windows of Real Sonar and the old Neurotrauma in the pause menu, alone and as a client of our own server, both sides
     running the scripts. Messages between scripts have LuaCs' format (`abyssal-net/src/script_messages.rs`), never tried against a real LuaCs.
     Patches that do nothing yet are reported once by the console.
   - **Rust mods** (ADR 0007, ADR 0036, `mods/README.md`): `abyssal-modding/src/wasm`, interface `wit/abyssal-mod.wit`, `mods/api`, `mods/example`,
     `cargo xtask mod-build`. Mod systems beside the engine's own systems are not built (ARCHITECTURE §7.5).
   - **C# mods** (ADR 0019 with its addendum, ADR 0037, `docs/specs/csharp-mods.md`): crate `abyssal-dotnet` (starts .NET; the only new `unsafe`, in `host.rs`),
     `abyssal-modding/src/csharp`, our assemblies in `compat/`, in the game `view/dotnet.rs`. Neurotrauma CS runs in a round and wounds as it
     should. `cargo xtask compat-build <folder>` (needs a .NET 8 SDK, here in `~/src/dotnet/sdk`; variable `DOTNET`) builds them; the game looks for `compat`
     beside the program or in `ABYSSAL_COMPAT_DIR`, and for the runtime in the install, in `DOTNET_ROOT` and in the system's places.
     `compat/tools/ApiUsage <mod.dll> --against <folder>` says what a mod would miss. Soundproof Walls 2.0 needs the user's decision: it works inside the original's
     sound engine. The spec lists the known limits.
   - **Mods are found** in our folder, the original's own folder and Steam's `workshop/content/602960`, on Windows, Linux, macOS and BSD
     (`abyssal-platform/src/steam.rs`, `install.rs`); on real macOS and BSD nobody has tried it.
   - Test mods are in `~/src/abyssal-test-mods` (user, 2026-12-25: a few popular ones, without subscribing; wanted by name: Real Sonar,
     Neurotrauma, Barotraumatic). Every creature and item of the six with content comes into a round without an error
     (`abyssal-modding/tests/mods_install.rs`). Code from `PackageOrigin::Downloaded` (sent by a server) must never run.
2. **Phase 8 (editors)**, begun 2026-12-26 without asking again (user: "Как закончишь 7 этап сразу к 8 переходи"). The submarine editor edits a document,
   not a simulation (ADR 0038); its phases E0 to E10 are in `docs/specs/sub-editor/README.md` §4. E0 and the core of E1 are done: crate `abyssal-editor`, no window yet.
   Next: E2, the screen (enter and leave from the main menu, load a submarine, camera, grid); `SceneBuilder::add_world` already draws a submarine from the loader's records.
   Then the character editor (`docs/specs/character-editor/`, needs an ADR) and the Workshop browser (`workshop-menu.md`).
   Steam achievements were asked for too and are still open; granting any on the user's account needs their word.
3. **Phase 9 (release)** right after phase 8, without asking (user, 2026-12-26: "Продолжай все без остоновок до 9 этапа включительно"). After it: all documentation brought up to date (user, the same day),
   then commit, push, and the binaries into a GitHub release (user, the same day: "После этапа 9 комит гит, залива бинарников в release"). No commits before that.
4. The user plays: phase 5 and the DLC in the window (list below).

### The submarine editor: what the user reported

- 2026-12-26, "the interface is shifted and sticks out, look at all of it": **fixed.** Rows were squeezed because a list was made smaller after its rows were built (what is in a
  list keeps its *share* of the size, so all heights have to be known first); text boxes of the usual styles are one line high whatever the layout says (`TextArea` in
  `screens/sub_editor/form.rs`); a scroll bar that comes later takes 15 px from every row. `Ui::frame_problems` now finds parts that stick out, controls that lie on each other and texts
  below 0.6 of their size; `editor::tests` uses it for 22 states in English, Russian and German at 1920×1080 and 1280×720, and `the_submarine_is_drawn_behind_the_interface` draws the
  whole picture with the real renderer. The quick painter (`cpu_paint`) loses lines one pixel wide at 1280: look at `editor-whole-*.png` before believing it.

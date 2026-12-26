# Rust/WebAssembly mods

Source code of Rust mods for Abyssal: what a mod is written with (`api`), and an example to start from
(`example`). They work only in Abyssal; the original game ignores them.

## Writing one

1. Copy `mods/example` and change the names in `Cargo.toml`, `abyssal-mod.toml` and `filelist.xml`.
2. Implement the trait `Mod` of `abyssal-mod-api`. What a mod can ask and do is described in
   [`abyssal-mod.wit`](../crates/abyssal-modding/wit/abyssal-mod.wit).
3. Build it (once before: `rustup target add wasm32-unknown-unknown`):

   ```bash
   cargo xtask mod-build mods/example
   ```

4. The folder `mods/example/target/package` is a content package. Copy it into a folder of mods, enable it in
   the launcher and switch its code on there: the code of a mod is off until the player allows it.

```
mods/<mod name>/
├── Cargo.toml          # its own crate, not part of the engine's workspace
├── abyssal-mod.toml    # name, version, version of the interface, module, side, synced
├── filelist.xml        # the content package; it may also list XML content
└── src/
```

## What to know

- During a call the world stands still. What a mod changes is done right after its call, so it sees its own
  changes only in the next one.
- A mod runs in a sandbox: no files but its own, no network but messages between mods, no clock. It is ended when it
  crashes, takes too long or needs too much memory; the console says so.
- `game::spread` shares work among the cores. The parts run in copies of the mod that remember nothing, and their
  changes are done in the order of the things, so the result is the same on every machine.
- Events and methods have the names Lua mods use ([`docs/specs/lua-mods.md`](../docs/specs/lua-mods.md)); Lua and Rust mods can send
  messages to each other.
- How all this works: [ADR 0036](../docs/adr/0036-how-rust-mods-run.md).
- A mod may have any licence (`LICENSE-EXCEPTIONS.md`, "Abyssal mods exception"). Mods kept in this folder follow the
  repository's rules (`AGENTS.md`).
- A rewrite of a mod for the original game links that mod's Steam Workshop page in
  [`WORKSHOP_SOURCES.md`](WORKSHOP_SOURCES.md).

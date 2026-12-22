# Rust/WebAssembly mods

Source code of Abyssal's own Rust mods: examples and the template to start from. Each mod
is a folder of its own here, built to a WebAssembly component.

**Nothing can be loaded yet.** The mod interface (`abyssal:mod`), the SDK crate and the
loader belong to phase 7 (`docs/ARCHITECTURE.md` §18, step 4). Until then this folder only
holds the place.

Planned layout (`docs/adr/0007-rust-mods-webassembly.md`, `docs/ARCHITECTURE.md` §7.5):

```
mods/
└── <mod name>/
    ├── Cargo.toml          # its own crate, not part of the engine's workspace
    ├── abyssal-mod.toml    # name, version, API version, side (server/client/both), synced
    ├── src/
    └── filelist.xml        # only when the mod also ships XML content
```

- To play a mod, its built `.wasm` file and `abyssal-mod.toml` go into a content package
  folder, next to `filelist.xml` and not listed in it: the original game ignores them and
  still loads the package's XML content.
- Mods run in a sandbox and work only in Abyssal.
- A mod may have any licence (`LICENSE-EXCEPTIONS.md`, "Abyssal mods exception"). Mods kept
  in this folder follow the repository's rules (`AGENTS.md`).
- A rewrite of a mod for the original game links that mod's Steam Workshop page in
  [`WORKSHOP_SOURCES.md`](WORKSHOP_SOURCES.md).

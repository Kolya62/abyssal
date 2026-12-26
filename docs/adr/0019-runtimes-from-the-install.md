# ADR 0019: Using the install's .NET runtime and Steam API library

Status: accepted (decided by the user, 2026-12-20)

## Context

Abyssal is a single native executable on Linux and Windows (Rust, static CRT on Windows).
Two features need native components that cannot be compiled into it:

- **C# mods** need a .NET runtime (`abyssal-dotnet`, `compat/`).
- **Steam features** (multiplayer auth, Workshop, DLC ownership) need Valve's Steam API
  library (`steam_api64.dll` on Windows, `libsteam_api.so` on Linux). Valve distributes it
  only as a separate library; it cannot be linked statically.

The original game ships both next to its executable: a self-contained .NET runtime
(`hostfxr`, `hostpolicy`, `coreclr`, `System.Private.CoreLib`, …) and the Steam API library.

## Decision

- Abyssal does not ship a .NET runtime or the Steam API library. At runtime it loads them
  from the player's configured install (through the case-insensitive resolver), read-only,
  from the install's own folder. Nothing is copied, patched or written into the install.
- **Finding the Steam API library: by name.** Abyssal looks in the install's own folder
  for the platform's file name (`steam_api64.dll` on Windows, `libsteam_api.so` on Linux),
  through the case-insensitive resolver. No hash list is kept, so Valve updates of the
  library need no change in Abyssal.
- **A library the player provides** (2026-12-26). The Windows version of the game has no library that Linux can load,
  and it is played on Linux through Proton. If the install has none for the platform, Abyssal looks for the same
  names in the folder `steam` of its own data. It never puts anything there itself.
- **Any Steam API library is loaded.** Abyssal loads whatever file it finds at the
  platform's file name without checking whether it is Valve's genuine library or a
  Steam emulator replacement. Steam features that require a running Steam client
  (multiplayer auth tickets, DLC ownership, Workshop) will naturally be unavailable
  with an emulator; Abyssal does not refuse the load or warn about it. If loading
  fails (missing file, wrong architecture), Steam features are off with one log line
  and a launcher notice.
- **.NET runtime:** C# mods start the install's runtime through its `hostfxr`. If it is
  missing or does not match the platform, for example a Windows install on a Linux host, C#
  mods are disabled with a launcher notice. XML and Lua mods are unaffected. A system-wide
  .NET of the required major version may be used as a fallback.
- Running the original's executables (`Barotrauma.exe`, `DedicatedServer.exe`,
  `createdump.exe`) stays forbidden.

## Addendum (2026-12-26): which runtime is used

Tried in this order, for C# mods only; without one nothing starts .NET:

1. the runtime in the install, when it is one for this system: always so on Windows, and on Linux and macOS with the
   game's own version for them;
2. a folder the player or the packager names (`DOTNET_ROOT`), or one beside Abyssal's program;
3. the system's .NET 8.

A Windows install on Linux (Proton) or a BSD therefore needs 2 or 3. The runtime is under the MIT licence, so the Linux package may
bring one along; that is decided with the packages (phase 9). LuaCs itself is never needed: Abyssal's own layer takes its place.

## Consequences

- One `abyssal` executable per platform; no redistribution of Valve or Microsoft binaries
  by Abyssal.
- The install must match the host platform for C# mods and Steam: Windows build on
  Windows, Linux build on Linux.
- No Authenticode verification or emulator detection is needed; the Steam API library
  is loaded as-is. No hash list is maintained (user decision, 2026-12-20).
- AGENTS.md §2.1 ("Runtime reads of installed binaries") now names this ADR as well.

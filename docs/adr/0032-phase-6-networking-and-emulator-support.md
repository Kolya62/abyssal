# ADR 0032: Phase 6 networking — layering and Steam-emulator support

Status: accepted (user: "Приступай к этапу 6 с поддержкой эмуляторов", "В §12 разреши
эмулятор", 2026-12-24)

## Context

Phase 6 is multiplayer. The requirement (ARCHITECTURE §12) is interoperability: an
Abyssal client plays on an original server, an original client plays on an Abyssal
server, mixed, as long as everyone runs the same game version (1.15.40.0) and content.
Abyssal therefore speaks the original's wire protocol exactly; there is no protocol of
our own.

The user runs the original through a Steam **emulator** (see `LOCAL.md`), not a genuine
Steam client, and there is no second machine with a genuine copy for now. ADR 0019 already
says Abyssal loads whatever Steam API library the install provides, by file name, without a
genuine-Valve or emulator check — but it also assumed Steam-dependent multiplayer features
would simply be "unavailable" with an emulator. For phase 6 we need multiplayer to actually
work on the user's setup, so the networking design must not depend on genuine Steam.

The original's transports (reference `Barotrauma/.../Networking`):

- **Lidgren 2012 UDP** — direct IP / dedicated servers. Needs no Steam at all. A server
  can turn authentication off (`RequireAuthentication`), in which case clients connect
  with no auth ticket.
- **Steam P2P** (`SteamP2PEndpoint`, `SteamNetworkingSockets`/Messages) — friends and
  lobby joins; needs the Steam API. With an emulator, P2P works only between copies of the
  same emulator (typically over LAN).
- **Steam auth** (`Primitives/Auth`): the client creates an auth-session ticket through
  the Steam API and the server validates it through `SteamGameServer`. The bytes are
  whatever the Steam library produces.

## Decision

### Crate layout

- `abyssal-net` — the whole protocol: the bit stream (`ReadBits`/`WriteBits`), message
  types and serializers, the connection/handshake layer, the Lidgren UDP transport,
  client and server sessions, replication, file transfer, voice framing. Depends on
  `abyssal-steam`, `abyssal-world` (and below). No rendering/audio/UI deps.
- `abyssal-steam` — a thin wrapper over the install's Steam library, loaded dynamically
  at runtime **by file name** per ADR 0019 (the flat C API via `libloading`, so no
  build-time link to Valve's SDK and so an emulator's `.so`/`.dll` loads the same way).
  Exposes: auth-ticket create/validate, Steam P2P sockets, game-server registration,
  lobby/server-list queries, Workshop, DLC ownership. Each call returns exactly what the
  loaded library returns. Detailed FFI surface is its own short note when the crate is
  built; this ADR fixes only that it is dynamic and library-agnostic.

### Transports and the emulator stance (amends ARCHITECTURE §12.1)

- The **Lidgren UDP transport is the primary, always-available path** and needs no Steam.
  Direct-IP connect and the Abyssal dedicated server use it. This is what works on the
  user's emulator setup today.
- **Steam auth uses the install's library as-is.** Abyssal creates the client ticket and
  validates it server-side through whatever Steam library is loaded (genuine or emulated),
  and never inspects whether the library is Valve's. Whether a ticket is accepted is up to
  the two libraries: two matching emulators accept each other; a genuine client and an
  emulated server (or vice versa) generally will not. Abyssal **never forges** a ticket for
  genuine Steam and **never turns off a server's own authentication** to get around it.
- A server with `RequireAuthentication` off accepts connections **with no ticket**. This is
  the supported way to play over direct IP without Steam (emulator or not), and the first
  milestone target.
- **Steam P2P transport** is used when the loaded library provides working P2P (genuine
  Steam, or emulator-to-emulator on LAN); otherwise Abyssal falls back to direct IP.
- **Server listing**: the official master server browser needs genuine Steam, so with an
  emulator only direct-IP connections and the emulator's own LAN/lobby discovery are
  offered; the UI says so instead of showing an empty official list.

### Server settings location

Abyssal-hosted servers never write into the install. They read the install's
`serversettings.xml` (and `banlist.txt`, `clientpermissions.xml`) read-only as defaults
(as the Host Server menu already does), and write their own copy under Abyssal's data
folder: `<abyssal-data>/server/serversettings.xml` (+ `banlist.xml`, `clientpermissions.xml`),
with Abyssal-only extras in `<abyssal-data>/server/abyssal-server.toml`. (`<abyssal-data>` =
`~/.local/share/abyssal` on Linux, the platform data dir elsewhere.)

### Order of work and working style

Per the user's phase-6 answers (HANDOFF "Asked before phase 6"):

1. Our client on a server with authentication off (direct IP) first, then our dedicated
   server, then Steam auth/P2P, then the server list.
2. **Short notes with message tables** instead of long specs, as for the DLC
   (`docs/specs/net-*.md`), except where a piece is purely ours (an ADR). Spec-first still
   holds for ported wire behaviour: the note with its Sources list comes before the code.
3. Byte parity: every serializer gets a byte-level test. Recording real traffic between an
   original client and an original server needs the user to run the original (a small relay
   of ours records it); that is set up later and does not block the structural work, which
   is grounded in the reference's own serializers.

### Lidgren licence

The reference's `Libraries/Lidgren.Network` has **no separate LICENSE file, but every
`.cs` file carries the MIT licence header** (Copyright (c) 2010 Michael Lidgren, standard
MIT text). Lidgren.Network is therefore MIT, and close porting of the wire-format helpers
is allowed with attribution. Attribution is recorded in `THIRD_PARTY_NOTICES.md`. This
resolves the open question in AGENTS §2.2 / HANDOFF. The rest of the networking code is our
own design, not a port of the game's C# networking classes (§2.2 unchanged).

## Consequences

- Multiplayer works on the user's emulator setup from the first milestone, over direct IP
  with authentication off, with no genuine Steam and no second machine needed.
- Genuine-Steam features (official server list, cross-play auth with genuine clients, Steam
  P2P with non-emulator peers) remain available on a genuine copy and are not removed; they
  are simply not reachable through an emulator, and the UI states that rather than failing
  silently.
- ADR 0019 stands; this ADR refines its "unavailable with an emulator" note: auth and P2P
  are attempted through the loaded library and work between matching emulators.
- `abyssal-steam` loads the flat Steam C API dynamically; it does not link Valve's SDK at
  build time. The Steamworks licence exception still covers combining with it.
- Abyssal never weakens a server's authentication to bypass Steam; playing without Steam
  requires a server that already has authentication off.

## Amendment (2026-12-25): how Steam is used

`docs/specs/net-steam.md` has the rules; these are the decisions behind them.

- **One thread owns the library.** Its callbacks come on the thread that asks for them, and most of
  what it returns is only good until the next call. Everybody else talks to that thread through
  channels. The library sits behind a trait, so everything above it is tested with a small network in
  memory (`abyssal_steam::fake`, a cargo feature that only tests enable).
- **Steam starts with the multiplayer screens, not with the program**, and not at all while the
  setting "Use Steam in multiplayer" is off: from its start friends see that the player plays, and
  Steam counts the time. A dedicated server uses it only with `--steam`.
- **A hosting player's server is reached both ways**: over Steam's relay and at its UDP port.
- **No code comes from Facepunch.Steamworks**: the reference's copy has no licence file.

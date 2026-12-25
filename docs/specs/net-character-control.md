# Networking — remote (network-controlled) character control

Phase 6 note (ADR 0032, ADR 0033). How a character that is driven by the network — another player's
character on a client, or a client's player character on the server — is updated each tick, as
opposed to a locally-controlled character or an AI. Written spec-first (AGENTS §8.1) before the
`abyssal-sim` control branch that implements it. The wire bodies themselves (`CharacterPositionBody`,
the client input segment) are specified in `net-replication.md` / `net-ingame-framing.md`; this
document is the **behaviour** of applying them.

## Sources

Reference paths relative to the public Barotrauma source root (read, not copied; AGENTS §2.1):

- `BarotraumaShared/SharedSource/Characters/Character.cs` — `IsRemotelyControlled` / `IsRemotePlayer`
  / `IsLocalPlayer`, `AimRefPosition`, `CursorPosition` / `CursorWorldPosition`, `IsKeyDown` /
  `IsKeyHit`, `GetTargetMovement`, `Control`, `SetAttackTarget`, `DoInteractionUpdate`, `Update`.
- `BarotraumaShared/SharedSource/Characters/CharacterNetworking.cs` — `InputNetFlags`,
  `dequeuedInput` / `prevDequeuedInput`, `memInput` / `memState`, `CharacterStateInfo`.
- `BarotraumaClient/ClientSource/Characters/CharacterNetworking.cs` — `UpdateNetInput` (cursor-angle
  send), `ClientReadPosition`, `ReadSpawnData`.
- `BarotraumaServer/ServerSource/Characters/CharacterNetworking.cs` — `UpdateNetInput` (cursor
  decode), `ServerWritePosition`.
- `BarotraumaShared/SharedSource/Characters/Animation/AnimController.cs` — `AimSourceSimPos`.
- `BarotraumaShared/SharedSource/Characters/Animation/HumanoidAnimController.cs` — `AimSourceSimPos`
  shoulder override.
- `BarotraumaShared/SharedSource/Characters/Animation/Ragdoll.cs` — `overrideTargetMovement`,
  `TargetMovement`; `BarotraumaClient/.../Animation/Ragdoll.cs` — `UpdateNetPlayerPositionProjSpecific`.
- `BarotraumaShared/SharedSource/Physics/PhysicsBody.cs` — `CorrectPosition` (snapshot replay).

## 1. Roles

One control path runs for every character; a branch inside decides what is applied:

- **Local** — the recipient's own character; reads real input. Not covered here.
- **Server-remote** — on the server, a connected client's player character. The server is
  **authoritative**: it receives the client's **input** (a direction/action bitfield + an aim angle),
  and **derives** movement and facing from it exactly as for a local character.
- **Client-remote** — on a client, every character that is not the recipient's own (another player,
  and also AI/monsters). The client **applies** the networked action keys and cursor directly, and
  takes position / velocity / rotation / target movement / facing / selection from the received
  state (the original buffers and replays snapshots for interpolation; we apply the latest directly).

A character is network-remote when, on the server, it is a remote player's, and on a client, when it
is not the one the recipient controls.

## 2. Applied vs derived

| field | server-remote | client-remote |
|---|---|---|
| target movement | **derived** from the direction bits (as a local char derives from keys) | **applied** from the received `target_movement` (do not derive from keys) |
| facing (`dir`) | from the `FacingLeft` bit | from the received facing |
| cursor | reconstructed from the aim angle | reconstructed from the aim angle (then smoothed in the original; we set it) |
| crouch | the crouch bit, as a key | the crouch bit, as a key |
| aim/shoot/use/attack | the bits, read as keys, drive item use/fire and aiming | the networked keys, same effect |
| collider pos/vel/rot | from the simulation (authoritative) | **applied** from the received state |
| selection (item/char/secondary/CPR) | from the simulation | applied from the received state |

The consequence for our control step: **the client-remote branch must not re-derive target movement
or facing from keys** (it keeps the networked values); the **server-remote branch runs the normal
control** (it derives from the input bits it dequeued). Both consume the action keys the normal way.

## 3. Input bitfield (`InputNetFlags`) — interop fact

Bit layout carried in the client input and the server's remote-char write (data-format fact, may be
reproduced): `None=0, Left=0x1, Right=0x2, Up=0x4, Down=0x8, FacingLeft=0x10, Run=0x20, Crouch=0x40,
Select=0x80, Use=0x100, Aim=0x200, Attack=0x400, Ragdoll=0x800, Health=0x1000, Grab=0x2000,
Deselect=0x4000, Shoot=0x8000`.

The "crouch-or-reverse" wire bit is **Crouch** for a humanoid and the **reverse-swim** flag for a
fish. The **ragdoll** bit the server sends to clients is not just the ragdoll key — it is
`ragdolled || stun > 0 || dead || incapacitated`, so a stunned/dead remote character arrives with the
ragdoll key held.

## 4. Cursor angle (send and decode)

The wire carries the aim as a `u16` fraction of a full turn, measured from the character's aim
reference point to its cursor, in the character's submarine-local display frame:

```
ref   = aim reference point (see below)      // display px, sub-local
d     = cursor_world_px - ref
angle = atan2(d.y, d.x)                       // radians, (-π, π]
wire  = (u16)(65535 * angle / (2π))           // C# unchecked cast: negative values truncate toward
                                              // zero, then wrap into 0..=65535
```

Decode (both ends): `angle = wire / 65535 * 2π; cursor = ref + (cos angle, sin angle) * 500`.

The **aim reference point** is the collider centre for a non-humanoid, but for a **humanoid** it is
the shoulder: `collider_sim + (sin(-rot), cos(-rot)) * shoulder_height` (converted to display units),
`shoulder_height = collider_height / 2` with small adjustments (+ in water, − when crouching). The
angle must be measured from the shoulder or a humanoid's aim is slightly off.

**UNVERIFIED** (byte parity, confirm against the capture): the exact `f64 → u16` truncate-and-wrap of
a negative angle. Our encoder must reproduce C#'s unchecked conversion exactly.

## 5. Frozen / multiplayer

Single-player clears the "frozen" flag every tick and reads live input. Multiplayer runs the net
input path. A client **freezes** a remote character when no position update has arrived for a delay,
and disables it after a longer delay. On the server, a remote character with no queued input for ~0.5 s
has its dequeued input reset to "none" (keeping the facing bit) so it stops.

**UNVERIFIED** (confirm in the running game): the reference server's net-input method ends with an
unconditional clear of the frozen flag, so in practice a server-remote character is not left frozen by
that path — treat as a quirk, the stop comes from the input reset.

## 6. Our implementation (option B, user decision 2026-12-24)

The user chose the faithful path (not driving remote characters like AI). In `abyssal-sim`:

- A character is marked **network-remote** (a flag the net layer sets). The sim's character control
  (`sim/characters/control.rs`) gains a branch: for a network-remote character on the **applying**
  side (our client), **skip the target-movement and facing derivation** in `player_control` (keep the
  values the net layer wrote with `set_target_movement` / `set_character_dir`), while still consuming
  the action keys and running the animation/interaction. The **server** side maps the received input
  bits to a `MovementInput` + the action keys and runs the normal control, which derives movement —
  no skip.
- The net layer (`abyssal-net`) sets, per received `CharacterPositionBody` for a client-remote char:
  the action keys (`set_character_action_keys`), crouch (via the movement input), facing
  (`set_character_dir`), cursor (`set_character_cursor`, reconstructed from the aim angle), target
  movement (`set_target_movement`), selection (`select_item` / `set_selected_character` /
  `set_secondary_item`), incapacitation, and the collider body (`apply_body_position` through the
  character collider). It flips `CharacterSession.multiplayer` on once, so the frozen behaviour
  matches multiplayer.
- Composing an outgoing `CharacterPositionBody` reads `Simulation::character_net_state` plus the
  collider, converting the cursor to the §4 angle.

In place: `character_net_state` + `character_aim_reference` (read); the apply primitives
(`set_character_dir` / `set_character_action_keys` / `set_secondary_item` / `set_target_movement` /
`set_character_cursor` / `set_character_incapacitated` / `set_cpr` / `select_item` /
`set_selected_character`); the `net_remote` marker + `set_character_net_remote` + the `control.rs`
remote branch (keeps networked movement/facing); `set_multiplayer`. Net side (`ingame.rs`): the
cursor-angle codec (`cursor_angle_to_wire` / `cursor_from_wire`), `route_character_control` (client
apply, incl. cursor), `apply_character_input` (server input-bits → keys, normal control derives),
`compose_character_position` + `compose_server_ingame` (outgoing). Still to add: the **session tick**
tying drain→apply→`sim.tick()`→compose→send over the peer, and a real-character end-to-end test. The
`FacingLeft`-bit facing (server) and the byte-exact cursor wrap vs an original client remain the
flagged follow-ups.

## 7. The own character

**Client.** The own character moves at once. Every tick has an input: the keys, the facing, the angle
of the cursor and the entity in focus. It gets a running number, and the client remembers where the
character was before it. An update carries the newest inputs, at most 60, newest first; they are sent
from the moment the client has a character, for the server lets the character into the round with the
first one.

**Server.** Inputs are queued by number, each is taken once, one per tick. When none has come the
character is frozen; after a while its keys are released. When more than 5 equal ones wait and the
character stands still, they are skipped. A key that acts once ("select", "use" …) is a hit when it
was not held in the input before. Every position of the character carries the number of the last input
the server had come to.

**Correction.** The client compares the server's place with the one it remembers for that number:

- up to 0.01 m: nothing;
- up to 0.5 m: the character is shifted by the difference, and so are the remembered places after it;
- more: it is put where the server has it, and the remembered places are forgotten.

**Another character** is shifted, or put where the server has it when it is more than √10 m off. Such a
place may be in another space: aboard, places are told in the submarine's own space, high above the
level. The place alone says which room that is. The original looks for the room only for a character that
already is in one; Abyssal always does, because a character can appear on a client before the shuttle it
is in has arrived there.

A character the server says nothing about stands still after 2 s and disappears after 3.5 s: it is too
far away to be told.

Which character is the own one is said by a control event, or by the owner number in its spawn record.

## 8. Test plan

- Sim: a network-remote character's `set_target_movement` **survives a tick** (is not zeroed by the
  control step re-deriving from empty keys), whereas a normal controlled character's does not. Facing
  set with `set_character_dir` is likewise kept. (No-install fixture, `tests/characters.rs` /
  `animation.rs` pattern.)
- Net (later): round-trip a `CharacterPositionBody` → apply to a client-remote character → the
  collider, target movement, facing and keys match; cursor angle re-encodes to the same `u16`
  (parity, against the capture where possible).

## Decisions for the user

- Resolved (2026-12-24): remote characters use the faithful remote-control path (option B), not the
  AI-driven shortcut.

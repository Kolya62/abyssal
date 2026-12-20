# Physics body: draw transform, network state and corrections (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the client- and
server-only parts of the game's physics-body wrapper and the shared pieces they rely on:

- how a body's **draw transform** is made from the previous and current transforms and
  the **correction offsets** (client);
- how the correction offsets are created (move to target) and decay each tick;
- the **body state record** the server writes into position updates (fields, bit
  widths, quantization, side effects) and how the client reads, validates and buffers it;
- **when** the server sends body states for items and submarines;
- how **items, submarines and characters** consume the buffered states (thresholds,
  snap vs. glide, coordinate spaces, platform correction);
- body **debug drawing**, as a hook only.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§13 says how).

Related: `physics.md` (units §1.1, body shapes §3.1, submarine body §3.3, coordinate
spaces §6.5, force helpers and the 64 m/s cap §6.6), `game-loop.md` (§1.5 interpolation,
§2 step 3 body smoothing and step 12 previous transforms, §3.3 item update),
`ragdoll.md` (§5 step 4 network position hook, §11 previous transforms and draw
positions, §12.4 placing a ragdoll), `character-rendering.md` §8 (limb draw transform),
`world-rendering.md` (who draws what). The character position **message** itself
(input flags, IDs, health block) belongs to a later character-networking spec; this one
covers only how its states drive the body.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`SV/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `C/Physics/PhysicsBody.cs` (last server state, draw helpers, debug draw, client read)
- `SV/Physics/PhysicsBody.cs` (server write)
- `S/Physics/PhysicsBody.cs` (state record `PosInfo`, previous/target/draw transform,
  offsets, set-transform validation, move to target, per-tick smoothing, draw refresh,
  buffer consumption)
- `S/Networking/NetConfig.cs` (velocity limits, error decay, quantization)
- `S/Networking/Primitives/Message/Message.cs` (bit writer/reader: floats, booleans,
  ranged floats, padding)
- `S/Networking/NetworkMember.cs` (position segment header fields),
  `S/Networking/NetIdUtils.cs` (ID ordering), `S/Networking/ServerSettings.cs` (default
  tick rate)
- `S/Timing.cs` (interpolation factor, rotation interpolation)
- `L/Utils/MathUtils.cs` (angle wrap, shortest angle, near-equality, rounding, validity)
- `SV/Networking/GameServer.cs` (position update queue, envelope, MTU limit),
  `C/Networking/GameClient.cs` (envelope read, sending time)
- `SV/Items/Item.cs` (update interval, per-client interval, delay, write),
  `C/Items/Item.cs` (read, buffer, per-tick correction), `S/Items/Item.cs` (interval
  resets, update call site, buffer clearing)
- `SV/Map/Submarine.cs` (write), `C/Map/Submarine.cs` (read),
  `C/Map/SubmarineBody.cs` (per-tick correction), `S/Map/SubmarineBody.cs` (call site,
  character displacement)
- `C/Characters/Animation/Ragdoll.cs` (remote and controlled character correction, sync,
  platform correction, draw refresh), `S/Characters/Animation/Ragdoll.cs` (space
  conversion of buffered states, call site),
  `C/Characters/CharacterNetworking.cs` (state buffers, ordering; read only for the
  buffer rules), `S/Characters/CharacterStateInfo.cs` (state fields)
- `SV/Characters/CharacterNetworking.cs` (collider velocity clamp on write; only that)
- `S/Screens/GameScreen.cs` (camera uses the correction offset),
  `C/Screens/GameScreen.cs` (frame-start limb draw refresh),
  `C/Map/Lights/LightManager.cs`, `C/Characters/Limb.cs`
  (other draw-refresh call sites)
- `S/Characters/Animation/FishAnimController.cs`, `S/Characters/Animation/AnimController.cs`
  (custom smoothing factor and other move-to-target users; pointers only)

---

## 1. Per-body state

Besides the library body, each game body keeps:

| State | Units | Meaning |
|---|---|---|
| previous position, previous angle | m, rad | transform at the last "store previous" point (`game-loop.md` §2 step 12) or the last set-transform |
| target position, target angle | m, rad, each optional | pending placement for move-to-target (§3.1) |
| position offset | m | draw-only offset of the drawn body from the simulated body |
| rotation offset | rad | the same for the angle |
| custom smoothing factor | optional | overrides the position-offset decay factor (§3.3) |
| draw position, draw angle | px, rad | last computed draw transform, body space (§2) |
| last processed state time | s (server clock) | timestamp of the newest buffered state consumed (§6) |
| last server state (client) | state record | the last state read or assigned; debug drawing only (§9) |
| facing direction | ±1 | horizontal flip for drawing (`Dir`) |

All of these start at zero / empty. The offsets never feed back into the simulation;
the one exception is the camera (§2.4).

## 2. Draw transform (client)

### 2.1 Interpolated refresh

α is the fixed-update accumulator fraction (`game-loop.md` §1.5).

- position (body space, px) = 100 × (lerp(previous position, current position, α) +
  position offset);
- angle = interpolated angle + rotation offset, where the interpolated angle is the
  current angle when previous and current are nearly equal (relative tolerance 0.02;
  absolute 0.02 when either is exactly 0), else previous + shortest(previous, current) ×
  α. `shortest` wraps both angles to [0, 2π) and returns the signed difference in
  (−π, π].
- The world draw position adds the submarine's own interpolated draw position when the
  body belongs to a submarine (`game-loop.md` §1.5).

### 2.2 Non-interpolated refresh

Previous transform := current transform; draw position = 100 × current position; draw
angle = current angle; both offsets := 0. Used (shared code) where an item body is
placed directly and should not glide: an item put into an inventory (body disabled,
placed at its position with angle 0), an item contained in a visible container slot
(placed at the slot each update), a holdable picked up while its body is disabled (after
the hold pose places it), and a holdable that stops being a physics item (its light
moves from "moving" to "static").

### 2.3 When the refresh runs

Draw values are recomputed only when asked; nothing refreshes them per tick. Interpolated
refreshes (client): at frame start for every limb of every character, when a limb, item
body or collider draws, when a light attached to a body is positioned; and (shared) the
collider and every limb after a character is teleported between spaces (`ragdoll.md`
§12.2; the placement already reset the previous transforms, so this yields the new
transform). Non-interpolated refreshes: §2.2. Bodies that are never drawn
keep stale draw values; only the debug overlay and the light code read them.

### 2.4 Use of the offsets outside drawing

- **Camera**: when the controlled character is the view target, the camera target is the
  character's world position **plus** 100 × its collider's position offset, so the view
  follows the smoothed picture rather than the snapped collider.
- "Draw position offset" (draw position − simulated position, px) is read only by the
  character editor (not needed).

### 2.5 Sprite helpers (visual)

Drawing a sprite on a body does nothing when the body is disabled; otherwise it first
refreshes the draw transform (§2.1). Plain sprites: flipped horizontally unless the
facing direction is exactly +1, the horizontal mirror flag toggles that flip, the
vertical mirror flag adds a vertical flip; screen position (x, −y); rotation = −draw
angle. Deformable sprites: depth clamped to [0, 1], flipped when the facing direction is
< 0, rotation = −draw angle. A missing sprite still refreshes the transform. Item
decorative sprites use the body's draw position but the **current**, non-interpolated
angle (`character-rendering.md` §8 notes the same for limbs).

## 3. Correction offsets

### 3.1 Target setters

- Setting a target position that is non-finite or has a component outside ±100 000 m is
  **ignored** (logged; the previous target stays). Otherwise each component is clamped to
  ±10 000 m and stored.
- Setting a non-finite target angle is ignored (logged). Clearing either is always
  allowed.

### 3.2 Move to target

Nothing happens without a target position. With **lerp**:

1. If |target − current position|² < 100 (closer than 10 m): position offset :=
   (current position + position offset) − target, and previous position := target.
   The body jumps, but its drawn position stays where it was drawn and then glides
   (§3.3). Otherwise position offset := 0 (a far jump snaps).
2. If a target angle is set: rotation offset := −shortest(current angle + rotation
   offset, target angle).

Then (with or without lerp) the body is placed at the target, ignoring contacts, with
the target angle or, if none, its current angle; this also resets the previous
transform to the new transform (so in the lerp case the previous position equals the
target, as set in step 1). Both targets are cleared. Placement validation: a position
non-finite or beyond ±10¹⁰ m, or a non-finite angle, is refused (logged) and the body
does not move — but the offsets from steps 1–2 **have already changed** and the targets
are still cleared (derived quirk).

### 3.3 Per-tick decay ("body smoothing")

Runs once per tick per active body, plus character colliders, at `game-loop.md` §2
step 3 (`ragdoll.md` §11: enabled dynamic colliders decay twice). Shared code: it runs
on the server and in single player too.

1. If |position offset|² < 0.01 (offset under 0.1 m): clear the custom factor.
2. Position offset: if |e|² > 100 → 0; else e × f, f = custom factor if set, else
   lerp(0.95, 0.8, clamp(|e|², 0, 1)).
3. Rotation offset r: if r > 2π (positive side only) → 0; else r × lerp(0.95, 0.8,
   min(|r|, 1)).
4. Advance the smooth-rotate suppression counter (`ragdoll.md` §11).

The only custom factor in vanilla code is 0.8, set on every limb when a fish mirrors
itself (`animation.md`); it lasts until the offset drops under 0.1 m.

**Worked example** (position offset, no custom factor): e₀ = 0.5 m (|e|² = 0.25, f =
0.95 − 0.15 × 0.25 = 0.9125) → e₁ = 0.45625 m (|e|² = 0.20816, f = 0.91878) → e₂ =
0.41919 m … the factor creeps toward 0.95 as the offset shrinks, so the tail is slow:
below 0.1 m the factor is ≥ 0.9485 and halving takes ≈ 13–14 ticks. A 1 m offset starts at
f = 0.8 (|e|² = 1). A 12 m offset (|e|² = 144) is dropped at once.

## 4. Body state record

### 4.1 Fields

A **state record** holds: position (m, in the body's own space), optional angle,
linear velocity, optional angular velocity, a timestamp (server time in seconds, 0 when
unused) and a 16-bit ID (0 when unused). Characters extend it (§8.3). Record
operations used by characters:

- **to inside**: position −= submarine position / 100 (world → that sub's local space);
- **to outside**: find the first loaded submarine whose bounding rectangle, placed at its
  hidden position and inflated by 500 px, contains 100 × position; if found, position +=
  its position / 100;
- **translate**: position += Δ; angle += Δθ (stays empty if empty).

### 4.2 Server write (items and submarines)

Written into a per-entity temporary buffer after the entity header (§5.1), at the bit
position the header left:

| # | Field | Encoding | Condition |
|---|---|---|---|
| 1 | position x, y | two 32-bit IEEE floats, raw | always |
| 2 | awake | 1 bit | always |
| 3 | fixed rotation | 1 bit | always |
| 4 | angle | ranged float [0, 2π], 8 bits, of the angle wrapped to [0, 2π) | not fixed rotation |
| 5 | linear velocity x, y | ranged float [−64, 64], 12 bits each | awake |
| 6 | angular velocity | ranged float [−16, 16], 8 bits | awake and not fixed rotation |
| 7 | padding | zero bits to the next byte boundary of the buffer | always |

**Side effects on the server's simulation** (compatibility-relevant): when the body is
awake, writing it (a) marks the game body enabled, (b) clamps each velocity component
to ±64 m/s and (c), unless the rotation is fixed, clamps the angular velocity to ±16
rad/s — on the live body, before encoding. This happens every time the state is written
for any client, so it depends on the send schedule (§5). The values are not otherwise
quantized on the server.

Bit order and float layout follow the message writer: bits are filled least significant
first; a 32-bit float is its IEEE-754 bit pattern written as a 32-bit unsigned integer
(little-endian when byte-aligned).

### 4.3 Ranged float encoding

For range [min, max] and n bits, M = 2ⁿ − 1:

- **write**: u = (v − min) / (max − min); integer = truncate(M × u) toward zero (single
  precision arithmetic). The writer does not clamp: callers must (the angle is wrapped,
  velocities clamped).
- **read**: v = min + (max − min) × integer / M (single precision, multiply before
  divide).

Truncation means a decoded value is never above the true value; the error is in [0,
one step), step = (max − min) / M. The grid does not contain 0 for these symmetric
ranges (M is odd).

### 4.4 Client read

1. Read position (2 floats), awake, fixed rotation.
2. Angle: read if not fixed rotation; else empty.
3. If awake: velocity x, y (12 bits each), then **re-quantize** both (§4.5); if not fixed
   rotation, angular velocity (8 bits), re-quantized. If not awake: velocity = the
   body's **current local velocity at read time**, angular velocity empty.
4. Skip padding.
5. Reject (log once per entity name; no state) if any read value is non-finite.
6. Reject if the body's last processed state time is **later** than this message's
   sending time (an equal time is accepted).
7. Otherwise the record (position, angle, velocity, angular velocity, sending time) is
   stored as the last server state and returned.

The **awake** flag is not applied to the client body (sleep is never synced).
Rejections still consume all bits, so the message stays aligned.

### 4.5 Re-quantization

quantize(v, min, max, n): clamp v to [min, max]; step = (max − min) / (2ⁿ − 1); if |v| <
step + 0.00001 → exactly 0; else round((v − min) / step) × step + min, with **round half
to even**. Applied to the decoded velocity and angular velocity, it snaps the two grid
points nearest zero to exactly 0 and leaves the others on the grid (up to float
rounding). The angle is not re-quantized.

### 4.6 Sizes

| Body | Bits before padding | Bytes |
|---|---|---|
| awake, free rotation | 106 | 14 |
| awake, fixed rotation (submarines, most characters' colliders) | 90 | 12 |
| asleep, free rotation | 74 | 10 |
| asleep, fixed rotation | 66 | 9 |

(Counted from the start of the body block; the actual padding depends on where the
header ended, §5.1.)

### 4.7 Worked examples (single precision)

| Input | Integer | Decoded | After re-quantize |
|---|---|---|---|
| vx = 0 | 2047 | −0.015628815 | 0 |
| vx = 0.02 | 2048 | 0.01563263 | 0 |
| vx = 1.0 | 2079 | 0.98461914 | 0.98461914 |
| vx = −1.0 | 2015 | −1.015873 | ≈ −1.0158691 |
| vx = 10 | 2367 | 9.986816 | 9.986816 |
| vx = 70 (clamped to 64 first) | 4095 | 64 | 64 |
| angle 1.0 | 40 | 0.9855977 | — |
| angle −0.1 (wrapped 6.183185) | 250 | 6.159986 | — |
| angle 7.0 (wrapped 0.7168147) | 29 | 0.7145583 | — |
| ω = 0 | 127 | −0.062745094 | 0 |
| ω = −3 | 103 | −3.0745096 | ≈ −3.0745087 |

Steps: velocity 0.031257633 m/s, angle 0.024639944 rad, angular velocity 0.1254902 rad/s.

## 5. Sending (server)

### 5.1 Envelope

Each in-game update the server sends to a client (default 20 per second: the server
setting tick rate, interval 1000 / rate ms clamped to [1, 500]) carries the server's
current network time (seconds, 32-bit float) near the start; that value is the
**sending time** of every position block in the packet. The client uses it unchanged
(no clock-offset correction).

Position blocks are taken from the client's pending queue, oldest first, after the
other segments of the packet. For each entity: skip and dequeue it if it is not
position-synced, removed, an item whose interval is infinite (§5.2), or spawned more
recently than the client's backlog of unreceived entity events (when the client is
behind); nothing is sent while the client needs a mid-round sync. Otherwise build a
temporary buffer = header (is item, prefab numeric identifier or 0, entity ID; encoding
belongs to the networking spec) + the entity's body block (§4.2 for items and
submarines; characters have their own block). If the packet plus the buffer would exceed
MTU − 100 bytes, stop (the entity stays queued for the next packet). Else write a new
"entity position" segment: pad to a byte, buffer length in bytes (variable-length
unsigned), the buffer bytes, pad; record the send time for this client and entity;
dequeue.

On the client the block is read in place; a length past the end of the message aborts
segment reading; an entity whose kind or prefab does not match the header is ignored
with a warning; unknown IDs are skipped by length.

### 5.2 Items

**Update interval** (per item, server, advanced in the item update for items with an
enabled body, `game-loop.md` §3.3 step 7):

- In an inventory, no body, body disabled or removed → infinite (no updates).
- Else interval += dt, then interval := min(interval, cap) with the cap from the speed
  |v|: > 10 m/s → 0.1 s; > 1 m/s → 0.25 s; > 0.05 m/s → 1 s; else 30 s.
- Reset to 0 when: the item is dropped by a character (server, or the dropping client's
  own prediction), a submarine impact pushes it (`physics.md` §6.3), a client's
  inventory change for it is corrected or refused (when refused for lack of access, the
  item, if it has a body, is also queued at once for that client), or a client fails to
  interact with it (the holdable state is resent too).

**Per-client interval**: infinite if the item's interval is infinite, it has no body or
it is in an inventory. Spectators and dead characters: max(interval, 0.5 s). Otherwise by
the distance from the client's character to the item: > 20 000 px → never; > 10 000 px
→ × 10; > 1 000 px → × 2; else × 1.

**Queueing** (each update for each client): skip items with an infinite interval or a
"delay position updates until" time still in the future (set for a given time by some
item actions). If the last send time for this client is in the future (clock jump) it is
forgotten; else skip unless last send ≤ now − per-client interval. Enqueue once.

**Derived consequence**: after a reset the interval grows at one second per second, so
the condition "time since last send ≥ interval" fails right after the first send until
the cap applies. An item is therefore sent once at once after a reset, then every cap
(× distance factor) seconds: a resting item every 30 s, a slow item every 1 s, a thrown
item every 0.1 s.

### 5.3 Submarines

Every update, every loaded submarine is queued unless it is an outpost, is docked to a
submarine with a smaller entity ID (only the lowest-ID sub of a docked group is sent),
or has no body or a static body. The block is §4.2 for the submarine body (always awake,
fixed rotation: 12 bytes), so each write also clamps the sub's velocity to ±64 m/s per
axis.

### 5.4 Characters (pointer)

Characters use their own block (character-networking spec). Relevant here: it carries
the collider position and velocity as raw 32-bit floats, after clamping the collider's
velocity to ±64 m/s per axis **on the live body** (same side effect as §4.2), and the
collider angle and angular velocity as raw floats when the collider rotation is not
fixed. The controlled client's own character gets ID-based states; other clients get
time-based states.

## 6. Buffering and consumption (client)

- Items and submarines insert each accepted record into their position buffer **sorted
  by timestamp**: before the first record whose timestamp is ≥ the new one (so a record
  with an equal timestamp goes before the existing one). Time-based character states are
  inserted the same way; ID-based ones by wrap-around ID order (`id1` more recent than
  `id2` when id1 > id2 and id1 − id2 ≤ 32767, or id1 < id2 and id2 − id1 > 32767).
- **Consume** (one record per call): drop leading records with a timestamp **earlier**
  than the last processed time; if none is left, return the body's current position,
  velocity, angle and angular velocity unchanged. Otherwise last processed time := the
  first record's timestamp; return its position and velocity, its angle or the current
  angle, its angular velocity or the current one; remove it.

At most one record is consumed per tick per body, so a burst of records is played back
one per tick (derived).

## 7. Items and submarines (client)

### 7.1 Items

Runs in the item update (`game-loop.md` §3.3 step 7), every tick while the item has an
enabled body, on multiplayer clients only:

1. If the item is in an inventory, has no body, its body is disabled, it is removed, or
   it is a projectile stuck in a target: clear the buffer and stop. (The buffer is also
   cleared when the item deactivates; reads for a stuck projectile are discarded.)
2. Mark the item active; if the buffer is non-empty, mark its transform dirty.
3. Consume (§6) → p, v, θ, ω. Set the body's velocity := v and angular velocity := ω
   (no-ops when the buffer was empty).
4. If |p − current|² > 0.0001 or |θ − current angle| > 0.01 (raw difference, no
   wrapping): target := (p, θ), move to target with lerp (§3.2). If additionally
   |p − current|² > 100 (the distance before the move): forget the item's submarine and
   refresh its transform (hull and submarine lookup).
5. If the item's world position is above the level (world y > level height) and it has
   no submarine: search the loaded submarines (local coordinates, no inflation) for
   100 × body position; if found, adopt that sub and refresh the hull.
6. Item rectangle from the body: x = trunc(100 × px − width / 2), y = trunc(100 × py +
   height / 2).

Quirk (derived): the server writes angles wrapped to [0, 2π) but client bodies can hold
any angle, so a state with the "same" angle can still trigger step 4 when the client's
angle is outside [0, 2π); the move then rewrites the angle with a tiny rotation offset.

Reading: an item without a body logs and ignores the block (bits are skipped by the
envelope length).

### 7.2 Submarines

Runs in each submarine's update (`game-loop.md` §2 step 16) after impact handling, only
for non-static submarine bodies, on multiplayer clients; clients then skip the force
part of the sub update (buoyancy, drag, out-of-bounds forces are server-only).

1. Consume (§6) → p, v (angle ignored). Move amount m = 100 × (p − current position) px.
   v := v clamped to length 100.
2. Stop if v is non-finite or |m|² < 0.0001 px². (So the velocity from a state is
   applied only when the position also changed.)
3. Clear the position buffers of all other connected (docked) submarines.
4. Reference sub: the controlled character's submarine, or with no controlled character
   the loaded submarine closest to the camera.
5. For each connected submarine (itself included): velocity := v; if |m| > 100 px (1 m):
   **displace** — set its transform to position + m / 100 with angle 0 (contacts
   updated), then push outside characters out (§7.3); else set the transform ignoring
   contacts, angle 0. Either way the body's previous transform is reset.
6. If the reference sub is among them: camera position += m; camera target += m when it
   is not (0, 0); the controlled character's cursor += m.

The submarine's own previous position (stored at step 12, before this step) is not
reset, so the sub's drawn position glides from the old to the new position over the
rest of the tick (derived; `game-loop.md` §1.5).

### 7.3 Pushing outside characters away from a corrected sub

For each character not in any submarine, for its non-severed limbs in order: if the limb
is inside the sub's bounding rectangle placed at the corrected body position (px), cast
a line from the limb along the move direction (unit vector of m; straight up if m has no
direction) for 100 000 px and take its intersection with the rectangle; place the
character (no lerp, `ragdoll.md` §12.4) at its world position + (intersection − limb
position), in metres, **plus the unit direction in metres** (1 m extra clearance; the
original comments call it "slightly"). Only the first limb found inside counts.

## 8. Characters (client)

### 8.1 Space conversion (shared, multiplayer)

`ragdoll.md` §5 step 4: lowest = min over loaded subs of (hidden y − border height −
128 px), in metres. Each buffered server state is converted: when the character has no
submarine, states above `lowest` go to outside space (§4.1); when the character's hull
belongs to a submarine, states below `lowest` go to that sub's inside space. The
controlled character converts its local history the same way (§8.3).

### 8.2 Other characters (time-based states)

Every ragdoll update for a character the client does not control:

1. Drop ID-based states (timestamp 0).
2. If states remain:
   1. newest = the last state. If the character has not been synced yet: **sync** —
      place the ragdoll at newest's position without lerp, collider velocity := 0, clear
      the local history, last network update ID := newest's ID, mark synced; stop.
   2. Selection, animation (CPR), ignore-platforms flag and target-movement override are
      taken from the **oldest** state (character-networking spec; hooks).
   3. Consume (§6) on the collider → p, v, θ, ω.
   4. If the collider is dynamic: v := v clamped to length 100 (non-finite → 0); collider
      velocity := v, angular velocity := ω.
   5. d² = |p − collider|². Tolerance = 0.01 when the collider controls movement (the
      character can move) and the character is not ragdolled (or is hanging on a rope),
      else 0.2.
   6. If d² > tolerance: body no longer at rest, then:
      - d² > 10: collider target angle := θ; find the hull at 100 × p (guess = current
        hull; world coordinates when p is below `lowest`); if both the current and that
        hull exist and belong to different subs, adopt the server hull and its sub.
        Place the ragdoll at p with lerp only when d² < 5 — never true here, so always a
        snap (quirk) — not ignoring platforms. The collider target angle set above is
        left pending (consumed by the next move to target). If the ragdoll controls
        movement and |v|² < 0.01: platform correction (§8.4) at p.
      - else if the collider controls movement: move the collider to target (p, θ) with
        lerp (§3.2).
      - else (ragdoll controls movement): main limb velocity := v; if the squared
        distance from the main limb's pull-joint anchor on the limb (world) to p exceeds
        0.1: pull-joint target := p, pull joint on; and if |v|² < 0.01: platform
        correction at p.
   7. Else, if the ragdoll controls movement: main limb velocity := v.
3. Clear the local history (always).

### 8.3 The controlled character (ID-based states, client-side prediction)

The client records a local history entry every tick while it controls the character
(position, collider angle, current network update ID, direction, selections, target
movement, animation; character-networking spec). Every ragdoll update:

1. Drop time-based states. Convert the local history between spaces (§8.1).
2. No server state → stop. Clear the target-movement override.
3. server = the newest state; the collider's last server state := server. Not synced →
   sync (§8.2 2.1); stop.
4. local = the history entry with the same ID; if none, skip to step 6.
   1. Selection and animation mismatches are fixed from the server state (hooks).
   2. Server hull = hull at 100 × server position (guess = the character's hull; world
      coordinates when below `lowest`); client hull = hull at 100 × local position
      (guess = server hull, same rule).
   3. Both found and in different subs: adopt the server hull and sub, place the ragdoll
      at the server position (no lerp, ignoring platforms), clear the history. Done.
   4. Else: e = server position − local position; eθ = server angle − local angle when
      both have one, else 0. If input is not allowed (stunned etc.), take the server's
      ignore-platforms flag. Translate history entries from local's index on by (e, eθ),
      stopping at the first whose hull differs from the client hull unless both hulls
      exist and are in different subs.
   5. |e| > 0.5 m: clear the history; place the ragdoll at the server position with lerp,
      not ignoring platforms. Else if |e| > 0.01 m: collider controls movement → move the
      collider to target (collider position + e, collider angle + eθ) with lerp; else, if
      |e| > 0.25 m: pull-joint target of the main limb := main limb position + e, pull
      joint on, and platform correction at that point (the ID-based server velocity is
      always zero, so the "at rest" check always passes).
6. Keep only the newest 120 history entries; clear the server states.

The smoothing of §3 then hides small corrections; the camera follows the smoothed
position (§2.4).

### 8.4 Platform correction

Given a server position s: hi = max(s.y, highest non-severed limb y), lo = min(s.y,
lowest non-severed limb y). Pick the first platform-category body on the vertical
segment (s.x, hi) → (s.x, lo), including when starting inside a fixture
(`Submarine.PickBody` rules, later spec). None → stop. Server side = sign(s.y −
platform y). Every non-severed limb whose side differs is moved (ignoring contacts,
angle kept) to y = max(s.y + 0.01 + its max extent, its y) when the server is above,
or min(s.y − 0.01 − its max extent, its y) when below (`level-resources.md` §6.2 for
the max extent).

### 8.5 Other move-to-target users (shared; pointers)

Lerped ragdoll placement (`ragdoll.md` §12.4), held-item pusher bodies (`animation.md`),
and fish mirroring (custom factor 0.8, §3.3) create offsets in every game mode.

## 9. Debug drawing (hook)

Client debug overlay for one body: colour black when the library body is disabled,
blue when asleep (unless a colour is forced); a 10 px red square at a pending target
position; a purple line from the simulated position to the draw position when the
position offset is non-zero; the body outline (circle ring, capsule, horizontal capsule,
rectangle) at the draw transform; the last server state's outline in purple. Abyssal
provides an equivalent debug hook; exact look is not required.

## 10. Constants

| Value | Meaning | Where |
|---|---|---|
| 64 m/s, 16 rad/s | velocity / angular velocity range on the wire and server clamp | §4.2, §5.3, §5.4 |
| 8 / 12 / 8 bits | angle / velocity component / angular velocity | §4.2 |
| 0.00001 | extra margin of the zero snap in re-quantization | §4.5 |
| 100 (\|e\|²), 2π | offset snap limits | §3.3 |
| 0.95 → 0.8 | offset decay factor range | §3.3 |
| 0.01 (\|e\|²) | custom factor reset | §3.3 |
| 0.8 | fish mirroring custom factor | §3.3 |
| 10 m (100 m²) | move-to-target glide limit | §3.2 |
| ±10 000 / ±100 000 m | target clamp / target rejection | §3.1 |
| 10¹⁰ m | placement rejection | §3.2 |
| 0.02 | angle interpolation snap tolerance | §2.1 |
| 0.1, 0.25, 1, 30 s | item interval caps (by speed > 10, > 1, > 0.05 m/s) | §5.2 |
| 0.5 s | minimum item interval for spectators/dead | §5.2 |
| 1 000 / 10 000 / 20 000 px | item distance bands (× 2, × 10, never) | §5.2 |
| MTU − 100 bytes | packet room for position blocks | §5.1 |
| 20 per second | default server update rate | §5.1 |
| 0.0001 m², 0.01 rad, 100 m² | item correction thresholds, resubmarine distance | §7.1 |
| 0.0001 px², 100 px, 100 m/s | sub correction minimum, displace limit, velocity clamp | §7.2 |
| 0.01 / 0.2 m² | remote character tolerance (collider / ragdoll) | §8.2 |
| 10 m², 5 m² | remote snap limit, (dead) lerp limit | §8.2 |
| 0.1 m² | remote main-limb tolerance | §8.2 |
| 0.5 m, 0.01 m, 0.25 m | controlled character snap / correct / main-limb limits | §8.3 |
| 120 | local history length | §8.3 |
| 0.01 m² (v²) | "at rest" for platform correction | §8.2, §8.3 |
| 0.01 m | platform clearance | §8.4 |
| 128 px | margin under the lowest submarine | §8.1 |
| 500 px | inflation for "to outside" sub search | §4.1 |

## 11. Edge cases and quirks to reproduce

1. The server write mutates the live body (velocity clamp, enabled flag) — keep it, and
   keep it tied to actual writes, or a server's simulation can diverge from the
   original's.
2. Truncating encoder: decoded velocities are biased toward −64 (≤ one step); zero
   velocity decodes to −0.0156 and is restored to 0 only by the client's re-quantization.
3. Equal timestamps: accepted by the reader, kept by consumption (only strictly earlier
   ones are dropped), inserted before existing equal ones.
4. A sleeping body's record carries the client's velocity at read time, applied later.
5. Sub correction ignores velocity when the position did not move (§7.2 step 2).
6. Remote character snap: the "lerp when d² < 5" branch is unreachable (§8.2).
7. Rotation offset resets only above +2π.
8. Item angle comparison without wrapping (§7.1).
9. A failed placement after move-to-target leaves changed offsets (§3.2).
10. Docked subs: only the lowest ID is sent; the client moves the whole group by it and
    clears the others' buffers.

## 12. Notes for Abyssal (non-normative)

- The snapshot the renderer reads (`ARCHITECTURE.md`) needs, per body: previous and
  current transform, both correction offsets and the sub's previous/current position;
  the renderer then evaluates §2.1 with the clock's α. Offsets are simulation-thread
  state (they decay in the tick) even though only drawing and the camera read them.
- §4 and §5 are wire format: byte-parity tests are required before they are marked
  `parity` (`AGENTS.md` §5.2).
- Nothing here needs `unsafe`; single-precision arithmetic must be used where §4.3/§4.5
  say so, or decoded values differ in the last bits.

## 13. Test plan

Hand-written fixtures only.

- **Ranged float**: the §4.7 table, bit for bit (write integer, decoded value,
  re-quantized value), including the half-to-even case of the rounding (construct a
  value exactly halfway between grid points in single precision) and the clamp at ±64.
- **Body block**: encode the four §4.6 variants at bit offsets 0 and 3 (non-aligned
  start), check sizes and padding; decode back; non-finite position → rejected, bits
  consumed; stale timestamp → rejected; equal timestamp → accepted.
- **Server side effects**: an awake body at (70, −80) m/s, ω = 20 → after a write, (64,
  −64), 16, enabled; an asleep body unchanged.
- **Buffer**: insertion with equal timestamps; consumption drops earlier, keeps equal;
  one record per call; empty buffer returns the current state.
- **Move to target / decay**: §3.3 worked example to 5 digits; 12 m jump snaps; target
  setters (rejection, clamp); rotation offset sign and the +2π reset.
- **Draw transform**: α = 0, 0.5, 1; angle snap at 0.02 relative; wrap across 0/2π;
  submarine draw position added.
- **Item correction**: thresholds (0.0001 m², 0.01 rad), > 10 m resubmarine, stuck
  projectile clears the buffer.
- **Sub correction**: < 0.01 px no-op (velocity untouched), 0.5 m glide-free set, 2 m
  displace with an outside character inside the borders pushed out by intersection +
  1 m; docked group moved together; camera and cursor shifted.
- **Characters**: remote — tolerance choice, snap with hull/sub switch, collider glide,
  main-limb pull target; controlled — history translation stop rule, 0.5 m snap,
  0.01–0.5 m collider glide, 120-entry cap; platform correction with a platform between
  limbs and the server point.
- **Item send schedule**: interval growth and caps, per-client factors, the "once, then
  every cap" behaviour (§5.2) with a simulated clock.
- **Parity** (`crates/abyssal-parity`, needs a running original server): capture
  `UPDATE_INGAME` packets, decode position segments with our reader, compare with the
  server's logged body states.

## 14. UNVERIFIED (running-game checks)

1. Visual glide after a correction (§3.2–§3.3): in a two-client session, hold a client
   at 300 ms simulated latency, push its character; record the drawn collider vs. the
   simulated one per frame — the offset should decay by the §3.3 factors.
2. Item send cadence (§5.2): log the server's position segments for one dropped item
   resting on the floor; expect one block right after the drop, then one every 30 s
   (× 2 beyond 1 000 px).
3. Submarine glide vs. snap (§7.2 last paragraph): on a client, force a 0.5 m server
   correction of a moving sub and capture frames to confirm the one-tick glide.
4. Wire bytes (§4): capture a packet with a known item state (e.g. after `teleport`
   console commands on the server) and compare the 9/10/12/14-byte blocks.

## 15. Decisions for the user

None.

## 16. Ledger notes (to apply)

- `C/Physics/PhysicsBody.cs` — studying, reference (applied in this change): "Draw
  transform and sprite helpers, last server state, client read of body states
  (validation, re-quantization, stale check), debug draw as hook. (spec:
  docs/specs/physics-body-net.md §2, §4.4–§4.5, §9)"
- `SV/Physics/PhysicsBody.cs` — studying, reference (applied in this change): "Server
  write of body states: fields, bit widths, ranged-float truncation, velocity/angular
  clamps and enabled flag as side effects. (spec: docs/specs/physics-body-net.md §4.2–
  §4.3, §4.6)"
- `S/Physics/PhysicsBody.cs` — add to notes: "state record, target setters, move to
  target, per-tick offset decay, draw refresh, buffer consumption (spec:
  docs/specs/physics-body-net.md §1, §3, §4.1, §6)"
- `S/Networking/NetConfig.cs` — add to notes: "error decay, re-quantization (spec:
  docs/specs/physics-body-net.md §3.3, §4.5)"
- `SV/Items/Item.cs` — studying, reference: "Position update interval, per-client
  interval, delay, position write. (spec: docs/specs/physics-body-net.md §5.2)"
- `C/Items/Item.cs` — add to notes: "position read, buffer and per-tick correction (spec:
  docs/specs/physics-body-net.md §7.1)"
- `SV/Map/Submarine.cs` — studying, reference: "Position write only; layer event named.
  (spec: docs/specs/physics-body-net.md §5.3)"
- `C/Map/Submarine.cs` — add to notes: "position read and buffer (spec:
  docs/specs/physics-body-net.md §6, §7.2)"
- `C/Map/SubmarineBody.cs` — studying, reference: "Client position correction, docked
  group, camera shift, character displacement; impact particles not covered. (spec:
  docs/specs/physics-body-net.md §7.2–§7.3)"
- `C/Characters/Animation/Ragdoll.cs` — add to notes: "network correction of remote and
  controlled characters, sync, platform correction (spec:
  docs/specs/physics-body-net.md §8)"
- `SV/Networking/GameServer.cs`, `C/Networking/GameClient.cs` — add to notes: "position
  segment queue, envelope, MTU limit (spec: docs/specs/physics-body-net.md §5.1)"

# Docking ports (behaviour spec)

Status: spec for implementation. Game version 1.15.40.0.

Scope: the `DockingPort` item component (vanilla items `dockingport`, horizontal, and
`dockinghatch`, vertical): finding a partner port, the soft and locked phases, the joint
between the two submarine bodies, the two temporary hulls, the gap and the collision bodies
created between the ports, power sharing through the port's own wire, the signals, undocking,
docked-sub bookkeeping (`DockedTo`, the connected set, moving docked chains), placement of
linked subs that start docked, network events, saving and drawing hooks.

Not here (linked): the gap/hull water model across subs (`hull-water.md` §4.5, §7.1), sub
body physics and the joint solver (`physics.md` §3.3, §4.7, §6.2, §6.7), linked-sub loading
(`submarine-format.md` §3.7), power grids (`power.md` §3.1, §7), signal delivery and the
power-wire signal pass-through (`signals.md`), the navigation terminal's docking button and
docking assist (`engine-steering.md` §10–§11), status effects (`status-effects.md`), sounds
(`world-audio.md` §6.7), interaction with the port item (`interaction.md`), AI use of docking
(AI spec, hook), campaign spawning docked at outposts (campaign spec, hook).

Prefixes: `S/` = `Barotrauma/BarotraumaShared/SharedSource`, `C/` =
`Barotrauma/BarotraumaClient/ClientSource`, `V/` = `Barotrauma/BarotraumaServer/ServerSource`.

## Sources

- `S/Items/Components/DockingPort.cs` (everything in §2–§13)
- `C/Items/DockingPort.cs` (drawing, convex hulls, client event read, auto-dock prompt answer)
- `V/Items/Components/DockingPort.cs` (server event write, prompt answer read)
- `S/Map/Submarine.cs` (`ConnectedDockingPorts`, `DockedTo`, connected set, `SetPosition`
  moving docked subs, `CalculateDockOffset`, docked borders)
- `S/Map/LinkedSubmarine.cs` (placing a linked sub at its port at load)
- `S/Map/SubmarineBody.cs` (only: the outside blocker veto in the collision handler)
- `S/Map/Hull.cs` (only: room-name wet-room rule, `AvoidStaying`, removal side effects)
- `S/Map/Gap.cs` (only: constructor, `UpdateHulls`, `DisableHullRechecks`)
- `S/Map/MapEntity.cs` (only: which links are saved)
- `S/Items/Components/Power/Powered.cs` (only: the valid-link rule involving the `dock` tag)
- `S/Items/Components/Signal/ConnectionPanel.cs` (only: temporarily locked when docked in an outpost level)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (only: `docked` fast path)
- `S/Items/Components/Machines/Steering.cs` (only: docking sources, as a caller)
- `S/GameSession/GameSession.cs`, `C/GameSession/GameModes/TestGameMode.cs`,
  `S/DebugConsole.cs` (only: callers that dock programmatically)
- `Content/Items/Door/doors.xml` (`dockingport`, `dockinghatch`), `Content/Submarines/*.sub`
  (placements, wiring), `Content/Items/Assemblies/DockingHatch*.xml` (assemblies)

---

## 1. Terms and data

- **Port**: an item with a `DockingPort` component. **Partner** (`DockingTarget`): the port it
  is docked to, or none. The relation is symmetric once docking has started.
- **Joint owner**: of two docked ports, the one whose dock routine ran (it holds the joint, the
  hulls, the gap, the edge bodies and the outside blocker). The other port holds only its own
  door body (§8.4). Which port owns the joint matters for drawing and network reads.
- **Horizontal port** (`IsHorizontal = true`): docks left/right (vanilla `dockingport`).
  **Vertical port** (hatch): docks up/down (vanilla `dockinghatch`).
- **Docking direction** `dir` ∈ {−1, 0, +1}: for a horizontal port +1 = the partner is to the
  right (+x); for a vertical port +1 = the partner is above (+y, world y up).
- **Phases**: *soft* (a distance joint pulls the subs together, §5–§6), *locked* (a soft weld
  joint, hulls and gap exist, §7). "Docked" (the `docked` flag) is true in both phases.
- A global **port list** in creation order (ports add themselves on construction, remove on
  removal).

### 1.1 XML attributes of `<DockingPort>`

| Attribute | Type | Default | Saved | Meaning |
|---|---|---|---|---|
| `DistanceTolerance` | Vector2 | (32, 32) | no | Max \|Δx\|, \|Δy\| (px, world) to another port to count as adjacent (§3). |
| `DockedDistance` | float | 32 | no | Distance kept between the two port centres when docked, **before** scaling by the item scale (§4.2). |
| `IsHorizontal` | bool | true | no | Orientation. |
| `MainDockingPort` | bool | false | yes, editable | Preferred port when spawning docked to an outpost (campaign hook). |
| `ApplyEffectsOnDocking` | bool | true | no (editable) | Run the `OnUse` effects on locking (§7 step 2). |
| `ForceDockingDirection` | enum `None`/`Top`/`Bottom`/`Left`/`Right` | `None` | no (editable) | Forces `dir`: Right/Top → +1, Left/Bottom → −1 (§4.1). Parsed by enum name. |
| `WasDocked` | bool | false | yes | Was docked when saved; drives the late `on_undock` signal (§6 step 1). |
| `<Sprite>` child | sprite | none | – | Overlay drawn while docking (§14). |

Editable properties are written to saves even at their default (save-writer rule, see the
machine specs); `WasDocked` and `MainDockingPort` are saveable. Vanilla `.sub` files carry
`MainDockingPort`, `ApplyEffectsOnDocking`, `ForceDockingDirection` (Camel, Orca, Orca2 use
`Bottom` on their lower hatch). The component is always active (it updates every item tick).

### 1.2 Runtime state (per port, not saved)

docking state `s` (0..1, visual), joint (none / distance / weld), the two docking hulls, the
docking gap, four edge bodies, the outside blocker fixture, the door body, the docking cooldown
(s), the force-lock timer (s), `dir`, the cached **door** (§2.2), "obstructed waypoints
disabled" flag, an "initialised links" flag, the outpost auto-docking answer (ask / yes / no)
and "prompt shown" flag.

### 1.3 Vanilla items

| | `dockingport` | `dockinghatch` |
|---|---|---|
| `IsHorizontal` | true | false |
| `DistanceTolerance` | (200, 64) | (64, 200) |
| `DockedDistance` | 172 | 172 |
| item scale | 0.5 | 0.5 |
| sprite / rect | 226×418 → 113×209 | 256×224 → 128×112 |
| triggers | two 226×60 (top/bottom ends) | two 60×224 (left/right ends) |
| interaction | `requirecursorinsidetrigger`, `requirebodyinsidetrigger="false"`, `linkable`, `indestructible`, tag `dock` |
| other components | `PowerTransfer` (not overloadable, fire probability 0), `Wire`, two `LightComponent`s (red active while `docked` is false, green while true; not EMP-vulnerable), `ConnectionPanel` |
| effects | `OnUse`: sparks explosion (range 5000, camera shake 5, no force/flames/shockwave/bubble) + sound `DockingPort1.ogg` range 15000; `OnSecondaryUse`: sound `DockingPort2.ogg` range 15000; `OnBroken`: door-break sound |
| connections | in: `toggle`, `set_state`; out: `power` (max 6 wires, 5 player-connectable), `state_out`, `proximity_sensor`, `on_dock`, `on_undock` |

Placements (survey of `Content/Submarines`): `dockinghatch` 35 in 21 subs, `dockingport` 3
(Remora, RemoraDrone; PowerTestSub has none). Vanilla linked pairs: **Kastrull + KastrullDrone**
(vertical hatches) and **Remora + RemoraDrone** (horizontal ports). Humpback has one hatch on
top (id 454) for outposts: its `toggle` is wired to the nav terminal's `toggle_docking`, its
`state_out` to the top hatch door's (id 394) `set_state`, its `power` to a junction box.

---

## 2. Lifecycle

### 2.1 Construction and removal

On construction: read the `<Sprite>` child (overlay), mark active, append to the port list.
On removal: leave the list; remove both docking hulls, the gap, the client convex hulls, the
door body and the four edge bodies; release the overlay sprite. (The joint and the outside
blocker are not removed here; they go when the sub/world goes — derived, no vanilla path
removes a docked port item during a round.)

### 2.2 Initialising links (once per port)

Runs the first time either the port's post-load hook or a dock attempt targets it (§5 step 3):

1. **Door search**: among all items in the **same submarine** that have a `Door` component
   whose orientation is the opposite of the port's (`IsHorizontal` differs: a horizontal port
   pairs with a vertical door, a hatch with a horizontal hatch door), in item-list order:
   - half width `wx` = prefab sprite width × prefab scale / 2; best `y` distance starts at the
     prefab sprite height × prefab scale / 2;
   - `yd` = \|door local y − port local y\|; if the door is in the port's editor links, `yd` :=
     min(best, yd) (always close enough); else skip doors with \|Δx\| > `wx`;
   - if `yd` ≤ best: this door becomes the port's door and best := `yd` (later equal
     distances win).
   Note the axes are the same for both orientations (x within half width, closest in y).
2. If the port has editor links: every linked **hull** is removed from the world and from the
   links; every linked **gap** is removed from the world but stays in the links (removed
   entities are pruned at the next lock, §7 step 4). This discards docking hulls/gaps that an
   older save may have stored.

Vanilla: `dockinghatch` sprite 256×224 × 0.5 → `wx` = 64, initial best 56;
`dockingport` 226×418 × 0.5 → `wx` = 56.5, best 104.5.

### 2.3 Post-load hook

After the submarine's entities are loaded (`submarine-format.md` §5 step 10):
1. Initialise links (§2.2).
2. The port's own `Wire` component (if any) is **locked and hidden**; if one of its two ends
   is unconnected it is dropped (cleared).
3. For each editor-linked item that has a docking port (in link order): **dock** to it (§5).
   (This is how two ports linked in the editor, or saved while docked, start docked.)

### 2.4 Linked subs that start docked

`submarine-format.md` §3.7 owns the load sequence. Port choice and placement:
1. Parent port = the first editor link of the placeholder that is a port; else any port in the
   world already docked to a port in the child sub; else (campaign with purchased lost
   shuttles) the port with the original linked id. None → no docking (position rules in
   §3.7).
2. Child port = the child item with id `originalmyport` (child-remapped); else the child port
   closest (world distance) to the parent port with the same orientation, skipping ports whose
   forced direction is not `None` and equals the parent port's forced direction.
3. The child port is undocked (no effects) and its `dir` reset to 0.
4. If the parent port is docked to some other port: place the child below the parent: child
   position = parent sub position − (0, parent docked-borders height / 2 + child docked-borders
   height / 2); no docking.
5. Else: offset = (unit x or y by orientation) × child port `dir` toward the parent port
   (§4.1) × `DockedDistance` × child item scale; child position := parent port world position −
   (child port world position − child sub position) − offset. Then the child port **docks**
   (§5) and **locks** (§7) as a network message, with no effects.

Then the original applies the campaign "lost shuttle" repair and the final relative position
(§3.7). Because the child port is placed at exactly the docked offset, the lock's joint
difference is 0 and nothing moves (§18.1).

---

## 3. Finding an adjacent port

`adjacent(P)`: over the port list, skip P itself, ports in P's submarine and ports of the other
orientation. A port Q qualifies when \|Q.x − P.x\| ≤ tolerance.x **and** \|Q.y − P.y\| ≤
tolerance.y (world item positions, **P's** tolerance). Score = \|Δx\| + \|Δy\|, doubled if Q's
item is non-interactable. The lowest score wins; ties keep the earlier port in the list.
Docked ports are **not** excluded (§19 quirk 1).

`proximity_sensor` (§6) and the `AnotherPortInProximity` property use this search.

---

## 4. Direction and offsets

### 4.1 Docking direction `dir(P, Q)` (Q optional)

First match wins:
1. P's forced direction ≠ `None` → its value.
2. Q given and Q's forced direction ≠ `None` → minus Q's value.
3. P's current `dir` ≠ 0 → keep it.
4. P has a door whose linked gap has links: the largest-volume hull among the gap's links
   (first on ties); if found → sign(door world pos − hull world pos) on P's axis (x for a
   horizontal port, y for a hatch). (The door is on the outer side of its room, so this points
   away from P's own room.)
5. Q has a door with a linked gap with links: largest hull there → sign(hull pos − Q's door
   pos) on the axis.
6. Q given: sign(Q item pos − P item pos) on the axis, if non-zero.
7. P has a submarine: sign(P item pos − P's sub position) on the axis.
8. 0.

`sign` is the integer sign of a float (0 for 0). In vanilla subs rule 4 decides.

### 4.2 Docked offset

`offsetFrom(P)` = axis unit × `dir(P)` (stored value) × `DockedDistance` × P's item scale. For
both vanilla ports: 172 × 0.5 = **86 px**. `DockedOffset(P)` = `offsetFrom(P)` if P owns the
joint or neither does; if only the partner owns it, −`offsetFrom(partner)`.

`CalculateDockOffset(A, B)` (A docked to B; used to move docked subs together) = (A's
port position relative to A's hidden origin) − (B's port position relative to B's hidden
origin) + `DockedOffset(A's port)`. It is the vector from A's sub position to B's sub position when docked.
None if either side's connected-port entry is missing.

---

## 5. Dock (start the soft phase)

`dock(P, Q)`:
1. If P's submarine is already docked to Q's submarine (Q's sub is in P's sub's `DockedTo`)
   → return (nothing changes).
2. Force-lock timer := 0; docking cooldown := 0.1 s.
3. If P has a partner → undock (§9) first.
4. Q in P's submarine → error "tried to dock a submarine to itself", partner := none, return.
5. Initialise Q's links (§2.2).
6. Add each port to the other's editor links (if absent).
7. If Q's sub is not yet docked to P's sub: Q's sub's connected-ports map gets (P's sub → Q),
   and Q's sub refreshes its connected set (§11). Same the other way (P's sub → (Q's sub → P)).
8. P.partner := Q; Q.partner := P; P.docked := true; Q's `Docked` property := true (a setter
   that sets the flag because Q's partner is now P).
9. **[client]** If the controlled character is in either sub: camera shake := \|v(Q sub) − v(P
   sub)\| (display hook).
10. P.`dir` := `dir(P, Q)` (§4.1); Q.`dir` := −P.`dir`.
11. Create the **distance joint** (§5.1).
12. **[server]** If P's sub is not loading: P's item network event (§12).
13. Fire and clear P's one-shot "docked" listeners (scripting/AI hook).
14. P.`WasDocked` := true; Q's `Docked` := true again (no effect).

### 5.1 Joints between the subs

Both joints connect P's sub body (A) and Q's sub body (B), any previous joint of P removed
first. Anchors (world, converted to metres): A at P's position + `offsetFrom(P)`/2, B at Q's
position − `offsetFrom(P)`/2 (so the anchors coincide when the ports are at the docked
distance).
- **Distance joint** (soft phase): length 0.01 m, frequency 1 Hz, damping ratio 0.8,
  collide-connected **on**.
- **Weld joint** (locked, §7): reference angle from the current bodies, frequency 1 Hz (soft
  angular part; the sub bodies have fixed rotation so it acts as a rigid linear weld,
  `physics.md` D32), collide-connected **off**.

The joints act between the two outer sub bodies in world space (`physics.md` §3.3, §6.2).

---

## 6. Update (every item tick, `Items` stage)

1. If not docked but `WasDocked`: send `1` on `on_undock`; `WasDocked` := false. (A port saved
   docked whose partner no longer exists reports a late undock.)
2. Docking cooldown −= dt.
3. **No partner**: `s` := lerp(s, 0, 10·dt); if `s` < 0.01, docked := false. Send `0` on
   `state_out` and `1`/`0` on `proximity_sensor` (adjacent port exists, §3). Go to step 6.
4. **Partner, not docked** → dock again (§5); if that left no partner, stop the update.
5. **Partner**:
   - **Distance joint** (soft, this port owns it): `s` := lerp(s, 0.5, 10·dt); force-lock timer
     += dt; `d` = world anchor B − world anchor A (metres). If \|d\|² > 0.04² **and** the timer
     < 1 s: **nudge** (§6.1); else **lock** (§7) as a non-network call.
   - **Otherwise** (weld owner, or the non-owner whose joint is none): if the partner has a door
     and this port has a door body: door body enabled := partner door body enabled and its first
     fixture is not a sensor (§8.4). `s` := lerp(s, 1, 10·dt).
   - Send `1` on `state_out` if locked (either port holds a weld joint), else `0`.
6. If obstructed waypoints are not yet disabled and `s` ≥ 0.99: refresh the own sub's outdoor
   waypoint nodes and, for every other sub in the connected set, disable this sub's waypoints
   obstructed by it (AI hook); mark done.

`lerp(a, b, t)` = a + (b − a)·t (t not clamped; 10·dt = 1/6 at 60 Hz).

Signals are sent from inside the update, i.e. every tick: `state_out` and `proximity_sensor`
are continuous signals (`signals.md` delivery rules apply).

Note the non-owner reaches `s` → 1 (and step 6) during the soft phase because its joint is
none; the owner stays at 0.5 until locked.

### 6.1 Nudge (soft phase)

Masses m1 (P's sub body), m2 (partner's); M = m1 + m2.
- P's body not dynamic → r1 = 0, r2 = 1; else partner's body not dynamic → r1 = 1, r2 = 0;
  else r1 = m2 / M, r2 = m1 / M.
- `rel` = v(partner sub) − v(P sub); `want` = normalise(d) (unit vector, i.e. 1 m/s).
- v(P sub) += (rel + want)·r1; v(partner sub) += (−rel − want)·r2 (velocity setters write
  the body's linear velocity; invalid values are ignored).

For two dynamic subs the result is that the partner moves relative to P at exactly 1 m/s
toward P's anchor, with the momentum split by mass; the distance joint's spring acts in the
same step. After 1 s (force-lock timer ≥ 1) the port locks wherever the subs are and lets the
lock move the lighter sub (§7 step 3).

---

## 7. Lock (enter the locked phase)

`lock(P, isNetworkMessage, applyEffects = true, moveSubs = true)`:
0. **[multiplayer client]** if not a network message → return (clients lock only when the
   server says so).
1. No partner → error, return. No joint → analytics error, return.
2. If P's joint is not a weld (i.e. still the distance joint):
   1. `dir` recomputed: P.`dir` := `dir(P, partner)`, partner.`dir` := −P.`dir`.
   2. If `applyEffects` and `ApplyEffectsOnDocking`: P's `OnUse` effects (dt 1).
   3. If `moveSubs`: `d` = joint world anchor B − anchor A (px). If m(P sub) < m(partner sub)
      **or** the partner sub is an outpost → P's sub body position += d. Else if m(partner) <
      m(P) **or** P's sub is an outpost → partner's sub body position −= d. (Equal masses, no
      outpost: nothing moves. Only the body is moved, not subs docked further along.)
   4. **Connect the wire** (§7.1).
   5. Create the **weld joint** (§5.1).
   6. Remember to send `on_dock` (step 6).
   7. **[server]** if P's sub is not loading: network event (§12). **[client]** while
      mid-round syncing and the main sub is one of the two: camera to the main sub (hook).
3. (always) Drop removed entities from P's links.
4. If neither P's nor the partner's links contain a hull → **create the docking hulls** (§8).
5. If both ports have doors: find the waypoint attached to each door's gap; if both exist,
   each finds its hull and P's waypoint connects to the partner's (AI navigation hook).
6. If step 2 ran: send `1` on `on_dock` from P, then from the partner. (Sent last so that a
   circuit reacting to it may undock safely.)

### 7.1 Wire between the ports (power sharing)

Uses P's own `Wire` component (vanilla: the `<Wire/>` in the port item):
1. No wire → stop. Lock and hide it.
2. P's first power connection (vanilla: `power`) and the partner's first power connection; if
   either is missing → stop.
3. Disconnect the wire from both items; add the wire to both connections' links and connect its
   two ends to them **without wire nodes** (an invisible straight wire).
4. Flag both connections as changed for the power grid rebuild (`power.md` §3.5).

Power then flows between the subs' grids because the two power connections are linked and both
items carry `PowerTransfer` with the `dock` tag (`power.md` §3.1: a link touching a
junction-box- or dock-tagged item is valid even between two outputs). Signals sent into a port's
`power` connection pass across like on any power wire (`signals.md`, power-wire pass-through).
There is no other signal bridge between docked subs.

---

## 8. Docking hulls, gap and collision bodies

Created once per docking by the locking port P (partner Q). Rectangles use the world-up
convention (`Y` = top edge, height extends down) and integer arithmetic. `sd` =
int(`DockedDistance` / 2 × P's scale) (vanilla int(43.0) = 43). Remove any previous client
convex hulls. If Q has a door → create P's door body; if P has a door → create Q's door body
(§8.4).

### 8.1 Horizontal ports

1. Rects: R0 = P's item world rect, R1 = Q's; subs S0, S1. If R0's centre x > R1's, swap both
   pairs (index 0 = left).
2. R0 := (centre x of R0, R0.Y, `sd`, R0.H) (from the left port's centre line rightwards);
   R1 := (centre x of R1 − `sd`, R1.Y, `sd`, R1.H).
3. Scan **all hulls** (global list order). For side i only hulls of S_i, and only if they
   overlap vertically with 5 px slack (hull top − 5 ≥ R_i bottom and hull bottom + 5 ≤ R_i
   top). Left side: hulls whose centre x ≤ R0's centre x → `leftRight` = max hull right edge.
   Right side: hulls whose centre x ≥ R1's centre x → `rightLeft` = min hull left edge.
4. Either not found → message "Creating hulls between docking ports failed…" and **stop** (no
   hulls, no gap; the subs stay welded).
5. `ld` = (R0.X − `leftRight`) + 5; if > 0: if > 100 → message, stop; else R0 grows left by
   `ld`. `rd` = (`rightLeft` − R1 right) + 5; if > 0: if > 100 → message, stop; else R1 grows
   right by `rd`.
6. Expand each by 5 px on both sides (X −= 5, W += 10).
7. Convert each R_i into S_i's hidden coordinates (subtract S_i position − hidden position) and
   create **hull i** in S_i with room name `entityname.dockingport`, avoid-staying, **wet
   room**. Add to S_i's entity grid. **Free its id** (`submarine-format.md` §4: the id is taken
   then released). Hull creation in game re-runs item and gap hull detection (`hull-water.md`).
8. Edge bodies: for each hull, a static edge along its top and one along its bottom (hidden
   coordinates), friction 0.5.
9. **[client]** two convex hulls (light occluders) spanning from P's position to Q's along the
   port's top and bottom edges (rendering hook).
10. If `rd` ≤ 100 and hull 0 has a sub: the **outside blocker**: a rectangle fixture added to
    S0's **sub body**, density 0, size (R0.W + R1.W) × R0.H, centred at (R0 right, R0 vertical
    centre) relative to S0's hidden origin, category wall, colliding with characters, items,
    item blockers and projectiles; user data = the port (§8.5).
11. **Gap**: horizontal gap (flow across x) rect (R0 right − 2, R0.Y, 4, R0.H) in S0.

### 8.2 Vertical ports (hatches)

1. R0 = P's world rect, R1 = Q's; if R0's centre y > R1's, swap (index 0 = **lower**).
2. R0 := (R0.X, R0.Y − R0.H/2 + `sd`, R0.W, `sd`) (from the lower port's centre line up `sd`);
   R1 := (R1.X, R1.Y − R1.H/2, R1.W, `sd`) (from the upper port's centre line down `sd`).
   (`/2` on ints truncates.)
3. Scan all hulls: side i only hulls of S_i overlapping horizontally with 5 px slack (hull
   right − 5 ≥ R_i.X and hull X + 5 ≤ R_i right). Lower side: hulls whose centre y ≤ R0.Y −
   R0.H/2 → `lowerTop` = max hull top. Upper side: hulls whose centre y ≥ R1.Y − R1.H/2 →
   `upperBottom` = min hull bottom.
4. Not found → message, stop.
5. `lo` = (R0 bottom − `lowerTop`) + 5; if > 0: > 100 → stop; else R0.H += `lo` (extends
   down). `up` = (`upperBottom` − R1.Y) + 5; if > 0: > 100 → stop; else R1.Y += `up`, R1.H +=
   `up` (extends up).
6. `mid` = (R1 bottom − R0.Y) + 2; > 100 → stop; > 0 → R0.H += `mid`/2 + 1, R1.Y −=
   `mid`/2 + 1, R1.H += `mid`/2 + 1. (R0 grows at its **bottom**, not toward R1 — quirk,
   §19.)
7. Expand each by 5 px up and down (Y += 5, H += 10).
8. As §8.1 step 7, room name `entityname.dockinghatch`, avoid-staying, **not** marked wet (the
   name does not contain `dockingport`, so the wet-room rule of `hull-water.md` §2.10 does not
   apply; `AvoidStaying` is set explicitly).
9. Edge bodies: a static edge along the left side and one along the right side of each hull.
10. **[client]** convex hulls along the left and right edges from P to Q.
11. If `mid` ≤ 100: outside blocker on S0's body, size R0.W × (R0.H + R1.H), centred at (R0
    centre x, R0.Y) — the top edge of the lower hull.
12. **Gap**: vertical gap rect (R0.X, R0.Y + 2, R0.W, 4) in S0.

### 8.3 Linking (both orientations)

1. Gap construction finds hulls itself (`hull-water.md` §4.3) and draws one **unsynced** random
   number (glow phase, client visual).
2. The gap's links are **replaced** by exactly the two docking hulls: horizontal: left first
   (by world rect x); vertical: upper first (by world rect y). (The port's own hull array is
   reordered the same way.)
3. For P's door gap (i = 0) and Q's door gap (i = 1), when present: set "disable hull
   rechecks"; if it already has two links, nothing more; else add the docking hull on its side
   (horizontal: the left docking hull if the door gap's centre x < the docking gap's, else the
   right one; vertical: the upper one if the door gap's centre y > the docking gap's, else the
   lower one), then order its two links left-first / upper-first.
4. Item hull refresh (every item finds its hull).
5. Both hulls and the gap: not saved; added to P's links. The gap: id freed, "disable hull
   rechecks" on.
6. Edge bodies made static, friction 0.5.

Result: water and air flow sub A room ↔ A's door gap ↔ A's docking hull ↔ docking gap ↔ B's
docking hull ↔ B's door gap ↔ sub B room. The docking gap is always fully open; the doors
control the flow. Cross-sub pressure/surface offsets: `hull-water.md` §7.1. (The second docking
hull's connected-gap registration: `hull-water.md` §4.5.)

### 8.4 Door bodies

`doorBody(P)` exists when the partner has a door: a static rectangle of the **partner door's
body size**, density 1, at P's local position + (partner door world pos − P world pos), i.e. a
copy of the partner's door placed in P's sub's hidden space, category wall, user data = the
partner's door. Invalid position → error, analytics, placed at (0, 0). Its enabled state
follows the partner's door body each tick (§6 step 5). Purpose: characters inside P's docking
hull collide with the other sub's closed door. Removed on undock and removal.

### 8.5 Outside blocker

Part of S0's outer body, so it travels with the sub and blocks the space between the two hulls
from outside. In the sub-body collision handler (`physics.md` §6.2), limbs and colliders are
checked first by the character rule (§6.7: outside characters may enter through gaps; the
docking hulls are found by the hull lookup); **any other** fixture pair where either side's user
data is a docking port is vetoed (no collision, no impact). Density 0 → adds no mass.

---

## 9. Undock

`undock(P, applyEffects = true)`: no partner or not docked → return.
1. Force-lock timer := 0; cooldown := 0.1 s.
2. If `applyEffects`: P's `OnSecondaryUse` effects (dt 1).
3. Remove each sub from the other's connected-ports map; both refresh their connected set.
4. Both doors present: unlink the two door waypoints both ways (each after finding its hull;
   listeners notified).
5. Clear P's editor links (removes the link to the partner port and to the docking hulls/gap).
6. docked := false; send `1` on `on_undock`.
7. P's sub: refresh outdoor nodes; re-enable waypoints obstructed by the partner sub; "obstructed
   disabled" := false.
8. P.`WasDocked` := false; partner.`WasDocked` := false.
9. **Undock the partner** (its default `applyEffects = true`): it runs steps 1–13 for itself
   (its own `OnSecondaryUse` effects and `on_undock` signal; its call back to P returns at once
   because P is no longer docked).
10. P.partner := none.
11. Flag P's power connection as changed.
12. Remove the door body; drop P's wire (clears its connections, `Wire` drop with no
    character).
13. Remove the joint; remove both docking hulls (hull removal re-runs item and gap hull
    detection; removed hulls disappear from gaps' links, so the door gaps return to
    room-to-outside, their "disable rechecks" flag stays set); remove the client convex hulls;
    remove the gap; remove the edge bodies; remove the outside blocker fixture.
14. **[server]** if P's sub is not loading: network event (§12). **[client]** close the
    auto-dock prompt.
15. Fire and clear the one-shot "undocked" listeners.

Both ports therefore play their undock effects even if the first was called without effects
(§19 quirk 4), and two server events are created (partner first).

---

## 10. Signals in

Inputs `toggle` (non-`0` value → want = not docked), `set_state` and `set_active` (want =
value ≠ `0`); other connections do nothing. Processing:
1. **[multiplayer client]** in a campaign without the "manage map" permission → ignore.
2. Cooldown > 0 → ignore.
3. If want ≠ docked:
   - target = partner if docked, else `adjacent(P)` (§3).
   - *outpost toggle* = P's sub is not an outpost, P's sub's parent sub is not an outpost, and
     the target's sub is an outpost.
   - **Multiplayer only**, outpost toggle and the signal has **no sender character**: if the
     answer is *ask*: **[client]** show the prompt once ("autodockverification" /
     "autoundockverification" texts; Yes/No send the answer to the server, §12); mark shown;
     ignore the signal. If the answer is *no* → ignore. (*yes* → continue.)
   - **[multiplayer client]** stop (the server decides).
   - Set `Docked` := want: true → if no partner, find an adjacent port and dock (§5); if still
     none, nothing; false → undock (§9).
4. **[server]** with a sender and a changed state: server log line "<character> docked <sub> to
   <sub>" / "undocked … from …" (item interaction log).

Single player never prompts. The nav terminal's docking button sends `1` on `toggle_docking`
with the pressing character as sender (`engine-steering.md` §14).

## 11. Connected subs

- `DockedTo(S)` = keys of S's connected-ports map (sub → S's port docked to it), in insertion
  order.
- **Connected set** of S = S plus everything reachable through `DockedTo` (depth-first, set
  semantics), recomputed when S itself docks or undocks (§5 step 7, §9 step 3) and at the
  start of every sub update (`physics.md` §6.4.1). A third sub docked to one of two subs sees
  the change at its next sub update (quirk 6).
- `SetPosition(S, p)` (teleports, level start): S's body := p; for each docked sub D (skipping
  already visited): if D is static and "force undock from static" (default true) → undock S's
  port from it without effects; else D := p + `CalculateDockOffset(S, D)` recursively.
- Docked borders: union of S's borders with each same-team (optional), non-outpost (optional)
  docked sub's borders placed at `CalculateDockOffset` (spawn placement, linked-sub fallback).
- Physics while docked (`physics.md`): buoyancy over the hulls of the connected set, impacts
  applied to docked subs, collision between docked bodies filtered by the joint's
  collide-connected flag (distance joint: on; weld: off).
- Hulls/items: characters and items move between subs through the docking hulls like between
  rooms; their submarine changes with the hull they enter (hull-water/character specs).

## 12. Network and saving

- **Server → client** (item component event): docked (bit); if docked: partner item id
  (u16), locked (bit). Written whenever the server docks, locks or undocks a port whose sub is
  not loading.
- **Client read**: remove the port's own docking hulls (and drop them from links) and gap; if
  docked: partner := the item's port (errors if missing or not a port; stop), dock (§5; an
  analytics error if no joint resulted); if locked: lock the port that owns the joint (partner's
  if it has one, else this) as a network message. Else undock.
- **Client → server**: the auto-dock answer (byte: 0 ask, 1 yes, 2 no). The server accepts it
  only if its own prompt flag was set (a signal tried to toggle) and the client may manage the
  map.
- **Save**: `WasDocked`, `MainDockingPort` and the editable attributes; links to the partner
  port are saved (the docking hulls/gap are not saved; links to entities of a sub with different
  outpost status are not saved, `MapEntity` link filter). On load, §2.3 re-docks linked ports.
- Docking hulls and the gap take entity ids and free them immediately: they never occupy ids
  (id parity, `submarine-format.md` §4). Clients refuse to create fire sources in such hulls.

## 13. Flipping

Flipping the port item (sub flip, editor) while docked: for horizontal ports `dir` := 0 then
recomputed against the partner and mirrored to the partner; then undock (no effects), dock to
the same partner, and lock as a network message with no effects and **without moving subs**.
Vertical flip does the same.

## 14. Drawing and presentation (client hooks)

- Overlay sprite, drawn only while `s` ≠ 0 at the item's draw position: horizontal: the sprite's
  right half, revealed from its centre outwards by `s` (dir +1), or the left half (dir −1);
  vertical: the upper half growing upward (dir +1) or the lower half (dir −1). The revealed
  part is (half size × `s`), integer-truncated. Colour = override or white.
- Debug drawing of edge bodies and the door body (debug only).
- Lights (data-driven): two `LightComponent`s with `<IsActive targetitemcomponent="DockingPort"
  docked="false|true"/>` conditionals (red/green). Reading `docked` has a fast path returning
  the `Docked` flag.
- Sounds and sparks come from the status effects (§1.3), played by `world-audio.md` §6.7.
- Camera shake on dock (§5 step 9) and from the sparks explosion's `camerashake`.
- Connection panels of docked ports are temporarily locked while an outpost level is loaded.

## 15. Callers (hooks)

- Navigation terminal: docking sources and docking assist, `toggle_docking`
  (`engine-steering.md` §10–§12); AI undocks through it.
- Campaign round start: choose the sub port (main docking port preferred, else closest) and the
  outpost port, place the sub below the outpost port at the **unscaled** `DockedDistance`, dock
  and lock (campaign spec). Test mode's optional generated outpost does the same with the sub's
  upper hatch (§19 quirk 7). Docking-port extensions for deep outposts (campaign spec).
- Debug console commands that teleport/dock (not needed).
- AI: waypoint connection between door waypoints (§7 step 5, §9 step 4), obstructed waypoints,
  rescue/return objectives reading `ConnectedDockingPorts` (AI spec).

## 16. Order within the tick

| Stage (`game-loop.md`) | Docking work |
|---|---|
| Items | port updates in item order: late `on_undock`, soft-phase nudges (velocity writes before the physics step), locking (joint swap, hulls, gap, wire, signals), state signals |
| Signals (delivery as per `signals.md`) | `toggle`/`set_state` handling → dock/undock immediately |
| Physics | joints solve between sub bodies; the outside blocker participates in sub-body contacts |
| Hull/gap water | uses the docking hulls/gap created earlier in the tick |

## 17. Constants

| Value | Meaning | Source |
|---|---|---|
| 0.1 s | docking cooldown after dock/undock (signals ignored) | original behaviour |
| 1.0 s | force-lock delay (soft phase max) | original |
| 0.04 m (4 px) | lock threshold on the anchor distance | original |
| 1 m/s | relative closing speed forced by the nudge | original |
| 10 / s | lerp rate of the docking state | original |
| 0.01, 0.99 | docking state thresholds (docked flag clear, waypoint step) | original |
| 0.01 m, 1 Hz, 0.8 | distance joint length, frequency, damping | original |
| 1 Hz | weld frequency | original |
| 5 px | hull search slack and hull expansion | original |
| 100 px | max hull extension / mid difference before giving up | original |
| 2 px, 4 px | gap inset and thickness | original |
| 0.5 | edge body friction | original |
| ×2 | distance penalty for non-interactable ports | original |
| 86 px | vanilla docked offset (172 × 0.5) | data |

## 18. Worked examples

### 18.1 KastrullDrone starts docked under Kastrull (vertical hatches)

Data (both subs recentre to offset 0; Kastrull taken at world (0, 0)): Kastrull hatch 523 rect
(1332, −430, 128, 112) → centre (1396, −486); its door: hatch 467 (rect (1332, −455, 128, 49),
centre y −479.5, |Δx| 0 ≤ 64, |Δy| 6.5 ≤ 56), linked gap 466 links Kastrull hull 599 (rect (576,
−192, 1161, 259), centre y −321.5). Drone hatch 1 rect (−96, 217, 128, 112) → local centre
(−32, 161); its door hatch 7 (centre local (−31, 160.5)), gap 21 → drone hull 125 (local rect
(−160, 152, 288, 222), centre y 41).

1. Placeholder `linkedto=523`, `originalmyport=0` → parent port 523; the child id 0 finds
   nothing → nearest drone hatch = 1.
2. Drone port `dir` toward 523: rule 4: door 7 above hull 125 → sign(160.5 − 41) = +1 (up).
   Offset (0, 86). Drone sub position = (1396, −486) − (−32, 161) − (0, 86) = **(1428, −733)**
   (the file's placeholder `pos` 1424.5, −792.5 is overridden). Drone port world centre (1396,
   −572).
3. Dock (drone port P, Kastrull port Q): P.`dir` = +1, Q.`dir` = −1. Anchors: A = (1396, −572)
   + (0, 43), B = (1396, −486) − (0, 43): both (1396, −529) → d = 0.
4. Lock (network message, no effects): d = 0 → nothing moves. Wire: drone port's wire joins the
   drone port's `power` and Kastrull port's `power` (both wired to junction boxes 137 and 1333)
   → one grid. Weld joint.
5. Hulls (§8.2), world coords: R0 (lower = drone) = (1332, −529, 128, 43), R1 (upper) = (1332,
   −486, 128, 43). Drone hulls overlapping x 1327..1465 with centre ≤ −550: hull 125 (world top
   −581) → `lowerTop` −581. Kastrull hulls with centre ≥ −507: 599 (bottom −451), 598, 452 →
   `upperBottom` −451. `lo` = (−572 + 581) + 5 = 14 → R0.H = 57. `up` = (−451 + 486) + 5 = 40 →
   R1 = (1332, −446, 128, 83). `mid` = ((−446 − 83) + 529) + 2 = 2 → R0.H = 59, R1 = (1332,
   −448, 128, 85). Expand: **R0 = (1332, −524, 128, 69)** (y −524..−593), **R1 = (1332, −443,
   128, 95)** (y −443..−538). In drone-local coordinates R0 = (−96, 209, 128, 69).
6. Gap (drone sub): **(1332, −522, 128, 4)**, centre y −524. Outside blocker on the drone body:
   128 × 164 centred at (1396, −524).
7. Links: gap → [upper (Kastrull) hull, lower (drone) hull]. Drone gap 21 (centre y −572.5 <
   −524) gets the lower hull and is reordered to [lower docking hull, hull 125]; Kastrull gap
   466 (centre y −479.5 > −524) gets the upper hull: [hull 599, upper docking hull].
8. `on_dock` `1` from the drone port, then from 523. During loading no server event. The
   drone's `state_out` circuit (delay/not/and → `set_state`) then sees `1` each tick.

### 18.2 Humpback top hatch, test mode, no outpost

Hatch 454 (`dockinghatch`): no partner → every tick `state_out` = `0` (wired to hatch 394's
`set_state` → the top hatch stays closed) and `proximity_sensor` = `0`. Pressing the nav
terminal's docking button sends `1` on `toggle_docking` → `toggle` with value `1` → want
docked; no adjacent port within (64, 200) → nothing happens (no effects, no sound).

### 18.3 Undocking the drone (drone nav terminal button)

The drone port (joint owner) receives `toggle` `1` from the nav terminal (sender = pilot):
want = false ≠ docked → undock: drone `OnSecondaryUse` (undock sound), maps cleared, door
waypoints unlinked, links cleared, `on_undock` from the drone port, drone sub waypoints
re-enabled; then the Kastrull port undocks itself (second undock sound, `on_undock` from 523,
**[server]** event for 523); then the drone port removes door body, drops its wire (grids split
at the next power rebuild), removes the weld joint, both hulls (water inside them is lost), the
gap, the edges and the blocker; **[server]** event for the drone port. Cooldown 0.1 s blocks
re-toggling for 6 ticks. Gaps 21 and 466 are room-to-outside again: if hatch 7 or 467 is open,
the sub floods through it.

### 18.4 Soft docking with a 50 px gap

Two dynamic subs at rest, P (mass m1) and Q (m2 = 3·m1), anchors 50 px apart along +y (d = (0,
0.5) m). Tick 1: rel = 0, want = (0, 1) → v(P) += (0, 1)·0.75 = (0, 0.75) m/s, v(Q) += (0,
−1)·0.25 = (0, −0.25) m/s: relative closing speed 1 m/s; the distance joint (1 Hz) adds its
pull in the physics step. Every later tick re-sets the relative velocity to 1 m/s toward each
other (plus the joint), so after about 0.5 s the anchors are within 4 px and the port locks; if
not within 1 s, the lock moves P's body (lighter) by the remaining difference.

## 19. Edge cases and quirks (reproduce)

1. Adjacent-port search does not skip docked ports: a third port near a docked pair can be
   chosen, and docking to it steals it from its partner (the old partner still believes it is
   docked; only its sub-level maps differ). Only "already docked to that sub" is refused.
2. The joint owner's docking state stays 0.5 until locked, the partner's rises to 1 at once.
3. Hull creation failure (no adjacent hull, > 100 px) leaves the subs welded with no passage;
   the next lock attempt does not retry (lock runs once).
4. Undocking always runs the partner's undock **with** effects: both ports play the undock
   sound even for an effect-less undock (flip, linked-sub placement undocks only when docked).
5. Vertical mid correction grows the lower hull downward; the two hulls overlap by the 5 px
   expansions (14 px in §18.1).
6. Connected sets of subs not taking part in a dock are stale until their next sub update
   (within the same tick, item updates that run before the sub stage see the old set).
7. Programmatic outpost docking places the sub `DockedDistance` (unscaled, 172 px) below the
   outpost port while the joint wants 86 px: the soft phase pulls the subs together and, after
   1 s, the lock moves the lighter sub (the outpost is static, so the sub moves).
8. A port with a partner but not docked re-docks every tick (client read edge case).
9. `set_active` is a full alias of `set_state` (value `0` undocks, anything else docks). Any
   other connection keeps the wanted state equal to the current one, so it does nothing (§10).
   The multiplayer-client campaign check and the cooldown are tested first, so they never change
   this.
10. The door search uses item positions in local space, not world; doors of another
    orientation in the same sub only.

## 20. Test plan

Hand-written fixtures: two minimal subs (one hull each, a hatch door with its gap, a vertical
port item with `DockingPort IsHorizontal="false" DistanceTolerance="64,200" DockedDistance="172"`,
scale 0.5, `PowerTransfer`, `Wire`, a junction box), and a horizontal variant.

1. Door search (§2.2): nearest-in-y within half width; linked door always accepted; equal
   distances: later item wins.
2. `dir` rules (§4.1) in order: forced, partner forced, kept, own door, partner door, relative
   position, sub-relative position.
3. Adjacent search (§3): tolerances, non-interactable penalty, tie order, docked ports not
   skipped.
4. Dock/lock state machine: soft phase velocity nudge numbers (§6.1, masses 1:3, static
   partner), lock at < 4 px or at 1 s, mass-based move, outpost rule, effects only when
   `ApplyEffectsOnDocking`.
5. Hull geometry (§8.1/§8.2) on the fixture and on the §18.1 numbers (install test
   `#[ignore]`: load Kastrull, check R0/R1/gap/blocker exactly); failure paths (> 100 px, no
   hull).
6. Gap links and door-gap relinking order; undock restores room-to-outside; "disable rechecks"
   stays set.
7. Power: grids merge after lock, split after undock (power solver test with a battery in one
   sub, a light in the other).
8. Signals: `state_out`/`proximity_sensor` every tick; `on_dock` order (owner first) and only
   when entering the locked phase; `on_undock` from both ports; late `on_undock` from
   `WasDocked`; cooldown 0.1 s.
9. Outpost prompt logic in multiplayer (sender-less signal, ask/yes/no) — unit test of the
   decision function.
10. Network event bytes: docked bit, id, locked bit; client read path re-creates the same
    geometry.
11. Entity ids: docking does not change the next free id (freed ids).
12. `SetPosition` moves docked chains; static partner undocked.
13. Parity scene (`abyssal-parity`): Kastrull + drone at load, 600 ticks, compare sub positions,
    hull water/pressure across the docking gap with the hatch opened.

## 21. UNVERIFIED (running game only)

- None of the rules above depend on unknown code. The parity scene (§20 item 13) needs
  recordings from the running game (sub positions and docking-hull water per tick) to confirm
  that Abyssal's joint solver reproduces the soft docking motion; record with the original's
  debug draw on and the `docking` scenario in test mode.

## 22. Decisions for the user

None.

## 23. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/DockingPort.cs` — status
  `studying`, source `reference`: "Docking ports: door search, adjacent search, direction rules,
  soft/locked phases, nudge, lock with mass-based move, wire power bridge, docking hulls/gap/
  edges/outside blocker geometry, gap relinking, undock, signals, cooldown, outpost prompt,
  flip, save. (spec: docs/specs/docking-port.md §1–§13, §16–§19)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/DockingPort.cs` — status `studying`, source
  `reference`: "Overlay drawing by docking state, convex hulls, client event read, auto-dock
  prompt answer write. (spec: docs/specs/docking-port.md §8, §12, §14)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/DockingPort.cs` — status
  `studying`, source `reference`: "Server event write (docked, partner id, locked), prompt
  answer read with permission check. (spec: docs/specs/docking-port.md §12)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs` — append: "Connected docking
  ports, DockedTo, connected set refresh, SetPosition moving docked subs, CalculateDockOffset,
  docked borders. (spec: docs/specs/docking-port.md §4.2, §11)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/LinkedSubmarine.cs` — append: "Port choice
  and docked placement of linked subs. (spec: docs/specs/docking-port.md §2.4)"

## 24. Implementation status (Abyssal)

Implemented from this spec only (2026-12-21) in `crates/abyssal-sim/src/sim/docking/`
(`rules.rs` pure rules, `placement.rs` load-time placement, `mod.rs` the ECS part), with
small hooks in `physics.rs` (docking joints, sub fixtures, edge and static bodies, connected
buoyancy), `submarine.rs` (placeholder `linkedto`/`originalmyport`, `docked_at_load`),
`sim/items.rs` (`Part::Docking` slot: update and signals in component order),
`sim/effects/props.rs` (`docked` for the lights' conditionals) and the nav terminal
(`Simulation::docking_assist`, `press_docking_button`; HUD docking box in
`abyssal-ui/src/hud/machines/steering.rs`, model in `view/machines.rs`).

Done: §1.1 data (prefab then saved element); §2.2 door search and the discarding of linked
hulls/gaps; §2.3 post-load hooks (wire locked, hidden, dropped with a free end; docking to
linked ports); §2.4 linked-sub port choice and placement on the records (step 4 fallback
below the parent uses hull bounds as the docked borders), dock + lock without effects in
`Simulation::new`; §3 adjacent search; §4.1 direction rules 1–8; §4.2 offset; §5 dock (steps
1–8, 10–11, 14); §5.1 both joints; §6 update (late `on_undock`, cooldown, state lerps,
`state_out`, `proximity_sensor`, soft phase nudge §6.1 / lock at < 4 px or 1 s, door body
sync); §7 lock (direction, `OnUse` effects with `ApplyEffectsOnDocking`, mass/outpost move,
wire §7.1, weld, `on_dock` owner first); §8.1/§8.2 hull geometry (exact §18.1 numbers),
hull/gap/edge/door bodies, §8.3 gap links and door-gap relinking with "disable hull
rechecks" (a `NoRecheckGaps` set; other gaps re-link after every hull change, `hull-water.md`
§4.4); §9 undock (effects, maps, links, `on_undock` from both, partner undock with effects,
wire drop, joint/hulls/gap/edges/blocker removal); §10 signals (`toggle`, `set_state`,
`set_active`; cooldown; single player only); §11 `DockedTo` and connected sets (buoyancy
sums water and volume over the connected dynamic subs); §14 lights (`docked` property).
Sounds and sparks come from the port's `OnUse` / `OnSecondaryUse` effects (`world-audio.md`
§6.7 via the effect hooks).

Ids: each docking hull (hull 0, then hull 1, §8.1 step 7) and then the gap take an id and
free it at once, keep it as their `GameId` outside the id index (so all three carry the same
first free id and occupy none), and the gap draws its glow phase (`hull-water.md` §11;
`water::runtime_gap_identity`, 2026-12-21). The hulls' ids were missing until 2026-12-21:
characters in a docking hull were reported in no hull, so the HUD showed the pressure warning
in the docking corridor. Deviations: the docking hulls are not drawn (the static scene holds only loaded hulls). The outside blocker (§8.5) is
a fixture with mask Character instead of a veto in the sub-body handler (every other pair is
vetoed there, so the result is the same). Connected sets are recomputed for all subs on every
dock/undock (§19 quirk 6's one-tick staleness of third subs is not reproduced). The nav
terminal's docking sources are found by walking `toggle_docking` forward through items'
non-power outputs (inactive relays are not checked).

§10 vs §19 quirk 9 (settled 2026-12-21 from the reference): §10 is right. Connections other
than `toggle`, `set_state` and `set_active` do nothing; the old quirk 9 text was wrong and has
been rewritten. The code already follows §10; no change.

Not yet (hooks): waypoints (§6 step 6, §7 step 5, §9 steps 4, 7: AI), network events and the
outpost prompt (§10, §12), `SetPosition` moving docked chains and `CalculateDockOffset`
(§11), flipping (§13), the overlay sprite and client convex hulls (§8 step 9, §14), camera
shake (§5 step 9), connection panels locked in outpost levels, campaign callers (§15),
saving `WasDocked`. The viewer draws every sub at its own position (2026-12-21,
`world-rendering.md` §15), so an undocked drone is drawn where it drifts; the docking hulls
created at run time are still not drawn.

Tests: unit tests in `docking/rules.rs` (§2.2, §3, §4.1, §6.1, §8.1/§8.2 incl. §18.1 and the
failure paths, §8.3 orders); `crates/abyssal-sim/tests/docking.rs` (soft phase and lock, exact
vertical geometry, power bridge, undock, signals incl. `on_dock` order, cooldown, late
`on_undock`, hull creation failure with the subs welded, water flowing between docked subs);
ignored install test `tests/docking_install.rs` (Kastrull + drone placed at (1428, −733),
docked and locked at load with the §18.1 hulls and gap, weld holds, undock and redock;
Remora + drone docked at load).

**Client drawing (2026-12-21):** the docking hulls and the lock's convex hulls (§8.1 step 9,
§8.2 step 10: zero-width segments from the locking port to its partner along the port's
two edges, 1 px wide in Abyssal) that exist when the view builds its scene (subs docked at
load, outposts at round start) join the static scene: light-map hull fill (black ambient),
hull water from the simulation, light shadows and LOS (`view/scene.rs` `add_docking`,
`Simulation::docking_drawing`). The port lights follow the simulation (`<IsActive>` on
`docked`, `light-component.md`). The HUD finds docking hulls for oxygen and the pressure
warning. Not done: hulls and convex hulls created or removed while the view runs (docking
and undocking during play) are not added to or removed from the scene.

# Doors (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the `Door` item
component as it runs in the simulation: its state, how the open amount animates every
tick, how it drives its linked gap and its physics body, how signals, characters, status
effects, welding and damage change it, what happens when it breaks, how it pushes
characters out of the doorway, the hooks it offers to lighting, AI, docking and
networking, and what is saved. The per-tick **order** of the item update relative to the
rest of the world is owned by `game-loop.md` (§2, §3.3); water formulas belong to
`hull-water.md`; body and fixture mechanics to `physics.md`. This spec refers to them.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§21 says how).
Drawing of the door leaf and of the welded/broken overlays belongs to
`map-entity-prefabs.md` §4.8; the door's light-blocking convex hulls to
`world-rendering.md` §4.7. Both appear here only as hooks.

Related: `game-loop.md` (§2 tick, §3.3 item update, §3.4 condition, §6.3 signals, §9
network), `hull-water.md` (§4.2 gap orientation and `AutoOrient`, §4.4 re-link, §4.5
docking gaps, §4.6 gap open setter, §4.7 overlaps), `physics.md` (§2 filtering, §3.3 sub
body, §3.5 door body, §3.11, §4.5 contacts, §6.5 hidden coordinates),
`submarine-format.md` (§3.3.3 door state at load, §4.4 ids of created gaps, §6.2 door →
gap relation), `map-entity-prefabs.md` (§4.8 door sprites), `world-rendering.md` (§4.7
convex hulls), `power.md` (§5.3: doors have no power connection).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/Items/Components/Door.cs` (state, properties and their defaults, item-loaded and
  map-loaded hooks, linked gap lookup/creation/refresh, update, broken update, enable/
  disable body, signal input, interaction entry points, pushing characters, other subs in
  the doorway, window test, removal)
- `C/Items/Components/Door.cs` (single-player/client state change with prediction,
  failure feedback, network read, convex hull refresh trigger; drawing only as a hook)
- `V/Items/Components/Door.cs` (dedicated-server state change, network write)
- `S/Items/Components/Holdable/Pickable.cs` (picking base, network write prefix)
- `S/Items/Components/ItemComponent.cs` (component load/save, `UpdateBroken`,
  `UpdateWhenBroken`, correction delay)
- `S/Items/Item.cs` (component update loop with the broken branch; condition setter
  with the weld-absorbs-damage rule)
- `S/Items/Components/Repairable.cs` (`condition_out` signal: always active, sent from
  both the normal and the broken update)
- `S/Map/Gap.cs` (`Open` setter, `ConnectedDoor`, `PassAmbientLight`, `AutoOrient`,
  `IsRoomToRoom`)
- `S/Map/SubmarineBody.cs` (door "outside" fixture on the sub body)
- `S/Map/Submarine.cs` (`RectsOverlap`, loaded subs, docked subs, borders)
- `S/Items/Components/DockingPort.cs` (door discovery, mirror door body, door gaps when
  docked — hooks)
- `S/Items/Components/Holdable/RepairTool.cs` (success roll, `OnUse`/`OnSuccess`
  effects on the hit item each tick of use)
- `S/StatusEffects/StatusEffect.cs` (target matching by tag, property effects added as
  value × dt unless `setvalue`/`disabledeltatime`)
- `S/Characters/Character.cs` (held items used once per tick while the input is held)
- Farseer 3.5 (`Libraries/Farseer Physics Engine 3.5/Dynamics/`: `Fixture.cs`,
  `Body.cs`, `Contacts/Contact.cs`, `ContactManager.cs`, `World.cs`): sensor switch,
  contact re-enable order in a step
- `S/Map/ISpatialEntity.cs` (sight through door windows — hook)
- `S/Map/Hull.cs`, `S/Map/WayPoint.cs`, `S/Characters/AI/PathFinder.cs`,
  `S/Characters/AI/IndoorsSteeringManager.cs`, `S/Characters/AI/AIController.cs`,
  `S/Characters/AI/EnemyAIController.cs`, `S/Characters/AI/Wreck/WreckAI.cs`,
  `S/Map/Creatures/State/DefendWithPumpState.cs`, `V/Networking/RespawnManager.cs`,
  `S/Map/Outposts/OutpostGenerator.cs`, `S/Map/Outposts/OutpostModuleInfo.cs`
  (readers and writers named in §14)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (property defaults,
  attribute application order, save rule)
- `S/Networking/NetConfig.cs` (maximum body velocity)
- Install data: `Content/Items/Door/doors.xml`, `Content/Items/Alien/alienitems.xml`,
  `Content/Items/Shipwrecks/wreckeditems.xml`, `Content/Items/Tools/tools.xml`
  (weld/cut effects), `DLC/Home & Harbor/Content/Items/Door/DescendantDoors.xml`, and
  the 301 `.sub` files (measurements in §2.5, §17).

## 1. Units, time, stages

- **Lengths**: display units (px) unless "sim" is said; 100 px = 1 sim unit
  (`physics.md` §1.1). **Y points up.** A rect is `(X, Y, W, H)` with `Y` the **top**;
  bottom = `Y − H`. Item and gap rects are in the submarine's hidden coordinates
  (`physics.md` §6.5, `hull-water.md` §1).
- `Rect.Center` of an integer rect = `(X + W/2, Y − H/2)` with **(int)** halves; marked
  "(int)" where it matters.
- **dt**: the item update runs with dt = `f32(1/60)` = 0.016666668 s every tick (no
  throttling for items, `game-loop.md` §3.3). All door arithmetic is `f32`.
- **Open amount** (`open state`) is a number in `[0, 1]`: 0 = fully closed (leaf covers
  the doorway), 1 = fully open. **Open flag** (`isOpen`) is the logical target.
- **Authority** = single player or server (not a multiplayer client), as in
  `game-loop.md` §2.

### 1.1 Where each part runs (`TickSet`, `crates/abyssal-sim/src/sim/schedule.rs`)

| Part | Stage |
|---|---|
| Door update (§4): timers, animation, gap open write, push, other-sub check, body flag, `state_out` | `TickSet::Items` (item list order) |
| Gap reads the open amount written by the door | `TickSet::Gaps` of the **next** tick (gaps run before items) |
| Broken update (§7.1) | `TickSet::Items` (component loop broken branch) |
| Signal input `toggle` / `set_state` (§5.2) | inside the sender's update, usually `TickSet::Items`; deferred signals in `TickSet::Deferred` (`game-loop.md` §6.3) |
| Character interaction: click, crowbar (§5.3) | `TickSet::Characters` |
| Status effects writing door properties (§5.5) | wherever the effect applies (`TickSet::StatusEffects` for delayed/duration effects, `Characters` or `Items` otherwise) |
| Body enable flag / sensor flag take effect | `TickSet::Physics` of the same tick |
| Push impulses and limb teleports (§9) | applied in `TickSet::Items`, integrated in `TickSet::Physics` |
| Hatch floor refresh (§4.5) | flagged in `TickSet::Items`, used in `TickSet::Animation` |
| Network event read (MP client, §16) | `TickSet::NetworkApply` |
| Network event write (server, §16) | `TickSet::NetworkWrite` |
| Item-loaded and map-loaded hooks (§3) | load, not a tick |

### 1.2 Constants

| Name | Value | Meaning |
|---|---|---|
| Default opening speed | 3.0 /s | `OpeningSpeed` default (open amount per second) |
| Default closing speed | 3.0 /s | `ClosingSpeed` default |
| Default toggle cooldown | 1.0 s | `ToggleCoolDown` default |
| Stuck/jammed failure cooldown | 1.0 s | cooldown set after a failed toggle of a stuck/jammed door |
| Stuck reduction on open | 30 | `stuck` points removed each time the door opens |
| Stuck range | 0..100 | clamp of `Stuck` |
| Stuck "welded" threshold | ≥ 99 | sets the welded flag |
| Stuck "free" threshold | ≤ 0 | clears the welded flag |
| Push threshold (single player, MP client) | open amount < 0.9 | pushing starts while closing |
| Push threshold (dedicated server) | open amount < 0.1 | latency leeway |
| Push impulse, away from the door | 2.0 (sim, N·s) | per body per tick |
| Push impulse, along the door while closing | 1.0 (hatch: +x; door: −y) | 0 while the open flag is set |
| Push max body velocity | 64 sim/s | `NetConfig` max physics body velocity |
| Limb teleport distance, hatch | 2.0 × closed thickness | §9 |
| Limb teleport distance, door | 1.2 × door thickness | §9 |
| Push stun | 0.2 s | not within 1 s after the door was last seen broken |
| Damage sound cooldown | 0.5 s | client sound only |
| Repair threshold to un-break | > 50 % | condition % × max(repair condition multiplier, 1) |
| Door body density / friction | 1.5 / 0.5 | interior static body |
| Outside fixture density | 5 | on the sub body (`physics.md` §3.3) |
| Client prediction reset | 1.0 s | `CorrectionDelay` |
| Failure shake (client) | 5 px for 1.0 s | visual only |
| Window test perpendicular margin | 10 px | §11 |
| Hull-pathing closed-door test | open amount < 0.1 | §14 |
| Pathfinder door node penalty | × 10 | §14 |

All "Matches original behaviour" constants; Abyssal reproduces them exactly.

## 2. Data

### 2.1 Prefab-only attributes (component element in the item XML)

Read once when the component is constructed; not saved per instance.

| Attribute | Type, default | Meaning |
|---|---|---|
| `horizontal` | bool, false | **Hatch**: the leaf lies horizontally and characters pass vertically. false = vertical **door**. |
| `canbepicked` | bool, false | allows forcing (crowbar picking) |
| `autoorientgap` | bool, false | the linked gap may re-orient itself (`hull-water.md` §4.2) |
| `window` | rect `"x,y,w,h"`, `0,0,0,0` | window on the leaf in **unscaled sprite pixels** relative to the leaf's top-left (y negative = down). Empty = no window. |
| `hasintegratedbuttons` | bool, false | a character can operate the door by interacting with it directly |
| `togglewhenclicked` | bool, true | an interaction toggles the door (otherwise it only emits `activate_out`); saved anyway because it is editable (§17) |
| `impassable` | bool, false | characters and items never pass (ducts): the body stays solid when open (§8) |
| `shadowscale` | vec2, `1,1` | client: scale of the shadow-casting area (hook, `world-rendering.md` §4.7) |
| `updatewhenbroken` | bool, false | generic component flag; with true the broken branch (§7) never runs. No vanilla door sets it. |
| children `<Sprite>`, `<WeldedSprite>`, `<BrokenSprite scale fade>` | — | the `<Sprite>` is the **leaf**; its size × item scale is the door body size (§3.1). Others: drawing only. |

The allowed inventory slots are cleared: a door can never be picked up into an inventory.

### 2.2 Instance properties (may come from the `.sub`/save, §17)

| Property | Type, default | Saved | Notes |
|---|---|---|---|
| `IsOpen` | bool, false | always (editable) | setter sets the open flag **and** the open amount to 1/0 at once (no animation) |
| `OpeningSpeed` | f32, 3 | always (editable) | per second |
| `ClosingSpeed` | f32, 3 | always (editable) | per second |
| `ToggleCoolDown` | f32, 1 | always (editable) | §5.4 |
| `Stuck` | f32, 0 | if ≠ 0 | weld amount 0..100, setter rules §6.1 |
| `IsStuck` | bool, false | if true | welded flag; instance value always used |
| `ToggleWhenClicked` | bool, true | always (conditionally editable) | see §2.1 |
| `UseBetweenOutpostModules` | bool, true | always (editable) | outpost generation (§14); instance value always used |
| `BotsShouldKeepOpen` | bool, false | always (editable) | AI (§14); instance value always used |
| `ShouldBeOpen` | bool | never | write-only helper for status effects (§5.5) |
| Pickable base: `PickingTime`, `CanBePicked`, `Msg`, ... | — | per base rules | interaction (§5.3) |

### 2.3 Runtime state (not saved)

| Field | Initial | Notes |
|---|---|---|
| open flag `isOpen` | false (then `IsOpen` from data) | logical target |
| open amount `openState` | 0 (then from `IsOpen`) | clamped `[0, 1]` by its setter |
| previous open amount | 0 | set by every write of the open amount (client HUD only) |
| predicted state | none | MP client only (§5.6) |
| prediction reset timer | 0 | MP client only |
| toggle cooldown timer | 0 | decreases by dt every update, never clamped (may go far negative) |
| last user | none | character of the last accepted toggle |
| damage sound cooldown | 0 | decreases by dt every update |
| last broken time | 0 | game time (s, f64) of the last update in which the door was broken (§7) |
| broken flag `isBroken` | condition ≤ 0 at map load | §7 |
| jammed flag `isJammed` | false | set by AI/events only (§6.3) |
| door rect | §3.1 | leaf rect, recomputed by the client when convex hulls refresh |
| body | §3.1 | static rectangle |
| outside fixture | none until the sub body is built | §3.3 |
| linked gap | none until first access (§3.4) | |
| `CanBeWelded` | true | plain field; no vanilla code sets it false |

### 2.4 Derived predicates

- **Closed** = not open flag. **Fully open** = open flag and open amount ≥ 1.
  **Fully closed** = not open flag and open amount ≤ 0.
- **Has window** = window rect not empty.
- **Can be traversed** (AI) = not impassable and (broken or open flag).
- **Convex-hull orientation** = with `autoorientgap` and a linked gap: the opposite of the
  gap's orientation; otherwise the door's own `horizontal`.

### 2.5 Vanilla prefabs (install, measured)

All vanilla doors: item scale 0.5 in the prefab; component `<Sprite>` sizes below are
unscaled. Every one has inputs `toggle`, `set_state` and output `state_out`; the
submarine doors (`door`, `windoweddoor`, `hatch`, `doorwbuttons`,
`windoweddoorwbuttons`, `hatchwbuttons`, `smalldoor`) also have `condition_out`
(driven by `Repairable`, not by the door) and `activate_out`.

| Identifier | Kind | Leaf sprite | Health | Speeds (prefab) | Notes |
|---|---|---|---|---|---|
| `door` | door | 42×416 | 100 | 3/3 | crowbar picking 7.5 s, `Repairable` |
| `windoweddoor` | door | 50×416 | 100 | 3/3 | window `0,-76,50,153` |
| `hatch` | hatch | 256×38 | 100 | 3/3 | |
| `doorwbuttons` | door | 42×416 | 100 | 3/3 | integrated buttons, id card or crowbar (optional) |
| `windoweddoorwbuttons` | door | 50×416 | 100 | 3/3 | window + buttons |
| `hatchwbuttons` | hatch | 256×38 | 100 | 3/3 | buttons |
| `smalldoor` | door | 42×128 | 100 | 3/3 | |
| `ductblock` | hatch | 64×64 | (item default) | 3/3 | `impassable`, `autoorientgap`, picking 3 s, no `condition_out`/`activate_out` |
| `alien*` (8 kinds) | both | 30–431 | 1000–10000 | 3/3 | `OnPicked` effects set `ClosingSpeed` 0.1 after 5 s and 3 after 9 s (§5.5); picking 45–120 s |
| `endruinheavydoor*` | both | 256×1024 / 1024×256 | 1000 | 3/3 | scale 1.0 |
| `*wrecked` (6 kinds) | both | as above | 75 | **1**/3 | wrecks |
| DLC `descendant*` (11 kinds) | both | 64–84 wide | 100/200 | heavy: 1.5/1.5 | variants of the vanilla doors |

`.sub` files (301): 2 777 `Door` elements. Saved `OpeningSpeed`: 3 (1 801), 5 (776),
1 (181), 1.5 (15), 2 (4); `ClosingSpeed`: 3 (2 758), 1.5 (15), 2 (4); `ToggleCoolDown`
1 (2 775), 0 (2); `IsOpen="True"` 68; no `Stuck`/`IsStuck` anywhere; item instance
scale 0.5 for 2 750, others 0.3–2. Typical item rects: doors 24×208, hatches 128×49,
duct blocks 32×32. Instance values override the prefab (e.g. 354 `doorwbuttons` open at
speed 5).

## 3. Load-time setup

Load order is owned by `submarine-format.md` §4–§6; the door's steps are:

1. **Construction** (prefab): read §2.1, set the component active (it is always in the
   item's updateable list; the item never deactivates while it has a door), register in
   the global door set.
2. **Instance attributes** (§17): applied in the XML attribute order of the saved
   element (`IsOpen` sets the open amount at once).
3. **Item-loaded hook** (§3.1): door rect and interior body.
4. **Sub body built** (§3.3): outside fixture.
5. **Map-loaded hook** (§3.4): linked gap, broken state.

### 3.1 Door rect and interior body (item-loaded hook)

With `s` = item instance scale, `(sw, sh)` = leaf sprite size (unscaled), `R` = item
rect:

- door rect `D`:
  - `D.W = (int)(sw · s)`, `D.H = (int)(sh · s)`;
  - `D.X = R.Center.X − (int)(sw / 2 · s)`;
  - `D.Y = R.Y − R.H/2 (int) + (int)(sh / 2 · s)`.
- Body: static rectangle `max(D.W, 1) × max(D.H, 1)` px (converted to sim), radius 0,
  density **1.5**, friction **0.5**, category **Wall**, collides with **Character, Item,
  ItemBlocking, Projectile** (`physics.md` §2.3), created without searching new
  contacts, user data = the item.
- Body position (no contacts) at `(D.Center.X, D.Y − D.H/2 (int))`, rotation 0, in hidden
  coordinates.

So the body is the **leaf** size, not the item rect: a `door` (rect 24×208, leaf
42×416 × 0.5) gets a 21×208 body centred on the rect centre; a `hatch` (rect 128×49,
leaf 256×38 × 0.5) gets 128×19 centred at `R.Y − 24` (rect centre `R.Y − 24.5`). The
body never changes size while the door moves; it is only switched on/off (§4.5) or made
a sensor (§7). A missing `<Sprite>` makes the original crash here; Abyssal reports the
item as broken content (§18).

Moving the item (load-time move by the hidden position, flips, editor) moves the body by
the same amount (`physics.md` §6.5); clients also refresh convex hulls.

### 3.2 Worked example: `doorwbuttons` at rect `(-10, 112, 24, 208)`, scale 0.5

`R.Center.X = -10 + 12 = 2`; `D.W = 21`, `D.H = 208`; `D.X = 2 − (int)10.5 = −8`;
`D.Y = 112 − 104 + 104 = 112`. Body 21×208 px = 0.21×2.08 sim at
`(D.X + 10, 112 − 104) = (2, 8)` px = `(0.02, 0.08)` sim.

### 3.3 Outside fixture (when the sub body is built)

For every item of the submarine with a door (global item list order, `physics.md` §3.3
step 3): a rectangle fixture on the **submarine body** with the interior body's width
and height, density 5, centred at the item's position (rect centre; X mirrored when the
sub is flipped), category and mask = the sub body's. It lets things outside the hull
(level walls, other subs, creatures) collide with a closed door that sits in the hull
boundary. Its mask is switched between the sub body's mask and **None** by the door
(§4.5, §7); at creation it is the sub mask regardless of the door state, corrected by the
first door update.

### 3.4 Linked gap (map-loaded hook)

Accessing the linked gap the first time (normally in the map-loaded hook):

1. Take the **first gap in the item's link list** (`linked` attribute order,
   `submarine-format.md` §6.1).
2. If there is none, **create** a gap with the item's rect, horizontal = **not** the
   door's `horizontal` (a vertical door makes a horizontal gap), in the item's
   submarine; add it to the item's links; disable it if the item is disabled. Its id is
   assigned as in `submarine-format.md` §4.4; its hulls are linked by its constructor
   (`hull-water.md` §4.3, §4.4). Never happens in vanilla subs.
3. **Refresh** the gap: copy the item's layer; set the gap's connected door to this door;
   if `autoorientgap`, run `AutoOrient` (`hull-water.md` §4.2; it does not re-link);
   set the gap's `open` = 1 if broken else the open amount (setter of `hull-water.md`
   §4.6); set "passes ambient light" = has window.

Because the getter itself refreshes when it first finds/creates the gap and the
map-loaded hook then refreshes again, the refresh runs **twice** on that first access
(`AutoOrient` twice; idempotent; derived).

Then the map-loaded hook:

4. **[client]** create the convex hull (and a second one for a window), enabled unless
   the item is disabled, and refresh them (hook).
5. Broken flag = condition ≤ 0 (set directly, no network event). If broken, run
   **disable body** (§7.2) — which also forces the open flag and amount to closed/0 and
   the gap to 1.

The final hull links of the door gap come from the end-of-load global re-link
(`hull-water.md` §4.4), after the re-orientation in step 3.

## 4. Per-tick update (`TickSet::Items`)

Runs for every door item in item list order while the item's condition > 0 (or the door
updates when broken); at condition ≤ 0 the broken update (§7.1) runs instead.

### 4.1 Steps

1. **[client]** Shake animation and HUD refresh (hooks).
2. Toggle cooldown timer −= dt; damage sound cooldown −= dt.
3. **Broken**: if the broken flag is set: last broken time = game time; **[authority]**
   if condition % × max(repair condition multiplier, 1) > 50, clear the broken flag
   (§7.3). **Stop** (no animation, no gap write, no `state_out`).
4. **Animate** (§4.2) unless the door is open **and** stuck or jammed. When it animates:
   write the gap's open amount (§4.3) and compute *closing* = open amount strictly
   between 0 and 1 **and** the target is "closed".
5. If *closing*: push characters (§9) when the open amount < push threshold
   (0.9 single player / MP client, 0.1 dedicated server); then the other-sub check
   (§10), which may set the open flag back to true.
   Else: update the body and outside fixture (§4.5).
6. Send `state_out` = `"1"` if the open flag is set, else `"0"` (§5.2). Always the real
   flag, never the client prediction.

### 4.2 Open amount animation

Target = predicted state if one exists (MP client only), else the open flag.

`open amount ← clamp(open amount + dt · (target ? OpeningSpeed : −ClosingSpeed), 0, 1)`

Integration is plain `f32` addition of `dt · speed` each tick; the clamp happens in the
setter. Ticks needed for a full swing at dt = `f32(1/60)` (computed in `f32`):

| Speed | `dt·speed` (f32) | Ticks 0→1 | Ticks 1→0 | Note |
|---|---|---|---|---|
| 5 | 0.083333336 | 13 | 13 | tick 12 lands on 0.99999988, so one more tick |
| 3 | 0.050000004 | 20 | 20 | |
| 2 | 0.033333335 | 30 | 30 | |
| 1.5 | 0.025000002 | 41 | 41 | tick 40 = 0.99999958 |
| 1 | 0.016666668 | 61 | 61 | tick 60 = 0.9999997 |
| 0.1 | 0.0016666668 | 601 | 601 | alien doors after forcing |

With a predicted state (MP client): the prediction timer −= dt after the step; at ≤ 0
the prediction is dropped.

A door that is open and stuck or jammed keeps its open amount and does **not** write the
gap that tick (the gap keeps the last value). A closed stuck/jammed door still animates
toward 0.

### 4.3 Gap open amount

Every animating tick: gap `open` ← open amount (the "1 if broken" alternative cannot
apply here because broken doors stopped at step 3). The gap's setter
(`hull-water.md` §4.6) ignores NaN, clamps, restarts the gap's opened timer when the
value rises, and marks overlaps dirty when it changes by more than 10⁻⁴. The gap uses
the value in the **next** tick's `TickSet::Gaps` (gaps run before items), subject to its
own throttling (`hull-water.md` §5.1).

Water flow through the door gap therefore scales with the open amount: room-to-room
flow linearly via the pressure distribution speed, room-to-outside inflow with open²
(`hull-water.md` §7, §8.1).

### 4.4 While closing

Only when *closing* (step 4). See §9 (push) and §10 (other subs). Closing from **fully
open** keeps the body in the state it had when fully open (disabled), because the body
is updated only in the non-closing branch: the doorway stays physically passable until
the open amount reaches 0, and characters inside the doorway are pushed out instead.
Closing a door that was interrupted mid-opening keeps the body enabled (it was enabled
while opening).

### 4.5 Body and outside fixture (non-closing ticks)

1. Body enabled = impassable **or** open amount < 1.
2. Outside fixture mask = sub body mask if the body is enabled, else None.
3. If the body went from enabled to disabled this tick and the door is a hatch: every
   character whose world position is at or above the item's world Y (its position, the
   rect centre) and within the item's world rect horizontally (inclusive) gets a
   **floor refresh** flag (`ragdoll.md` §6.1 forced refresh), so it falls through at
   once instead of waiting until it moves; a climber resting on the hatch climbs on
   down (`animation.md` §10 step 9). "Hatch" = `horizontal` true (not the
   convex-hull orientation). The test uses the character's world position (collider
   centre): skipped only when strictly below the item's world Y or strictly outside
   [rect left, rect right]. The refresh is the reset of the last floor-check position
   to (0, 0); it takes effect on the character's next floor update (only in a hull or
   when forced standing, `ragdoll.md` §6.1), and like any position-triggered recompute
   it needs the collider to be more than 0.1 m from (0, 0) in its own sim space.

Resulting timeline (non-impassable door): opening from closed → body enabled every tick
until the open amount reaches 1, then disabled; closing from fully open → disabled until
the open amount reaches 0, then enabled on that tick. Impassable doors: body always
enabled, outside fixture always solid (except while broken, §7.2).

Body enable/disable is not a sensor change: a disabled body has no proxies and is
invisible to raycasts and contacts (`physics.md` §4.6); enabling it again creates proxies
and finds contacts in the next step.

### 4.6 Worked example: open and close with default speed (single player)

Door closed, open amount 0, body enabled. A button sends `toggle` "1" during the item
update of tick 0 (the button is earlier in the item list than the door, §5.2).

| Tick | Event | Open amount after step | Gap `open` written | Body | Push |
|---|---|---|---|---|---|
| 0 | flag → open (cooldown 1 s) | 0.050000004 (door updates after the button) | 0.05 | enabled | — |
| 1 | | 0.10000001 | 0.10 | enabled | — |
| 18 | | 0.9500002 | 0.95 | enabled | — |
| 19 | | 1.0 | 1.0 | **disabled**, outside fixture None | — |
| 60 | `toggle` "1" (cooldown passed) → flag closed | 0.95 | 0.95 | disabled (closing) | no (≥ 0.9) |
| 61 | | 0.9 (`f32(0.9)` exactly) | 0.9 | disabled | no (not < 0.9) |
| 62 | | 0.85 | 0.85 | disabled | **yes** |
| 77 | | 0.0999998 | 0.10 | disabled | yes |
| 78 | | 0.0499998 | 0.05 | disabled | yes |
| 79 | | 0 (sum −2.16·10⁻⁷ clamped) | 0 | **enabled**, outside fixture solid | no (not closing) |

(Tick 0 assumes the door's own update happens after the signal in the same tick; if the
door is earlier in the item list, every row moves one tick later.) The gap sees 0.05 in
tick 1's gap stage, and so on. On a dedicated server pushing would only happen on ticks
77–78 (open amount < 0.1).

## 5. State changes

### 5.1 Set state (authority)

`set state(open, from network, send network message, forced)`:

1. Ignore if **welded** (`IsStuck`) — single player also ignores it only when not from
   the network — or if `open` equals the open flag (with a prediction on an MP client:
   also when the prediction already equals both).
2. Set the open flag. The open **amount** is not touched; the update animates it.
3. **[single player / MP client applying a local change]** stop any character's
   picking (crowbar forcing) of this door; play the interaction sound unless broken
   (hook: `OnPicked` sound when forced, else `OnOpen`/`OnClose` if the prefab has such
   sounds, else `OnUse`). Single player always takes this path: it runs the client
   build with no network member, so there is no server-side state change at all.
   The dedicated server does **not** stop picking here: a forcing pick in progress keeps
   running (its own cancel checks — aiming, losing interaction range, item removed or
   taken — do not look at the door state) and, when it completes, toggles the door
   **from its current state** (so a door opened by a button meanwhile is closed again),
   unless the toggle cooldown blocks it (§5.3: another user within 1 s → failure).
4. If opening: `stuck ← clamp(stuck − 30, 0, 100)` (written directly, so the welded flag
   is not re-evaluated; it is already false because step 1 passed).
5. Apply the item's `OnOpen` or `OnClose` status effects with dt = 1.0.
6. **[server]** If requested, queue a door network event carrying "forced" (§16).

### 5.2 Signals

Inputs (handled when the signal arrives, synchronously, `game-loop.md` §6.3):

- First: if welded **or** jammed, the signal is ignored silently (no failure feedback).
- Let *was open* = prediction if any (MP client), else the open flag.
- **`toggle`**: value exactly `"0"` is ignored; any other string (including `"0.0"`,
  `"false"`) counts. If the cooldown timer > 0 and the signal's sender (the character
  that started the chain, may be none) differs from the last user → **failure**
  (§5.4). Otherwise cooldown ← `ToggleCoolDown`, last user ← sender,
  `set state(not was open, network message false, send true, forced false)`.
- **`set_state`**: target = value ≠ `"0"`; `set state(target, false, true, false)`. No
  cooldown check, cooldown and last user unchanged.
- **[server]** If the sender is a character and the flag changed, a server log line
  (hook).

Outputs:

- **`state_out`**: `"1"`/`"0"` from the open flag, sent **every tick** in the door update
  (§4.1 step 6) unless broken (step 3 stops before it) — also while stuck or jammed.
- **`activate_out`**: `"1"` when a character's interaction (or `ShouldBeOpen`) passes
  the cooldown and stuck/jammed checks (§5.3), before the state changes; sent even when
  `ToggleWhenClicked` is false.
- **`condition_out`** (submarine doors only) is sent by the item's `Repairable`
  component, not by the door: `Repairable` is always active (nothing ever deactivates
  it), and its broken update runs its normal update, so the signal goes out **every
  tick, also while broken** (then `"0"`). Value: `(int)(condition / (max condition /
  max repair condition multiplier) × 100)` as a decimal string, truncated toward zero
  (vanilla multiplier 1 → integer percent). In vanilla prefabs `Repairable` comes after
  `Door` (and the button lights), so within an item's update `state_out` is sent before
  `condition_out`. Details of `Repairable`: repairable spec.

Consequences:
- A constant non-zero signal on `toggle` from a circuit (sender none, last user none)
  passes the cooldown test every time and **toggles the door every tick**; the open
  amount then dithers around its current value. Reproduce.
- A `toggle` from a circuit within 1 s after a character opened the door by hand fails
  (sender none ≠ last user).
- A door receives the signal during the sender's update; whether its animation step
  sees the new flag in the same tick depends on item list order (`game-loop.md` §6.3).

### 5.3 Character interaction (hooks for the character spec)

Numbers and rules the character/interaction spec must apply:

- **Select** (interact key on a door with access, typically integrated buttons): if
  broken, nothing (handled). If the character has access (below): toggle state with user
  = character, picking time temporarily 0, stop picking.
- **Access**: the item must be interactable by the character, and one of the door's `Picked`
  rules must be met by something in the inventory (`interaction.md` §3.8 "Has access"; a tool in
  the hand gives no access; a door without `Equipped` and `Picked` rules lets everybody in); then: integrated buttons → yes; otherwise yes if no
  controller (button) is connected recursively, else if any connected controller grants
  access.
- **Toggle state** (`ToggleState(action, user)`): if cooldown > 0 and user ≠ last user →
  failure. If `ToggleWhenClicked`: cooldown ← `ToggleCoolDown`. If welded or jammed:
  cooldown ← 1.0, failure. Else: send `activate_out` "1", last user ← user, and if
  `ToggleWhenClicked`: `set state(not (prediction or flag), false, true, forced =
  action is OnPicked)`.
- **Forcing** (crowbar picking): only for doors with required items, and only when the
  character lacks access or the door's required items; the required item (crowbar)
  must be held. When condition < repair threshold (max condition if the item has
  `Repairable`, else 0) and the character meets the repair requirements, the pick
  action is diverted and no forcing happens (details: character/repair spec). After `PickingTime` (vanilla 7.5 s, duct block 3 s, wrecked 6 s,
  alien 45–120 s): toggle state with action `OnPicked`, then apply `OnPicked` effects
  (dt 1.0). The door is never actually picked up.
- **Failure** (`OnFailedToOpen`): **[client]** if not already shaking: `OnFailure` sound,
  shake 5 px for 1 s. No state change.
- Interaction messages (`ItemMsgOpen`/`Close`/`ForceOpenCrowbar`/`ForceCloseCrowbar`,
  `AccessDenied`) are texts from the install.
- **What a closed door says** (controlled character, top-centre message): a broken door never
  has its required items and says nothing. When they are missing the text is always the door's
  own, whatever the rules say: `AccessDenied` with integrated buttons, else
  `DoorMsgCannotOpen`, pure red. When they are there but access is not (a crowbar in the hand),
  selecting the door says `AccessDenied` in the style's red.

### 5.4 Toggle cooldown

- Started by an accepted `toggle` signal or accepted interaction (`ToggleWhenClicked`
  true): `ToggleCoolDown` (default 1 s). Started at 1.0 by a failed attempt on a
  welded/jammed door through interaction.
- Blocks only **other** users while > 0 (the last user can toggle again immediately).
  `set_state` ignores it.
- Decreases only in the door's normal update (§4.1 step 2), which runs while condition
  > 0 (also while the broken flag is set) — not in the broken update.
- **[MP client]** A network event whose last user differs from the local one sets the
  local last user and restarts the cooldown at `ToggleCoolDown`.

### 5.5 Status effects and property writes

Status effects (and the editor) can write door properties through the generic property
system (status-effects spec):

- `IsOpen` → open flag **and** open amount jump at once (no animation, no `OnOpen`/
  `OnClose`, no stuck reduction, no network event).
- `ShouldBeOpen` → if different from the flag: toggle state as an interaction with
  action `OnUse` and **no user** (subject to the cooldown when a last user exists;
  emits `activate_out`; respects `ToggleWhenClicked`).
- `OpeningSpeed` / `ClosingSpeed` → used from the next update. Vanilla: alien doors'
  `OnPicked` effects set `ClosingSpeed` = 0.1 with a 5 s delay and back to 3 with a 9 s
  delay (`setvalue`), so a forced alien door closes very slowly (601 ticks for a full
  swing) between those times.
- `Stuck` → §6.1 (welding tools).
- The door itself applies `OnOpen`/`OnClose` (dt 1.0) in §5.1, `OnPicked` after forcing,
  and the item applies `OnBroken` when condition reaches 0 (`game-loop.md` §3.4).
  The door update does **not** apply `OnActive` effects (it replaces the default
  component update).

### 5.6 Client prediction (MP client only; hook)

A local change on a multiplayer client (signal or interaction) does not set the flag: it
sets the **predicted state** and the prediction timer = 1.0 s and plays the sound if the
prediction changed and the door is not broken. The animation follows the prediction
until it times out (§4.2) or a server event arrives (§16), which clears it. Single
player and server never predict. Abyssal implements this only with the network layer.

## 6. Welded (stuck) and jammed doors

### 6.1 Weld amount (`Stuck`)

Setter rules:
1. Ignored entirely while the door is **open** (flag), **broken**, or cannot be welded.
2. `stuck ← clamp(value, 0, 100)`.
3. On an MP client: stop here (the welded flag comes from the server).
4. If `stuck ≤ 0` → welded flag false; if `stuck ≥ 99` → welded flag true. Between them
   the flag keeps its previous value (**hysteresis**: a door welded to 100 stays welded
   until cut all the way to 0).

Writers: load (§17); opening reduces it by 30 (§5.1); repair tools through status
effects that target the `weldable` tag (all vanilla doors, hatches and the duct block
carry it; docking ports do not):

| Tool (install) | Effect | Applied | Rate | Full run at dt = f32(1/60) |
|---|---|---|---|---|
| welding tool (`tools.xml`) | `Stuck="5.0"` | `OnSuccess` | +5 /s | 0 → ≥ 99 (welded): 1 188 ticks (19.8 s) |
| plasma cutter (`tools.xml`) | `Stuck="-20.0"` and `Condition="-15.0"` (absorbed by the weld) | `OnSuccess` | −20 − 15 = −35 /s while welded | 100 → 0 (free): 172 ticks (2.87 s); the `Stuck` effect alone would take 300 |
| alien tools (`alienitems.xml`, 2 items) | `Stuck="-80.0"` and `Condition="-24.0"` (absorbed by the weld) | `OnUse` | −80 − 24 = −104 /s while welded | 100 → 0: 58 ticks (75 for the `Stuck` effect alone) |

Rules behind the table: a held tool is used once per tick while the use/shoot input is
held; each use that hits the door item applies the tool's `OnUse` and `OnSuccess` effects
to every property object of the item (only the door has `Stuck`); a property effect adds
`value × dt` (no `setvalue`/`disabledeltatime` on these effects), and the result goes
through the setter above (clamp, hysteresis, ignored while open or broken). A use fails
before any ray is cast when `U(0, 0.5) > degree of success` (repair-tool spec; a tool
not used by a character has 0.5, which never fails) or the tool is in the wrong
environment; then nothing is applied to the door. The tick counts above are for
uninterrupted success with f32 accumulation (5 × f32(1/60) per tick). Sequence detail
(progress bar, AI damage reaction from the weld delta): repair-tool spec.
The cutting tools also lower the item condition (`OnSuccess`/`OnUse` condition effects on
every hit item); while the door is welded that drop goes into the weld first (below), so
the weld falls by both rates (`repair-tool.md` §17 item 15, §18.2).

**Weld absorbs damage** (item condition setter): when the door is welded and the
condition would drop by `d`: `stuck ← stuck − d` via the setter; if still welded,
condition is unchanged; otherwise r = `d − previous stuck`: r < 0 → condition unchanged;
else the requested new value (condition − d) is lowered **again** by r, so the condition
drops by `2d − previous stuck` in total (the original subtracts the remainder instead of
adding the absorbed part back; reproduce). Example: condition 100, weld 30 (still
flagged), hit d = 60 → stuck 0, flag cleared, r = 30 → condition 100 − 60 − 30 = 10 (not
70). Condition setter order otherwise per `game-loop.md` §3.4.

### 6.2 Effects of the welded flag

- Signals ignored (§5.2); interactions fail with cooldown 1 s (§5.3); `set state`
  refuses (§5.1, except network messages on an MP client).
- An open welded door does not animate and does not write its gap (§4.2); a closed one
  animates to 0 as usual.
- **[MP client]** On receiving a welded flag from the server, the open amount is set to
  0 at once.
- Network event when the flag changes (server, only once the item is fully
  initialised).

### 6.3 Jammed

`IsJammed` (not saved, not editable): same blocking effects as welded for signals,
interaction and animation, but no weld amount. Setters raise a server event on change.
Writers: the wreck AI jams the doors of its brain hull and unjams them when it dies; the
"defend with pump" creature state closes a door (`set state(false, false, true)`) and
jams it, unjamming later (hooks, §14).

## 7. Broken doors

### 7.1 Becoming broken (condition reaches 0)

At condition ≤ 0 the item runs the component's **broken update** instead of the normal
one (`game-loop.md` §3.3 step 5.4; doors do not update when broken): **[authority]**
set the broken flag (if it was clear → §7.2, plus a server event). An MP client waits
for the server event. Nothing else runs while condition ≤ 0: no timers, no animation, no
gap write, no `state_out`, last broken time not updated.

### 7.2 Disable body

1. If not impassable: the interior body becomes a **sensor** (no collision response) and
   every contact currently in its contact list is disabled (`physics.md` §4.5). The
   contact disabling has **no observable effect**: the next step's contact update
   re-enables every contact it updates before the solver runs, and contacts it skips
   (no awake dynamic body) are not solved anyway. The sensor switch itself takes effect
   in the very next physics step (same tick's `TickSet::Physics`): the contact update
   turns the contact into an overlap test with no manifold, and the solver skips sensor
   contacts. Switching also wakes the door body (no effect on a static body). Its
   enabled flag is not touched: the original uses a sensor instead of disabling so that
   repair-tool raycasts still hit a broken closed door (a door that broke while fully
   open keeps its disabled body).
2. Outside fixture mask ← None.
3. Linked gap `open` ← 1 (if a gap exists).
4. `IsOpen ← false` (flag false **and** open amount 0 at once).
5. **[client]** both convex hulls disabled (no light blocking).

Impassable doors (duct blocks) stay solid for characters and items when broken (step 1
skipped) but their outside fixture is cleared and their gap is fully open.

### 7.3 Repair (clearing the broken flag)

While the broken flag is set and condition > 0, each normal update (§4.1 step 3)
stamps the last broken time and, **[authority]**, clears the flag once
condition % × max(repair condition multiplier, 1) > 50 (strictly). Below that the door
stays broken: sensor body, gap open 1, no `state_out`. Clearing the flag (also from a
network event) runs **enable body**:

1. If not impassable: sensor off, current contacts disabled (no effect, §7.2), then push
   characters out of the doorway (§9) using the current open amount (0 → the full leaf).
   The body collides normally from the next physics step on.
2. Outside fixture mask ← sub mask, only if the body is currently enabled.
3. **[client]** refresh convex hulls.
4. Broken flag false; server event.

The update then stops for this tick; the next tick animates normally (the open amount
is 0 and the flag closed after §7.2 step 4, so the door is closed). Pushes from enable
body never stun: the last broken time was stamped in the same tick (§9 stun rule).

If the door broke while fully open, its body is still disabled (open amount was 1); after
repair the first non-closing tick (open amount 0) enables it.

### 7.4 Broken at load

Map-loaded hook (§3.4 step 5): broken flag from condition, disable body (no event). The
first tick then runs the broken update (flag already set, no change).

### 7.5 Readers

Gap stays fully open; `can be traversed` true; AI treats broken doors as open (§14);
hull pathing ignores broken doors' state (§14); drawing uses the broken sprite or darkens
by condition (hook).

## 8. Physics summary (`physics.md` §3.3, §3.5)

| State | Interior body | Outside fixture mask |
|---|---|---|
| closed / opening (open amount < 1), not broken | enabled, solid | sub mask |
| fully open (open amount = 1), not broken | disabled | None |
| closing from fully open | disabled until open amount 0 | None until then |
| impassable, not broken | always enabled, solid | sub mask |
| broken, not impassable | sensor (enabled flag unchanged) | None |
| broken, impassable | solid (enabled flag unchanged) | None |
| item disabled (§15) | as broken | None |

The body never changes size or position with the open amount; partial closure is handled
only by the push (§9) and by lighting (§11). Docking adds a mirror body (§13).

## 9. Pushing characters out of the doorway

Runs while closing below the push threshold (§4.1 step 5) and when the body is
re-enabled (§7.3, §15). Uses sim units.

1. If the item's position is not finite: report once and stop.
2. Closed part of the doorway: origin `P = sim(R.X, R.Y)` (item rect top-left);
   size `Z`:
   - hatch: `(R.W · (1 − open amount), sh · s)`;
   - door: `(sw · s, R.H · (1 − open amount))`.
3. For every character in character list order: skip if disabled; skip if it is the
   attached user of a controller it has selected (e.g. sitting at a periscope); skip
   (report once) if its position is not finite. Side `dir` = sign of (character − item
   centre) on Y for a hatch, on X for a door (−1, 0 or +1).
4. For each non-severed limb, then for the main collider, **push a body**:
   1. Non-finite body position → report, skip.
   2. Range test: hatch — body X within `[P.X, P.X + Z.X]`; door — body Y within
      `[P.Y − Z.Y, P.Y]` (inclusive); else skip. (The closed part is taken from the
      rect's left / top edge regardless of item flipping.)
   3. If the sign of (body − item centre) on the push axis ≠ `dir`: **teleport** the body
      (no contacts) to the character's side: hatch Y = item Y + `dir · 2.0 · Z.Y`; door
      X = item X + `dir · 1.2 · Z.X`; other coordinate and rotation kept.
   4. If the distance from the item centre on the push axis > `0.5 ×` the closed
      thickness (`Z.Y` hatch, `Z.X` door): skip.
   5. Impulse, with the body's velocity limited to 64 sim/s afterwards: hatch
      `(open flag ? 0 : 1, dir · 2.0)`; door `(dir · 2.0, open flag ? 0 : −1)`.
   6. Unless the door was broken within the last second (last broken time ≥ game time
      − 1), **stun** the character for 0.2 s (character spec decides how stuns combine).
   7. A pushed limb (not the collider) plays the client damage sound `LimbBlunt` when
      the damage sound cooldown ≤ 0, which then becomes 0.5 s.
5. Items in the doorway are not pushed (derived: only characters). No damage is dealt
   (no crushing): the effect is impulse + 0.2 s stun per tick.

With `dir = 0` (character centre exactly on the door axis) limbs on either side are
teleported onto the axis and get no impulse along the push axis (derived quirk;
reproduce).

## 10. Another submarine in the doorway

While closing, unless the door's gap is room-to-room:

1. Closed-part rect in world space: the item's world rect with width (hatch) or height
   (door) multiplied by `1 − open amount`, truncated to int, keeping the left/top edge.
2. For every loaded submarine except the door's own and those docked to it (their
   `docked to` list contains the door's sub): if its world borders overlap the rect
   (inclusive overlap: touching edges count), test each of its own hulls (not those of
   subs connected to it): on the first hull whose world rect overlaps → **reopen**:
   prediction cleared, open flag ← true **directly** (no `set state`: no effects, no
   sound, no stuck reduction, no network event; `state_out` "1" this tick).

So an outer door cannot close onto another (undocked) submarine's hull; it reopens on
the next tick and animates open. Needs subs (level, docking) — Abyssal applies it once
several subs are simulated.

## 11. Windows, light and sight (hooks)

- **Gap**: "passes ambient light" = has window (`world-rendering.md` uses it).
- **Convex hulls** (client, `world-rendering.md` §4.7): rebuilt when the open amount
  moved by more than 5 px of the door's extent (`W` for hatches, `H` for doors) since
  the last rebuild, or when it reaches exactly 0 or 1; split around the window; merge
  distance 35.
- **Sight through windows** (AI/character visibility raycasts that allow windows): a hit
  on a door body counts as see-through when the hit point is "on the window":
  - door: hit Y in `[R.Y + window.Y, R.Y + window.Y + window.H]` and hit X within
    `[R.X − 10, R.X + R.W + 10]`;
  - hatch: hit X in `[R.X + window.X, R.X + window.X + window.W]` and Y in
    `[R.Y − 10, R.Y − R.H − 10]` — this range is empty for any positive `R.H`, so
    hatches never count (derived quirk).
  The window values are used **unscaled** here although the sprite is scaled (vanilla
  `0,-76,50,153` on a 0.5-scale door gives Y in `[R.Y − 76, R.Y + 77]`; derived quirk,
  reproduce).

## 12. Power

None. The door component is not a powered component, needs no voltage and has no power
connection; vanilla doors are driven by signals only. The indicator lights on doors with
integrated buttons consume 0 power (`power.md` §5.3).

## 13. Docking hatches, airlocks, ducts

- **Docking ports** find "their" door at docking time: the door in the same submarine
  whose orientation is **perpendicular** to the port's (a vertical door for a horizontal
  port, a hatch for a vertical port), closest in Y to the port within half the port
  sprite's height (× prefab scale) and within half its width in X — a door linked to the
  port is always accepted for the X test and counted at most at that half-height
  distance. While docked:
  - each port creates a static mirror body in the main world with the **other** port's
    door body size, density 1, category Wall, placed at the other door's world position
    relative to this port, and every tick (while the docking joint is locked) enables it
    iff the other door's body is enabled and not a sensor — so a closed (or still
    closing) remote door blocks the docking tunnel from this side too;
  - the door gaps get "disable hull rechecks" and the docking hull on their side
    (`hull-water.md` §4.5).
  Details: docking spec. Docking hatch assemblies (`DockingHatchSimple`, `...Delayed`)
  are ordinary doors wired to the port.
- **Airlocks**: no door-side difference. A door whose gap is room-to-outside is the one
  that lets water in (`hull-water.md` §8), gets the outside fixture behaviour that matters
  (it sits in the hull boundary), the other-sub check (§10), and makes its hull an
  "airlock" for room naming and AI (§14). Automatic airlock assemblies are circuits.
- **Duct blocks**: impassable hatches with `autoorientgap`: water and air pass when open,
  characters and items never (§8).

## 14. AI and pathing hooks

Readers (their specs own the logic; numbers given here):
- Waypoints get their door through their gap's connected door. The pathfinder multiplies
  the cost of choosing a door waypoint as a start/end node by 10 ("don't stop in a
  doorway") inside subs.
- Hull-to-hull approximate distance: a gap whose door is not broken counts as blocked
  when the door is closed (or predicted closed) **and** its open amount < 0.1 — skipped,
  or its distance multiplied by the "per closed door" factor when that factor > 0. Gaps
  without a door use the gap's `open` against a minimum.
- Bots: `can be traversed`, access, buttons (wired `toggle`/`set_state` controllers,
  linked controllers), welded/jammed refuse; `BotsShouldKeepOpen` stops bots closing it
  behind them; `IsFullyOpen` used to wait. Enemy AI attacks closed doors it cannot open
  (door item AI target).
- A hull with a room-to-outside door gap: "leads outside" (if traversable or accessible),
  named "airlock" (in outposts only for modules flagged airlock).
- Hull visibility: a gap with a door that only one hull knows counts as an opening.
- Outpost generation skips door gaps whose door has `UseBetweenOutpostModules` false; the
  level skips door gaps at docking ports when placing things.
- Writers: wreck AI and "defend with pump" jam/close doors (§6.3); the server respawn
  manager closes respawn shuttle doors each update (`set state(false, false, true)`);
  repair-tool damage on a door alerts crew AI (`StructureDamaged`).
- Character ragdoll gap logic ignores gaps with a connected door for its "fall through
  fully open vertical gap" rule (character spec).

## 15. Disabled items, layers, removal, editor

- **Item disabled** (hidden layer, outpost module): disable body (§7.2 — including
  `IsOpen` ← false and gap open 1) and disable the gap (`hull-water.md` §4.6: reads 0,
  not updated). Re-enabled: enable body (§7.3, including the push) and enable the gap.
- **Removal**: remove the body; clear the connected door of every gap pointing at this
  door; remove the outside fixture from the sub body; remove the linked gap unless the
  whole submarine is unloading; drop sprites and convex hulls; leave the door set.
- **Scale change** (editor): refresh the gap and set its rect to the item rect; client
  convex hulls. The body is not rebuilt (derived; editor only).
- A gap whose door item was removed reports no connected door.

## 16. Network (fields only; wire format later)

**[server]** Door event, written after the pickable prefix (active picker id, u16, 0 =
none):

| Field | Type |
|---|---|
| open flag | bool |
| broken flag | bool |
| forced (this event came from crowbar forcing) | bool |
| welded flag | bool |
| jammed flag | bool |
| weld amount | ranged float 0..100, 8 bits |
| last user id | u16, 0 = none |

Events are queued by: `set state` with "send" (signals, interaction, respawn manager,
creature state), broken flag change (both ways), jammed flag change, welded flag change
(once the item is fully initialised).

**[MP client]** Reading: apply `set state` as a network message (welded check skipped),
weld amount, last user (restart cooldown if it changed), welded and jammed flags
directly, open amount ← 0 if welded, broken flag via its setter (disable/enable body),
prediction cleared. The open amount is never sent: clients animate it themselves.

Condition, position and other item state travel in the item's own messages.

## 17. Save and load

- Written (component element, property declaration order, `SerializableProperty`
  rule: editable properties always, other saveable ones only when not default):
  `IsStuck` (if true), `Stuck` (if ≠ 0), `OpeningSpeed`, `ClosingSpeed`,
  `ToggleCoolDown`, `IsOpen`, `ToggleWhenClicked`, `UseBetweenOutpostModules`,
  `BotsShouldKeepOpen`, then the pickable/component base (`PickingTime`, `CanBePicked`,
  `AllowInGameEditing`, `Msg`, GUI fields) and `requireditem` children. Observed order in
  vanilla subs: `OpeningSpeed ClosingSpeed ToggleCoolDown IsOpen ToggleWhenClicked
  UseBetweenOutpostModules BotsShouldKeepOpen PickingTime CanBePicked ...`.
- **Not** saved: open amount (a door saved mid-swing loads at 0 or 1 from `IsOpen`),
  broken flag (derived from condition at load), jammed flag, prediction, cooldown, last
  user, window, integrated buttons, impassable, shadow scale.
- Reading: each attribute of the saved element is applied in **file order** through the
  property setters (names case-insensitive). When the prefab is overridden differently
  from when the sub was saved ("use prefab values"), only `IsStuck`,
  `UseBetweenOutpostModules` and `BotsShouldKeepOpen` (instance-always properties) are
  taken from the file. Because the original writes `Stuck` before `IsOpen`, a saved
  open door with a residual weld amount loads correctly (the weld setter runs while the
  flag is still false). A hand-made file with `IsOpen="True"` before `Stuck` would drop
  the weld amount (setter refuses while open; derived; reproduce).
- Abyssal must keep unknown attributes and write these back unchanged
  (AGENTS.md §5.1); it writes `IsOpen` from the open flag, never from the open amount.

## 18. Edge cases

- Door without `<Sprite>`: original crashes in the item-loaded hook; Abyssal reports the
  item and treats it as broken content (lenient mode: skip the door component).
- Zero-size leaf: body clamped to 1×1 px.
- No linked gap: one is created at map load (§3.4); several linked gaps: only the first
  is driven, the others keep their loaded `open` (1).
- The linked gap removed while the door lives (e.g. by a hull change): the door keeps
  writing to the removed gap (no effect); it does not create a new one (derived).
- Opening speed 0: an opening door never reaches 1 and keeps its body enabled; negative
  speeds move the open amount the wrong way and stall at the clamp (no validation).
- `toggle` with sender none while last user none: cooldown never blocks (§5.2).
- `IsOpen` written while broken: the next normal update is skipped while broken, so it
  only shows after repair (open amount jumped already; gap still 1 until then).
- Weld amount written while open or broken: ignored.
- Damage to a welded door: absorbed by the weld (§6.1).
- Door with condition > 0 but still flagged broken (repaired to ≤ 50 %): stays broken.
- Item scale ≠ 0.5 (2·10⁻² of vanilla instances): body and closed-part sizes use the
  instance scale; the window test does not (§11).
- Non-finite positions in the push: reported once per door/character, skipped.
- Two doors linked to the same gap: both write it each tick; the later one in item list
  order wins (derived).

## 19. What Abyssal must reproduce exactly vs. may change

Must: `f32` integration and clamp of §4.2 (tick counts of the table), the update order
of §4.1 (gap written before the push and other-sub check; body only in non-closing
ticks; `state_out` every tick from the flag), signal rules and cooldown of §5.2–§5.4
including the every-tick toggle quirk, weld hysteresis and damage absorption, broken
rules (gap 1, sensor body, 50 % threshold, open flag forced closed), body size from the
leaf sprite, push numbers, save fields and order. These affect water flow, signal
circuits, and save/multiplayer compatibility.

May change: storage (ECS components), how the "first access creates the gap" laziness is
expressed (do it in the map-loaded step), duplicate refresh, error reporting instead of
crashes, client-only visuals.

## 20. Test plan

Hand-written fixtures (a two-hull sub with one door and its gap; a hatch variant; a door
on the hull boundary):

1. **Load**: `IsOpen="True"` → open amount 1, gap `open` 1, body disabled after the first
   tick, outside fixture None; `IsOpen="False"` → 0, enabled. Broken at load
   (condition 0, `IsOpen="True"`) → flag false, amount 0, gap 1, sensor body.
2. **Door rect/body**: §3.2 numbers; hatch 128×19 at `R.Y − 24`; leaf 0×0 → 1×1 px.
3. **Animation**: the §4.2 table for speeds 5, 3, 2, 1.5, 1, 0.1 (exact tick counts);
   §4.6 timeline (gap values, body switch ticks, push ticks 0.9 vs 0.1 thresholds).
4. **Gap**: open amount reaches the gap one tick later through `TickSet::Gaps`; opened
   timer restarts while opening; water flow through a half-open door (with
   `hull-water.md` §7.5 setup) scales with `open`.
5. **Signals**: `toggle` "0" ignored, "abc" toggles; cooldown blocks another sender but
   not the same one; `set_state` ignores cooldown; constant `toggle` "1" from a circuit
   toggles every tick; welded/jammed ignore both silently; `state_out` sequence every
   tick; nothing while broken; `condition_out` every tick, also while broken (`"0"`),
   value truncated (condition 99.9 of 100 → `"99"`), sent after `state_out`.
6. **Weld**: weld to 100 → welded; cut to 50 → still welded; to 0 → free; welding an open
   door does nothing; welding tool held on a closed door: welded on tick 1 188 (not
   1 187); plasma cutter 100 → 0 in 172 ticks (its `Stuck` effect alone: 300); a failed success roll leaves `Stuck`
   unchanged; a door without the `weldable` tag is untouched; opening a door with weld 40 → 10; damage 30 to a door welded at 100
   → weld 70, condition unchanged; damage 120 → weld 0, condition −20.
7. **Broken**: condition → 0: gap 1, sensor body, flag closed; condition 40 % → still
   broken; 51 % → enabled, push without stun, door closed; impassable duct block stays
   solid when broken.
8. **Push**: a character collider inside a closing door (open amount 0.5): impulse
   `(±2, −1)` sim, stun 0.2 s; limb on the wrong side teleported by 1.2 × thickness;
   hatch variant with factor 2.0; nothing outside the closed part; no stun within 1 s
   after a repair.
9. **Other sub**: a second sub's hull overlapping a closing outer door → open flag true,
   no `OnOpen` effect, no stuck reduction; docked sub ignored; room-to-room door never
   checks.
10. **Save round trip**: unknown attributes kept; `Stuck`/`IsStuck` written only when
    non-default; open amount mid-swing saved as `IsOpen` flag; attribute order as §17.

Parity against the original (needs the game, debug console or a Lua/C# probe):
- In sub editor test mode, wire a button to a door, log the gap's `Open` and the door's
  `OpenState` every tick while toggling; compare with §4.6 (expect identical values).
- Weld a door, cut it, damage it with a known weapon, log `Stuck`/condition.
- Break a door with the `damage`/explosion cheats, repair it, log body/gap state.
- Stand in a closing door and record character velocity/stun (pushing).

## 21. Open questions / UNVERIFIED

- **UNVERIFIED** shipped 1.15.40.0 build identical to the reference commit for these
  files: compare the §20 parity logs (door/gap values per tick, weld tick counts,
  `condition_out` cadence).
- Docking mirror bodies and door discovery details: docking spec. Character stun
  combination, floor refresh and interaction timing: character spec. Degree of success
  of repair tools: repair-tool spec.

Resolved from the reference source (keep in the parity run, no longer open):
- Single player uses the client-build `set state` path (stops picking, push threshold
  0.9): the client build is the only one that runs single player, with no network member
  (§5.1, §9).
- The dedicated server leaves a forcing pick running across state changes; completion
  toggles from the current state, subject to the cooldown (§5.1).
- `condition_out` is sent every tick, also while broken (§5.2).
- Weld/cut amounts: value × dt per successful tick of use (§6.1 table).
- Contact disabling on the sensor switch has no effect; the sensor switch acts in the
  next step (§7.2).

## 22. Implementation status (Abyssal)

At load, `crates/abyssal-sim/src/submarine.rs` reads `IsOpen` and sets the first linked gap's
`open` (1 if broken). The state, animation, gap and bodies are in `sim/doors.rs`.
Door signals are implemented through the unified item loop (`sim/items.rs`, `signals.md`): `toggle` with cooldown and the sender rule, `set_state`, then `state_out` and `condition_out` every tick; the door's condition is re-read from `ItemCondition` each update; `last_user` exists.

What a closed door says (§5.3): `reach::has_required_items`, `act::door_select` (2026-12-22, test
`closed_things_say_why`).

Failure (§5.3): `view/door_shake.rs` (rattle) and the door's `OnFailure` sound (2026-12-22).

Added 2026-12-22 (parity audit R1–R4, R7, R8): the wreckage sprite and its fade, the weld seam
over the leaf (§11; `view/items/doors.rs` from `Simulation::doors`), the crowbar's own sound, a
signal that moves the door ends the crowbar work on it and one that is refused makes it rattle
(§5.2, §5.4), effects that read or write `shouldbeopen` (moves), `isopen` (at once) and
`isjammed`. `BotsShouldKeepOpen` is read (`DoorState::bots_keep_open`) and respected by the bots
(test `marked_doors_stay_open`). Closing doors push characters out of the doorway and reopen for
another submarine (`sim/door_push.rs`; test `a_closing_door_pushes_out_of_the_doorway`). Tests: `tests/submarine_parity.rs`, `view/items/doors.rs`.

## 23. Notes for other specs (to apply by their owners)

- `physics.md` §3.11 "Door body size = the door item's rect … UNVERIFIED": resolved here
  (§3.1): leaf `<Sprite>` size × instance scale, centred on the rect centre with (int)
  truncation. §3.5: the body is disabled while fully open and stays disabled while
  closing from fully open; broken doors become sensors, not disabled.
- `hull-water.md` §18 "door-driven open amounts each tick": §4.3 here.

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Door.cs`: "Door simulation:
  open amount f32 integration at Opening/ClosingSpeed (default 3/s, 20 ticks), gap open
  written every animating tick, body enabled only in non-closing ticks (impassable always),
  outside fixture mask, push characters (threshold 0.9 SP / 0.1 server, impulse 2 and 1,
  stun 0.2 s), other-sub reopen, state_out every tick, toggle/set_state with 1 s cooldown
  per user, weld hysteresis (≥99 / ≤0, −30 on open), jammed, broken: sensor body, gap 1,
  repaired above 50 %; body size = leaf sprite × scale. (spec: docs/specs/doors.md §3–§10,
  §15, §17)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Door.cs`: "Single-player/client
  set state (stop picking, sounds, −30 weld, OnOpen/OnClose dt 1), client prediction with
  1 s reset, failure shake, network read; convex hull refresh trigger (5 px / ends).
  (spec: docs/specs/doors.md §5.1, §5.3, §5.6, §11, §16)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/Door.cs`: "Dedicated-server set
  state (no picking stop) and door event fields: open, broken, forced, welded, jammed,
  weld amount (8-bit 0..100), last user. (spec: docs/specs/doors.md §5.1, §16)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs`: "Weld absorbs damage before
  condition (door). (spec: docs/specs/doors.md §6.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/SubmarineBody.cs`: "Door outside fixture
  (interior body size, density 5, at item position, mask toggled by the door). (spec:
  docs/specs/doors.md §3.3, §8)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/DockingPort.cs`: "Door
  discovery (perpendicular, closest in Y) and mirror door body enabled from the remote
  door (hooks). (spec: docs/specs/doors.md §13)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/ISpatialEntity.cs`: "Sight through door
  windows (unscaled window, hatch range empty). (spec: docs/specs/doors.md §11)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Repairable.cs`: "condition_out
  sent every tick, also while broken; value (int)(condition / (max / repair multiplier)
  × 100). (spec: docs/specs/doors.md §5.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/RepairTool.cs`:
  "Weld/cut a door: OnUse/OnSuccess effects on the hit item each successful tick; Stuck
  += value × dt (welder +5/s, plasma cutter −20/s, alien −80/s). (spec:
  docs/specs/doors.md §6.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/Pickable.cs`:
  "Door forcing pick is not stopped by a server-side state change; completion toggles
  from the current state. (spec: docs/specs/doors.md §5.1, §5.3)"

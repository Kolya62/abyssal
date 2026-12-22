# Hull water, oxygen and pressure (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
simulates water, oxygen and pressure inside submarines: the state a hull (room) and a gap
(opening) carry, how a gap finds its hulls, what both do in one tick, how water moves
between rooms and in from outside, how oxygen equalises, how "lethal pressure" builds and
decays, what clients receive and what the renderer reads. The per-tick **order** of these
updates relative to the rest of the world is owned by `game-loop.md` (§3, §7); this spec
owns the **formulas** and refers back for the order.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§16 says how).
Fire growth, character oxygen/pressure damage, pumps, vents and oxygen generators are out
of scope; §10 only names where they hook in.

Related: `game-loop.md` (§3.1 hull update order, §3.2 gap throttling, §3 shuffle, §7
water order, §8 random streams), `submarine-format.md` (§3.4 hull attributes, §3.5 gap
attributes and search points, §5 hidden position, §6.2 relations after loading),
`world-rendering.md` (§6.1–6.4 water drawing), `random.md` (§3.1 streams),
`physics.md` (unit ratio).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Map/Hull.cs` (state, setters, constants, `Update`, wave step, gap coupling, lookup
  `FindHull` / `FindHullUnoptimized`, removal, load/save, network status read/write)
- `C/Map/Hull.cs` (draw surface, client part of the update, remote state, water-edit
  cheat, water vertices)
- `V/Map/Hull.cs` (status event thresholds, client distance, client edits)
- `S/Map/HullEventData.cs` (hull event kinds)
- `S/Map/Gap.cs` (state, `Open`, linking `FindHulls`, `UpdateHulls`, `AutoOrient`,
  `Update`, oxygen, room-to-room, room-to-outside, outside propagation, overlapping gaps,
  outside collider, removal, load/save)
- `C/Map/Gap.cs` (particles, debug arrows: only what they read)
- `S/Map/MapEntity.cs` (`UpdateAll`: hull loop, flow reset, gap shuffle; `MapLoaded`)
- `S/Map/Submarine.cs` (`RectContains`, `AtDamageDepth`, `RealWorldDepth`, load-time
  `Move` by the hidden position, flip, `NeutralizeBallast`)
- `S/Map/Entity.cs` (creation index)
- `S/Map/Structure.cs` (wall gaps: creation, open amount, removal — only as callers)
- `S/Items/Components/Door.cs` (door gap creation and open amount — only as callers)
- `S/Items/Components/DockingPort.cs` (docking hulls and gaps, explicit linking)
- `S/Map/FireSource.cs`, `S/Characters/Character.cs`, `S/Characters/Animation/Ragdoll.cs`,
  `S/Items/Item.cs`, `S/Items/Components/Machines/Pump.cs`, `.../Vent.cs`,
  `S/Map/SubmarineBody.cs` (readers and writers named in §9–§10)
- `S/Networking/NetConfig.cs` (hull update interval and distance)
- `S/Timing.cs` (fixed step)
- `L/Utils/MathUtils.cs` (`Percentage`, `IsValid`, `NearlyEqual`),
  `L/Extensions/RectangleExtensions.cs` (`ToWorldRect`)

## 1. Units, coordinates, time

- **Lengths** are display units (pixels at zoom 1; 100 display units = 1 sim unit). None of
  the formulas here use sim units. **Y points up.**
- A hull or gap **rect** is `(X, Y, W, H)` with `Y` the **top** edge; the bottom is
  `Y − H`. Rects are in the submarine's **hidden ("local") coordinates**
  (`submarine-format.md` §5 step 3, §7.1): every submarine occupies its own region of that
  space, and world position = hidden position + the submarine's current `Position`
  offset. All hull/gap comparisons below happen in hidden coordinates unless "world" is
  said.
- **Volume** and **water volume** are areas in px² (W × H). **Oxygen** uses the same unit:
  a hull full of air holds `oxygen = volume`.
- **Pressure** (`Pressure`) is a **height** (a Y coordinate in hidden space): the level the
  water "pushes" to. **Lethal pressure** (`LethalPressure`) is a separate 0–100 danger
  meter.
- **Step**: `Timing.Step` = 1/60 s. Hulls always run with dt = step. A gap runs with
  dt = step × (ticks since its last run) (§5.1). Rates below are "per second" and are
  multiplied by the dt of the code that applies them, unless marked **per tick**.
- Interpolation helper: `lerp(a, b, t) = a + (b − a)·t` (no clamping of `t`).
- All arithmetic is 32-bit float (`f32`) unless an integer division is called out.
  Integer rect fields divided by an integer literal (e.g. `H / 2`) use **integer
  division** (truncating); that is marked "(int)" below.

### 1.1 Constants

| Name | Value | Where | Meaning |
|---|---|---|---|
| Oxygen distribution speed | 30 000 /s | Hull | max oxygen moved through one gap |
| Oxygen deterioration | 0.3 /s | Hull | oxygen lost by every hull every tick × dt |
| Oxygen consumption | 700 /s | Hull | per breathing character (§10) |
| Wave column width | 32 px | Hull | spacing of wave points |
| Wave stiffness | 0.01 | Hull | spring constant, per tick |
| Wave spread | 0.02 | Hull | neighbour coupling, per tick |
| Wave damping | 0.02 | Hull | velocity damping, per tick |
| Max compression | 1.05 | Hull | water volume may reach 1.05 × volume |
| Pressure build-up speed | 15 /s | Hull | lethal pressure rise (outside gaps, pumps) |
| Pressure drop speed | 10 /s | Hull | lethal pressure fall |
| Lethal pressure range | 0..100 | Hull setter | clamp |
| Max fire sources | 16 | Hull | per hull (fires out of scope) |
| Max gap force | 500 | Gap | per-axis clamp of flow force |
| Room-to-room horizontal factor | 300 | Gap | × pressure difference |
| Room-to-room upward factor | 8000 /s | Gap | lower full room pushes up |
| Room-to-room downward factor | 25 000 /s | Gap | upper room drains down |
| Room-to-outside factor | 500 /s | Gap | × size × open² |
| Overpressure head rise | 100 /s | Gap | pressure height added to an overfull hull with an outside gap |
| Damage-depth build-up | 100 /s | Gap | replaces 15 when the sub is at damage depth |
| Outside propagation decay | 0.95 | Gap | per hop (§8.4) |
| Outside propagation, unlinked hulls | × 0.5 | Gap | §8.4 |
| Flow force smoothing | 5 × dt | Gap | lerp factor |
| Surface easing | 10 × dt | Hull | lerp factor (sim and draw surface) |
| Gap opened timer | 1.0 s | Gap | §5.3 |
| Hull lookup edge tolerance | 1 px | Gap | §4.3 |
| Hull status event interval | 0.5 s / 5 s | NetConfig | §12 |
| Hull update distance | 20 000 px | NetConfig | §12 |
| Client water edit rate | 100 000 /s | C/Hull | debug "editwater" cheat |

All "Matches original behaviour" constants; Abyssal reproduces them exactly.

## 2. Hull state

### 2.1 Geometry and volume

- `volume = W × H` (recomputed from the rect; not stored).
- `water %` = water volume / volume × 100 (no guard: 0/0 is NaN for a zero-area hull).
- `oxygen %` = oxygen / volume × 100, but **100** when volume ≤ 0.
- Install data: 3142 hulls in the 301 `.sub` files of the install; smallest width 26, smallest
  height 16; no zero-sized hull (measured).

### 2.2 Water volume

Setting the water volume (every writer goes through this rule):

1. A NaN or infinite value is **ignored** (the old value stays).
2. Clamp to `[0, volume × 1.05]`. Water above the volume ("overfill", up to 5 % extra) is
   what lets pressure push water up through U-shaped arrangements.
3. If the new value ≤ volume: **pressure = bottom + water / W** (§2.3). Above the volume
   the pressure is **not** touched by the setter.
4. If the new value > 0: raise the hull's **update flag** (§2.6). Setting 0 never clears
   it.

There is no separate "extra volume" beyond the 5 % compression.

### 2.3 Pressure (height)

- Normally equal to the flat water level `bottom + water / W` (no 1-px threshold, unlike
  the surface; may be above the top when the hull is overfull at load, see §2.9).
- While the hull is overfull (water > volume), pressure is changed only by gaps:
  + 100 × dt per run of an **outside** gap into it (§8.2), and "at least the average"
    rules when room-to-room flow overfills it (§7.2, §7.3).
- As soon as the water drops to ≤ volume, the setter resets it to the level (§2.2).
- It is plain state with no clamp and no NaN guard.
- Readers: the room-to-room flow rules only.

### 2.4 Lethal pressure

A 0..100 value (setter clamps; a NaN passes the clamp unchanged). Starts at 0. Changed by:
- outside gaps while the hull is (nearly) full (§8.2) and by outside propagation (§8.4);
- room-to-room gaps: averaging between two full hulls, or decay (§7.4);
- the hull update: decay while water < volume, and reset to 0 while the update flag is
  down (§3);
- pumps that can cause lethal pressure (+15 × dt while pumping into an overfull hull; no
  vanilla pump can, §10).
Readers: §9.

### 2.5 Surface and draw surface

- **Surface** (simulation): eased toward `bottom + depth` with factor 10 × dt each tick
  while the hull updates, where `depth = water / W`, but a depth **below 1 px counts as
  0** (a film of water does not count as wet). Result never below the bottom; **no upper
  clamp** (an overfull hull's surface may sit up to 5 % of H above the top).
- **Draw surface** (client build only, single player included; the dedicated server has none): the same easing toward `bottom + water / W` **without**
  the 1-px threshold, done **every tick** (even when the update flag is down), never below
  the bottom, no upper clamp in the easing. A separate draw-surface setter (not used by
  the simulation) clamps to `[bottom, top]`, ignores changes under 10⁻⁵ and raises the
  update flag.
- **World surface** = surface + the submarine's `Position.Y` (the surface itself when the
  hull has no submarine).

### 2.6 Update flag

Raised whenever water becomes positive (§2.2) or by the draw-surface setter. While it is
down, the hull update stops before the water part and forces lethal pressure to 0 (§3,
step 7). It is cleared only by the hull update (§3, step 11). The renderer reads it
(§13).

### 2.7 Wave arrays

- Column count `n = ceil(W / 32) + 1` (at least 2 for any W > 0; 1 for W = 0). Column `i`
  sits at `x = X + 32·i`; when W is not a multiple of 32 the last column lies **beyond**
  the right edge (W = 200 → 8 columns at 0, 32, …, 224).
- Four float arrays of length n: height offset (relative to the surface), velocity, left
  delta, right delta. All start at 0. They are **reallocated (zeroed)** when the rect width
  changes (editor resize); moving keeps them.
- Column index for an x position: `(x − X)` truncated to an integer, then integer division
  by 32, then clamped to `[0, n − 1]`.

### 2.8 Oxygen

- Default when the hull is created: 100 % (oxygen = volume). Load: the `oxygen` attribute
  if present, else oxygen = volume (`submarine-format.md` §3.4).
- Setter: NaN/infinite ignored; clamp to `[0, volume]`. Water does **not** displace
  oxygen: a flooded hull keeps its oxygen value (characters with their head under water
  breathe from the water level instead; character spec).
- Changing the rect keeps the oxygen **percentage**.

### 2.9 Initial state, load, move, resize

- Construction: surface = bottom, water 0 (setter → pressure = bottom), update flag down,
  lethal 0, waves 0, oxygen 100 %.
- Load: water is set from the `water` attribute right after construction (setter: clamp,
  pressure, update flag). The surface is **not** moved by that.
- Every **move** of the hull (including the load-time move of all entities by the hidden
  position, `Submarine.cs`; and submarine flips) sets surface, draw surface and pressure
  directly to `bottom + water / W` (no 1-px threshold, no clamp; overfull → above the top).
  So a loaded flooded hull starts with its surface already at the water level, not eased up
  from the bottom (derived from the load order).
- After the map is loaded (`OnMapLoaded`): pressure = `bottom + water / W` again (same
  formula), ceiling height measured (AI), airlock flag determined (AI).
- Resizing (editor) keeps the oxygen percentage, recomputes surface/draw surface/pressure
  as on a move, and reallocates the waves if the width changed.

### 2.10 Things that do not affect the simulation

- `IsWetRoom` (forced on for room names containing ballast/bilge/airlock/dockingport):
  read only by AI, the minimap, campaign flooding checks, event/spawn selection. **No
  effect on water, oxygen or pressure.**
- Airlock flag, room name, ambient light, decals, painted sections, ballast flora (the
  flora has its own update in the hull update; `ballast-flora.md` §5).

### 2.11 Fires (hooks only)

Fires live in the hull's fire lists and update inside the hull update (§3, step 4). Their
contact with this spec: a fire consumes hull oxygen (proportional to its width × dt), is
extinguished by water above its base and **removes** the extinguished amount from the hull
water ("evaporation"), and cannot start below the hull's world surface. Details: later
fire spec.

## 3. Hull update (every tick, every hull, dt = step)

Hulls update in hull-list order before walls and gaps (`game-loop.md` §3, §3.1). Steps:

1. Count down the AI "avoid staying" timer; update ballast flora (`ballast-flora.md` §5).
2. Side-specific part: **[client]** ease the draw surface (§2.5); as a multiplayer client
   apply received status (§12) and send console edits. **[server]** status events (§12).
3. Oxygen −= 0.3 × dt (through the setter: clamped at 0).
4. Fake (psychosis) fires, then real fires (`game-loop.md` §3.1 step 4).
5. Decals; 6. AI target ranges. (No water effect.)
7. If the update flag is down: lethal pressure = 0 (written directly) and **stop**.
8. **Surface** easing (§2.5).
9. **Wave step**, per tick (not scaled by dt), over all columns `i = 0..n−1` in order:
   1. height += velocity;
   2. if surface + height > top: height −= the excess (so surface + height = top) and
      velocity ×= −0.5; else if surface + height < bottom: the same against the bottom;
   3. velocity += −0.01 × height − 0.02 × velocity (using the new height and the old
      velocity).
10. **Spread and coupling**, per tick:
    1. Two identical passes over the interior columns `i = 1..n−2` in ascending order:
       left delta[i] = 0.02 × (height[i] − height[i−1]), velocity[i−1] += left delta[i];
       right delta[i] = 0.02 × (height[i] − height[i+1]), velocity[i+1] += right delta[i].
       Heights do not change during these passes, so both passes compute the same deltas
       and the velocities receive them twice.
    2. **Coupling across horizontal gaps.** For each gap in this hull's connected-gap list
       (list order): skip unless this hull is the gap's **first** linked hull (the left
       one), the gap links two hulls, is horizontal and its `Open` (0 when disabled) > 0.
       Let `s1` = this hull's surface, `s2` = the other hull's surface (raw, no submarine
       offset). Skip unless **both** lie within the gap's vertical extent
       `[gap bottom, gap top]`. Let `d = (s1 − s2) × open`. Twice:
       - `r = 0.02 × (other.height[0] − height[n−1] − d) × 0.5`; this hull's last
         column: velocity += r, height += r (and `r` is stored in its right delta[n−1]);
       - `l = 0.02 × (height[n−1] − other.height[0] + d) × 0.5` (using the just-updated
         height); the other hull's first column: velocity += l, height += l (stored in its
         left delta[0]).
       Then, if `d < 32`: other.height[0] = d / 2 and height[n−1] = −d / 2 (the two edge
       points meet). Note `d` may be negative, so this snap also happens for any
       negative `d`.
       This writes into the other hull's arrays even if that hull's update flag is down,
       and the result depends on whether the other hull already ran this tick (hull-list
       order).
    3. Two identical passes over `i = 1..n−2`: height[i−1] += left delta[i],
       height[i+1] += right delta[i] (the deltas from 10.1; the edge entries written in
       10.2 are not used here).
11. **Lethal pressure decay and sleep**, only if water < volume:
    - lethal pressure −= 10 × max((100 − water %)/10, 1) × dt — i.e. 10/s when ≥ 90 %
      full, rising linearly to 100/s for an empty hull;
    - if water ≤ 0: **[client build, single player included]** if the draw surface is still more than 1 px above the
      bottom, stop here; then, if any interior column (`1..n−2`) has height > 0.1
      (signed: troughs do not count), stop here; else **clear the update flag**.
    A hull with water ≥ volume never decays lethal pressure in its own update.

### 3.1 Worked example: one wave column

Hull W = 64 → n = 3; surface 50, bottom 0, top 100; heights `[0, 10, 0]`, velocities 0.
Step 9 (column 1): height 10 + 0 = 10; inside; velocity = −0.01·10 = −0.1.
Step 10.1 (i = 1 only), each pass: left delta = 0.02·(10 − 0) = 0.2 → velocity[0] += 0.2;
right delta = 0.2 → velocity[2] += 0.2. After two passes velocities `[0.4, −0.1, 0.4]`.
Step 10.3, two passes: height[0] += 0.2 twice, height[2] += 0.2 twice → heights
`[0.4, 10, 0.4]`. (Column 1 itself loses height only through its velocity in later
ticks.)

## 4. Gap state and linking

### 4.1 State

| Field | Initial | Notes |
|---|---|---|
| rect | from data | hidden coordinates |
| horizontal | data / rule | §4.2 |
| diagonal | false | sloped-wall gaps; water still uses only `horizontal` |
| open | 1.0 | 0..1; §4.6 |
| linked hulls | found | 0, 1 or 2 entries (§4.3) |
| flow target hull | first found hull | §5.2 |
| flow force | (0, 0) | per run; read by bodies through the smoothed force |
| smoothed flow force | (0, 0) | §5.3 |
| opened timer | 1.0 | §5.3 |
| update counter | 0 | §5.1 |
| water moved this tick | 0 | reset every tick before gaps (`game-loop.md` §3 item 3) |
| overlap reduction | 0 | §4.7, recomputed when dirty |
| overlapping gaps | empty | §4.7 |
| higher / lower surface | 0 | only for client particles |
| connected door / wall | none | set by the door or wall that owns the gap |
| "disable hull rechecks" | false | true for docking gaps (§4.5) |
| creation index | global counter | every entity takes the next value at construction |

- **Size** = rect height for a horizontal gap, rect width for a vertical one.
- **Room-to-room** ⇔ exactly 2 linked entries. 1 entry = **room-to-outside**. 0 = unlinked.
- **Pressure distribution speed** = size / 100 × open (raw open, not reduced by overlaps).

### 4.2 Orientation

"Horizontal" means water and characters move **horizontally** through it (an opening in a
vertical wall). Rules: `submarine-format.md` §3.5 item 2 for loaded gaps; gaps created in
code get it from the creator (door: the opposite of the door's own orientation; wall
damage: from the wall and its rotation; docking: from the port). A door with automatic gap
orientation may re-orient its gap after loading (`AutoOrient`): probe the four rect edge
midpoints **without** tolerance (left/right at mid-height, top/bottom at mid-width) with
the lookup of §4.3; horizontal if left and right find two different hulls, else vertical
if top and bottom find two different hulls, else horizontal if exactly one of left/right
finds a hull, else vertical if exactly one of top/bottom does, else unchanged.
Re-orienting does not re-link by itself; the next re-link (§4.4) uses the new orientation.

### 4.3 Linking: how a gap finds its hulls

1. Unregister this gap from every hull it is linked to (remove it from their
   connected-gap lists) and clear the links.
2. Two search points, 1 px outside the rect:
   - horizontal: `(X − 1, Y − H/2)` and `(X + W + 1, Y − H/2)` (left, right);
   - vertical: `(X + W/2, Y + 1)` and `(X + W/2, Y − H − 1)` (above, below).
   `H/2` and `W/2` are (int) divisions (the point's Y/X is an integer).
3. For each point, **hull lookup** (`FindHullUnoptimized`, hidden coordinates, inclusive):
   - walk the **global hull list in list order** (all hulls of all submarines, plus hulls
     without a submarine; hulls created by docking ports included; removed hulls are no
     longer in the list);
   - return the **first** hull whose rect contains the point **inclusively**:
     `X ≤ px ≤ X + W` and `Y − H ≤ py ≤ Y` (edges and corners count);
   - **no submarine filter**: a hull of any submarine can match. In practice each
     submarine occupies its own region of hidden space, so only hulls of the same
     submarine are near (derived; relies on `submarine-format.md` §5 step 3);
   - overlapping or touching hulls: the earlier one in the hull list wins.
   The original then repeats the lookup for a point that found nothing, with identical
   arguments, so the retry can never succeed; Abyssal does one lookup.
4. If neither point found a hull: no links (unlinked gap); the flow target is left as it
   was. If only the second point found one, swap so the found hull is first.
5. Flow target hull = first hull.
6. Append the found hulls in order (first, then second if any). **The same hull may be
   appended twice** when both points fall in one hull; that gap then counts as
   room-to-room with both links equal (§14).
7. Register with each found hull (append to its connected-gap list if not already there),
   **unless the gap is disabled**. Mark every gap in each found hull's connected-gap list
   as "overlap dirty".

Resulting invariant for room-to-room gaps found this way: first hull = **left** (horizontal)
or **upper** (vertical); second = right or lower. A room-to-outside gap's single hull is
always first. The water rules (§7) depend on this order.

The other lookup, `FindHull` (used by characters, items, fires, not by gap linking): try
the guess hull first (world or local rect, inclusive by default); then for each entity
grid in grid-list order, skip grids of submarines that are still loading or whose
borders (moved to world or hidden position, padded by 128 px) do not contain the point;
convert the point to the submarine's local frame; return the first hull of the grid cell
that contains it. Grid cell order belongs to a later spec (UNVERIFIED in detail). It is
listed here only so the two lookups are not confused.

### 4.4 When linking runs again

Linking (§4.3) runs:
- when a gap is **constructed** (loading, a door creating its gap, wall damage opening a
  gap, docking, editor placement) — during loading the hulls may not yet be at their final
  positions, so this first result is provisional;
- when the gap's rect is set (editor resize) or the gap is **moved** (including the
  load-time move by the hidden position and submarine flips), unless it has "disable hull
  rechecks". An editor resize re-links when the rect changes, **before** the orientation
  is recomputed from the new rect at the end of the resize (horizontal = width < height);
  that orientation change does not re-link, so the links computed with the old
  orientation stay until the next re-link (`sub-editor/04-hulls-gaps-waypoints.md` §5.2);
- in the gap's map-loaded step, unless "disable hull rechecks";
- in the global **re-link of all gaps** (`Gap.UpdateHulls`): for every gap in gap-list
  order, first drop links to removed hulls (also for "disable hull rechecks" gaps), then
  re-run §4.3 unless "disable hull rechecks". The global re-link is called when a hull is
  constructed, resized, moved or removed while its submarine is not loading (removal: only
  for hulls with a submarine that is neither loading nor unloading; the lightweight
  "shallow" removal also for hulls without a submarine); at the end of map loading
  (`MapEntity.MapLoaded` with hull updates); after a submarine flip; by outpost generation.

Linking does **not** run when a door opens or closes, when a wall gap's open amount changes,
or when a gap is re-oriented. After loading completes, the final links of every
non-docking gap therefore come from the end-of-load global re-link, with all hulls in place
and door re-orientation applied (derived from the order: entity map-loaded steps first, then
the global re-link).

### 4.5 Docking gaps (explicit links)

When two ports dock, the port creates two small hulls (one per submarine, in each
submarine's hidden space, wet rooms, ids freed, not saved) and one gap belonging to the
first submarine. The gap's own construction-time linking (§4.3) registers it with whatever
it finds in the first submarine's space (normally the first docking hull). The port then
**replaces the links** with exactly the two docking hulls, ordered left/right (horizontal
port) or upper/lower (vertical hatch) by world rect, and sets "disable hull rechecks" (also
on the ports' own door gaps, to which it adds the docking hull on its side and reorders
them left-first / upper-first). It does not add the gap to the second docking hull's
connected-gap list, so that hull does not know about the gap (derived; affects wave
coupling only from the first hull's side, flow forces on bodies in the second hull, overlap
detection and outside propagation; UNVERIFIED in game). Such gaps link hulls of **different
submarines**; §7.1 handles the offset. Docking geometry itself belongs to a later docking
spec.

### 4.6 Open amount and disabled gaps

- Setting `open`: NaN ignored; if the new value is larger than the current one, the opened
  timer restarts at 1.0; clamp to `[0, 1]`; if it changed by more than 10⁻⁴ (relative
  "nearly equal" test), mark this gap and its known overlapping gaps overlap-dirty, and
  inform path waypoints above a door-less vertical gap when it becomes fully open or stops
  being fully open (AI).
- Writers: doors (each item update: open state, or 1 when broken), walls (damage ratio →
  open amount; the gap is removed when repaired below the leak threshold), docking. Gaps
  loaded from a `.sub` start fully open unless a door sets them (`submarine-format.md`
  §3.5 item 5).
- **Disabled** gaps (`IsDisabled`): `Open` reads 0, the gap's update returns immediately,
  and it is removed from (or never added to) its hulls' connected-gap lists, so hulls,
  bodies and other gaps ignore it. Its links are still found. Re-enabling registers it
  again. Both changes mark the hulls' gaps overlap-dirty.

### 4.7 Overlapping gaps

Several gaps can cover the same opening (e.g. a door gap and a wall-damage gap). The less
open one has its flow reduced. When a gap runs with its overlap data dirty (§5.2 step 1):

1. Reduction = 0; list cleared.
2. For each linked hull (in link order), for each gap in that hull's connected-gap list
   (list order), skipping itself, disabled gaps and gaps whose room-to-room-ness differs:
   if the other gap is **more open**, or equally open with a **smaller creation index**,
   intersect the two rects (in world-style orientation); if the intersection has positive
   width and height, add `overlap fraction × other.open` to the reduction (fraction =
   intersection height / own height for horizontal gaps, intersection width / own width
   for vertical ones) and remember the other gap. After each candidate, if the reduction is
   ≥ 1, set it to 1 and stop scanning **this hull's** list (the next linked hull is still
   scanned and may add more, but the clamp applies again after each addition, so the
   result never exceeds 1).
3. A room-to-room gap that overlaps this one and links the same two hulls is met in both
   hulls' lists and is **counted twice** (derived quirk; reproduce).

The reduction multiplies water flow (§7, §8) by `(1 − reduction)`; it does not affect the
oxygen rule, lethal pressure rates or the pressure distribution speed.

## 5. Gap update (every tick, in shuffled order)

### 5.1 Throttling

As `game-loop.md` §3.2 (interval 1/4/8 ticks from lethal pressure and the **previous**
flow force, counter, dt = step × counter). Additions:
- the interval test uses the flow force left by the gap's last run (it is not cleared
  between runs), so a gap whose last run moved nothing (including a newly created gap)
  waits 8 ticks;
- "exactly one of the hulls has lethal pressure" compares `lethal > 0` of the two linked
  hulls;
- the counter starts at 0, so a new gap first runs on its 8th tick with dt = 8 × step;
- with dt scaled, the amount moved per run grows with dt but the stored flow force is
  normalised back to a per-tick amount (§5.2), so the throttle state is stable.

### 5.2 Steps of a running gap

1. If overlap-dirty: recompute overlaps (§4.7), clear the flag.
2. Flow force = (0, 0). Count down the outside-collider raycast timer by dt.
3. If room-to-room-ness changed since the last run: refresh the outside collider (a
   physics edge that keeps ragdolls out of level walls next to an outside gap; it only
   does work when a level is loaded, §5.4, §8.5).
4. If `open` is exactly 0 or there are no links: smoothed force = (0, 0); stop.
5. If both links are the same hull: stop (smoothed force keeps its value).
6. Oxygen equalisation (§6).
7. One link → room-to-outside (§8); two links → room-to-room (§7).
8. Clamp the flow force to ±500 per axis.
9. Smoothing (§5.3); opened timer −= dt.
10. **[client]** Particles (§11).

Water and oxygen changes go through the hull setters and are visible at once to every gap
that runs later in the same tick.

"Flow force" written by the water rules is always **amount moved this run × step / dt**,
i.e. the amount per tick, so its magnitude is a rate (px² per tick), not a physical force.

### 5.3 Smoothed flow force and opened timer

If the opened timer is > 0 and the new (clamped) flow force is **longer** than the smoothed
one, the smoothed force jumps to the new force; otherwise
`smoothed = lerp(smoothed, force, 5 × dt)` (per component). The opened timer starts at 1.0
at construction and restarts at 1.0 whenever `open` increases; it only counts down while
the gap runs past step 5. Readers of the smoothed force: items in the gap's hulls, ragdolls
(§10), debug arrows and vertical-gap particles.

### 5.4 The outside barrier (exact; settled 2026-12-22)

Sources: `S/Map/Gap.cs` (constructor, `Update`, `RefreshOutsideCollider`,
`UpdateOutsideColliderState`), `S/Characters/Animation/Ragdoll.cs` (`PreventOutsideCollision`),
`S/Map/Submarine.cs` (`CheckVisibility`), `S/Map/Levels/Level.cs` (`GetCells`).

An opening that leads straight into rock or another vessel gets a wall that only characters feel.
- **Body**: every gap owns a static edge as long as the longer side of its rectangle, centred on
  the body, category Wall, collides with Character only, disabled at first, removed with the gap.
- **Who asks**: each character in a submarine, every tick after its hull detection
  (`ragdoll.md` §5 step 8), for every gap of its hull that leads outside and lies on its side
  (horizontal gap: its y within the gap's, edges included, and the sign of its x against the
  hull's centre equals the sign of the gap's centre; vertical gap: the same with x and y
  swapped). Also the gap itself, in a run in which its room-to-room-ness changed, and once at
  creation.
- **A refresh**: a room-to-room gap, a closed one (open ≤ 0), one without a submarine or without
  a hull → the barrier goes off. Otherwise, only when the gap's timer has run out (≤ 0): test
  (below), then timer := **0.1 s** when the barrier is on, else **1.5 s**. The timer counts down
  by the run's dt in every run of the gap (§5.1, §5.2 step 2), so it is throttled like the gap.
- **The test**, only with a level: out = the direction from the hull's centre to the gap's, along
  the gap's axis (sign, 0 when equal); c = the gap's world centre.
  1. c lies inside a level cell (cells of the grid square and its neighbours, extra walls
     included) → on, at c, across `out`.
  2. A ray from c, 5 m along `out`, against Level, Wall and repairable-wall fixtures, not
     sensors, not the hull fixtures of any submarine body, not platforms, stairs and missing wall
     sections. A fixture the ray starts in does not count (the wall around a breach).
     Nothing hit → off. The body of the gap's **own** submarine hit → nothing changes (double
     walls). Anything else → on, at the hit point, across the hit's normal.
- The place is converted from the world into the submarine's hidden space; the edge does not
  follow the submarine between two tests.

The barrier stands where the rock begins, not in the opening: with rock 2 m away a character can
still step out into the space between, where it leaves the hull (`ragdoll.md` §12.1).

Example: a breach 200 px high, rock 80 px to the right of its centre, out = (1, 0), normal
(−1, 0): a vertical edge 200 px long, 80 px to the right of the breach, tested every 0.1 s
while somebody stands beside it.

## 6. Oxygen equalisation

Only for gaps with **two** links. Room-to-outside gaps do **not** exchange oxygen with the
outside (a breached hull keeps its oxygen; only water rises).

1. Horizontal gaps only: if the higher of (first hull's world surface + its **last** wave
   height) and (second hull's world surface + its **first** wave height) is **above the
   gap's world top**, nothing happens. Vertical gaps exchange oxygen regardless of water.
2. Target share of the first hull = (O1 + O2) × V1 / (V1 + V2). Move
   `δ = clamp(share − O1, −30 000 × dt, +30 000 × dt)`: O1 += δ, O2 −= δ (setters, so
   each result is clamped to `[0, volume]`; the clamp can create or destroy oxygen when a
   value would leave its range).

Example: two 200×100 hulls (V = 20 000), O1 = 20 000, O2 = 0, gap runs with dt = 8/60:
share = 10 000, δ = −10 000 → clamped to −4 000: O1 = 16 000, O2 = 4 000 (ignoring the
0.3/s deterioration, which removes 0.005 per hull per tick).

## 7. Room-to-room water

Notation: hull 1 = first link (left / upper), hull 2 = second (right / lower); `Wk`, `Vk`,
`Pk` (pressure), `Sk` (surface), `yk[]` (wave heights), `nk` columns.
`sizeMod = size / 100 × open × (1 − overlap reduction)`.

### 7.1 Submarine offset

If hull 1 belongs to a different submarine than the gap, `off = gap sub Position − hull 1
sub Position`; else if hull 2 belongs to a different submarine, `off = hull 2 sub Position
− gap sub Position`; else `off = 0`. Only `off.y` is used; it is added to hull 2's surface
and pressure to bring them into hull 1's frame (and subtracted from hull 1's values when
writing hull 2's pressure). Only docking gaps (§4.5) have a non-zero offset. A gap with no
submarine linking hulls that have one would fail here in the original (§14).

### 7.2 Horizontal gap

0. If W1 ≤ 0 and W2 ≤ 0: return (skips §7.4 too).
1. **Contact test**: if max(S1 + y1[n1−1], S2 + off + y2[0]) is **not above** the gap's
   bottom (`Y − size`), no water moves; go to §7.4.
2. Direction: from hull 1 to hull 2 if `P1 > P2 + off`, otherwise from hull 2 to hull 1
   (ties count as hull 2 → hull 1, with a zero amount).
3. Source must have water (`W > 0`), else **return** (skips §7.4).
4. Amount `δ = min(|ΔP| × 300 × sizeMod × dt, min(W_src, V_src))`, then
   `δ = min(δ, 1.05 × V_dst − W_dst)` (never negative, as water ≤ 1.05 V). `ΔP` is the
   pressure difference in the flow direction (≥ 0).
5. Apply: destination += δ, source −= δ (setters); water moved this tick += δ.
6. If the destination is now overfull (W > V): destination pressure = max(its pressure,
   average of both pressures) (both in the destination's frame).
7. Flow force = (±δ × step / dt, 0), sign = direction of flow (+x towards hull 2).
8. **Waves**: if δ > 1.5 and off = 0: `avg = (S1 + S2) / 2`;
   for hull 1, if W1 < V1 / 1.05 and S1 + y1[n1−1] < gap top: set the **velocity** of its
   last two columns to `(avg − (S1 + y1[n1−1])) × 0.1`; for hull 2, if W2 < V2 / 1.05 and
   S2 + y2[0] < gap top: set the velocity of its first two columns to
   `(avg − (S2 + y2[0])) × 0.1`. (Assignment, not addition; uses the surfaces, which only
   change in the hull update, and the wave heights at this moment.)

Surfaces lag the water by the easing (§2.5), so the contact test and the wave rule see the
level of a few ticks ago, while the amount uses the immediate pressure.

### 7.3 Vertical gap

0. If W1 ≤ 0 and W2 ≤ 0: return (skips §7.4).
1. **Up** (lower room pushes into the upper one) if `P2 + off > P1` and W2 > 0:
   `δ = min(W2 + 0.05 × V2, 8000 × sizeMod × dt)` — the first bound is literally
   "water − volume + 1.05 × volume", which exceeds the water present, so effectively only
   the rate limits; then reduce δ so W1 + δ ≤ 1.05 × V1; then δ = max(δ, 0). Apply
   W1 += δ, W2 −= δ (the setter clamps W2 at 0, so up to 5 % of V2 of water can be
   **created** when δ > W2; derived quirk). Water moved += δ. Flow force =
   `(0, min(min(P2 + off − P1, 200), δ × step / dt))` (upwards). Flow target = hull 1. If
   hull 1 is now overfull: P1 = max(P1, average of P1 and P2 + off).
   Because pressure equals the water level until a hull is overfull, this branch normally
   only fires when the lower hull is overfull and its pressure has risen above the upper
   hull's floor/level.
2. Else **down**, if W1 > 0: flow target = hull 2; `δ = min(W1, 25 000 × sizeMod × dt)`,
   reduced so W2 + δ ≤ 1.05 × V2 (may go negative if W2 was already above that — cannot
   happen with the setter clamp, so δ ≥ 0). Apply W1 −= δ, W2 += δ; water moved += δ. Flow
   force = (y1[col(gap X)] − y1[col(gap X + W)], clamp(−δ × step / dt, −200, 0)) where
   `col` is the column index of §2.7 in hull 1. If hull 2 is now overfull:
   P2 = max(P2, average of (P1 − off) and P2).
   Water drains down **regardless of the lower room's level** (only its capacity limits),
   so a hole in a floor empties the upper room into the lower one completely.
3. Otherwise nothing moves. Vertical gaps never create waves.

### 7.4 Lethal pressure between two rooms

Runs after §7.2/§7.3 unless they returned early (steps 0 and 3 of §7.2, step 0 of §7.3),
and only if `open > 0` (always true here):
- if both hulls are "full" (W > V / 1.05, i.e. above ≈ 95.24 % of their volume): move each
  hull's lethal pressure toward the **average** of the two (computed once, before either
  change) by at most `15 × pressure distribution speed × dt`;
- otherwise: both hulls' lethal pressure −= `10 × pressure distribution speed × dt`.

### 7.5 Worked example: horizontal

Hull L: rect (0, 100, 200, 100); hull R: (200, 100, 200, 100) (touching, V = 20 000,
8 columns each). Gap: horizontal, (195, 100, 10, 100), size 100, open 1, no overlaps
(search points (194, 50) → L, (206, 50) → R). L loaded with W = 10 000: surface = pressure
= 50 (§2.9); R empty: surface = pressure = 0, update flag down.

- Ticks 1–7: gap waits (interval 8).
- Tick 8, dt = 8/60: oxygen equal → δ = 0. Contact: max(50, 0) > 0. P_L = 50 > P_R = 0 →
  L → R. δ = min(50 × 300 × 1 × 8/60 = 2000, 10 000) = 2000; capacity 21 000 → 2000.
  W_L = 8000 (P 40), W_R = 2000 (P 10, update flag up). Force = (2000 × (1/60)/(8/60),
  0) = (250, 0). Waves: avg = (50 + 0)/2 = 25; L's last two columns get velocity
  (25 − (50 + y_L[7])) × 0.1 and R's first two (25 − (0 + y_R[0])) × 0.1. The edge
  heights are **not** 0 here: both surfaces lie inside the gap's extent `[0, 100]`
  (R's surface sits exactly on the gap bottom, inclusive), so the coupling of §3 step
  10.2 has run in L's update every tick since tick 1 with d = 50 and moved y_L[7] and
  y_R[0] (≈ −18.8 and +5.9 at tick 8, measured in Abyssal). With flat edges the values
  would be −2.5 and +2.5. Not both full → both lethal −= 10 ×
  1 × 8/60 (stay 0). Opened timer 1 > 0 and 250 > 0 → smoothed = (250, 0); timer
  0.8667.
- Tick 9: interval 1 (force² = 62 500 > 10). dt = 1/60: δ = (40 − 10) × 300/60 = 150 →
  W_L 7850 (P 39.25), W_R 2150 (P 10.75). Force (150, 0); shorter than 250 → smoothed =
  250 + (150 − 250) × 5/60 = 241.67.
- Tick 10: δ = 28.5 × 5 = 142.5 → P 38.5375 / 11.4625.

In general, for two hulls of widths A and B, one run multiplies the pressure difference by
`1 − 300 × sizeMod × dt × (1/A + 1/B)` (here 0.95 per tick, 0.8 per 4-tick run, 0.6 per
8-tick run) while no limit is hit; the force magnitude is `ΔP × 300 × sizeMod × step`
(here 5 × ΔP) independent of dt, so this pair stays at interval 1 while ΔP > 0.632, at 4
while 0.2 < ΔP ≤ 0.632, and at 8 below 0.2. The factor is not guaranteed to stay positive
(wide openings between narrow hulls overshoot and oscillate); reproduce as is.

### 7.6 Worked example: vertical

Upper U: (0, 200, 200, 100) (bottom 100); lower D: (0, 100, 200, 100). Gap vertical
(50, 105, 100, 10), size 100, open 1 (search points (100, 106) → U, (100, 94) → D).
W_U = 5000 (P = 125), D empty (P = 0).

- Tick 8, dt = 8/60: up? 0 > 125 no. Down: δ = min(5000, 25 000 × 8/60 = 3333.33) →
  W_U 1666.67 (P 108.33), W_D 3333.33 (P 16.67). Force = (0 (flat waves),
  clamp(−3333.33/8, −200, 0) = −200). Interval → 1.
- Ticks 9–12: δ = 416.67 each (25 000/60), force −200; U reaches 0 at tick 12 (up to
  `f32` rounding; any residue drains the next tick).
- Afterwards the force is 0 → interval 8; D keeps 5000 (P 25).

## 8. Room-to-outside water

Only hull 1 exists. The outside is an unlimited reservoir: there is **no outside water
level, no depth term and no check whether the opening is "under water"**.

### 8.1 Inflow

`sizeModOut = size × open² × (1 − overlap reduction)` (note: size not divided by 100, open
squared). `δ = 500 × sizeModOut × dt`, limited to `1.05 × V1 − W1`. W1 += δ (setter).
The outside inflow does **not** count into "water moved this tick" of this gap.

### 8.2 Pressure and lethal pressure

1. If W1 > V1 after the inflow: P1 += 100 × dt (overpressure head rises while the hull is
   overfull and leaking).
2. Flow target = hull 1.
3. **Horizontal gap**: flow force x = −δ × step/dt if the gap's X is right of the hull's
   centre (`X1 + W1/2`, float), else +δ × step/dt (water flows inward). Then:
   - if W1 < V1 / 1.05 **and** S1 < gap top: make a wave on the leaking side (§8.3);
   - **otherwise** (the hull is ≈ full **or** its surface has reached the top of the
     opening): lethal pressure += `B × pressure distribution speed × dt`, with B = 100
     when the gap's submarine is at **damage depth** (§8.5), else 15.
4. **Vertical gap**: flow force y = −δ × step/dt if the gap's Y (top edge) is above the
   hull's centre (`Y1 − H1/2`, float) (water falls in from above), else +δ × step/dt; if
   W1 ≥ V1 / 1.05: lethal pressure += B × pressure distribution speed × dt (same B).
   Vertical outside gaps make no waves.
5. If the hull's lethal pressure is now > 0: outside propagation (§8.4) with
   `maxFlow = 500 × sizeModOut × dt` (the unlimited inflow amount).

Note in 3: a horizontal breach low in a half-full room already adds lethal pressure once the
(eased) surface is above the breach's top; the hull's own decay (§3 step 11, ≥ 10/s and
50/s at half full) normally outweighs it until the hull is full.

### 8.3 Leak waves

On the leaking side (right edge: columns n−1 and n−2; left edge: columns 0 and 1): let
`v = ((gap Y − (int)(gap H / 2)) − (S1 + y1[edge])) × min(|force.x| / 200, 1)`. If v > 0,
add `v × dt` to the velocity of both columns.

### 8.4 Outside propagation to connected hulls

Purpose: when a hull open to the outside is under lethal pressure, water also reaches
connected rooms as if they were open to the outside, so internal gaps do not slow a flood
down. Uses a shared "visited" set (cleared at the start), initially containing the origin
hull.

For each gap in the origin hull's connected-gap list (list order), skipping this gap,
non-room-to-room gaps and gaps with raw `open` ≤ 0, take the hull on its other side (none
→ skip; the origin's direct neighbours are **not** checked against the visited set) and
**visit** it through that gap with the current `maxFlow`:

1. `maxFlow = min(maxFlow, that gap's unlimited inflow amount for its own size/open/overlap
   with the outside gap's dt) × 0.95`.
2. If the hull on the other side of that gap (the hull we came from) is not in the target
   hull's link set (hull-to-hull editor links forming one room — tested as "source's link
   list contains target"): `maxFlow × 0.5`.
3. `maxFlow −=` that gap's water moved this tick. If ≤ 0.001: stop this branch.
4. Mark the target visited; that gap's water moved += maxFlow; target water += maxFlow
   (setter; excess over 1.05 V is lost).
5. If the target is now overfull: target lethal = max(target lethal,
   lerp(target lethal, origin lethal, 0.1)).
6. If the target's lethal pressure ≤ 0 or its water < its volume: stop this branch.
7. Otherwise recurse through the target's connected gaps with the same filters, skipping
   the gap we came through and hulls already visited, passing the reduced maxFlow.

The per-gap "water moved this tick" (reset every tick before the gap loop) caps the total a
gap carries in one tick across several outside leaks and normal room-to-room flow of gaps
that already ran this tick (shuffled order matters, §11).

### 8.5 With and without a level

- The inflow (§8.1), overpressure (§8.2 step 1), waves and propagation **do not depend on a
  level** or on depth. Whenever map entities update, water enters every hull through its
  open outside gaps.
- The level only enters through **damage depth**: the submarine is at damage depth when a
  level is loaded, the submarine has a body, and its real-world depth exceeds both the
  level's crush depth and the submarine's own crush depth (real-world depth:
  `level-generation.md` §25; sub crush depth and the cosmetic variant: `physics.md`
  §6.8.5). Then lethal pressure builds with 100 instead of 15. A gap without a
  submarine never counts as at damage depth.
- The outside collider (§5.2 step 3) only raycasts with a level loaded; without one it
  stays as it was (initially disabled).
- **No level** — the original's cases:
  - the sub editor in **editing** mode does not update map entities at all: no water,
    oxygen or wave simulation (water amounts only change through the edit cheat or
    properties);
  - the sub editor's **test mode** runs the normal game screen without a level: hulls and
    gaps update every tick, so **water does enter through outside gaps** (door gaps leading
    outside, wall breaches) at the full rate, overfull hulls build overpressure, and lethal
    pressure builds with B = 15 (never 100);
  - the character editor also updates map entities (its test submarine floods the same
    way).
  Abyssal's submarine view (no level) should match test mode when it runs the simulation:
  a vanilla submarine has **no open outside gaps** except open airlock doors and damaged
  walls, so it stays dry unless such an opening exists (derived; UNVERIFIED in test mode).

### 8.6 Worked example

Hull (0, 100, 200, 100), V = 20 000, empty. Wall-damage gap, horizontal,
(198, 50, 4, 50): size 50, open 0.5; search points (197, 25) → the hull, (203, 25) → none.

- Tick 8, dt = 8/60: δ = 500 × 50 × 0.25 × 8/60 = 833.33 → W = 833.33 (P = 4.17).
  Gap X 198 > centre 100 → force x = −833.33 × (1/60)/(8/60) = −104.17. W < 19 047.6
  and S = 0 < 50 → wave on the right edge: v = (50 − 25 − 0) × min(104.17/200, 1) =
  13.02; columns 7 and 6 get velocity += 13.02 × 8/60 = 1.736. Lethal 0 → no
  propagation. Smoothed force = (−104.17, 0).
- Then interval 4 (room-to-outside, force² ≈ 10 851): δ = 416.67 per run, 6250 px²/s.
  The hull reaches its volume after 3.2 s, then 1.05 V, with P rising 100/s while
  overfull.
- Lethal pressure: once W ≥ V the hull stops decaying it and the gap adds
  15 × 0.25 = 3.75 /s → 80 (character implosion threshold, §9) after ≈ 21 s; at damage
  depth 25 /s → 3.2 s.

## 9. Readers of pressure and water (hooks)

- Characters: lethal pressure ≥ 80 (or being outside any hull) with no pressure protection →
  pressure timer and implosion; lethal > 0 counts as "dangerous pressure" for AI and HUD;
  head under water uses the water level instead of hull oxygen (character spec).
- Water detector item: high-pressure output when lethal > 5 (or no hull); water % outputs.
- AI hints and suit decisions read lethal > 0 / > 5, water %, oxygen %.
- Items and ragdolls: "in water" from the surface; submarine buoyancy reads the total
  water volume of its hulls (`SubmarineBody`).
- Room-to-room water rules read pressure (§7).

## 10. Other writers (hooks; formulas belong to their specs)

- **Characters** (character stage, before hulls): breathing removes 700 × dt oxygen from
  the current hull when the character's own oxygen is below 98 % of the hull's oxygen %.
- **Status effects** may set water or oxygen through properties.
- **Fires** (inside the hull update): oxygen use, water evaporation (§2.11).
- **Items** (item stage, after gaps): pumps move water; pumping into an overfull hull
  raises its pressure height by 30 × dt, and adds lethal pressure 15 × dt only for pumps
  with `CanCauseLethalPressure` (no vanilla pump has it; `pumps-vents-oxygen.md` §3).
  Vents and oxygen generators add oxygen, growables add oxygen (`growables.md` §11).
- **Round start**: ballast neutralisation sets ballast hull water; wreck flooding at level
  generation sets water with the server-and-client stream (level spec).
- **Bodies**: items get `smoothed force / max(distance² / 1000, 1) × dt` from every open
  connected gap of their hull (applied when its squared length > 0.01); ragdolls use the
  smoothed forces of open gaps of their hull (ragdoll spec).
- **Client cheat**: "editwater" adds/removes 100 000 × dt per held mouse button, fills to
  1.05 V or empties on double click, and syncs to the server (permission-checked there).

## 11. Order and randomness inside a tick

1. Characters consume oxygen; status effects (`game-loop.md` §7 steps 1–2).
2. **Hulls** in hull-list order (§3). Coupling writes into neighbours' wave arrays, so the
   result depends on the list order of the two hulls.
3. **Every gap's "water moved this tick" is reset**, then the gap list is copied and
   **shuffled** (Fisher–Yates from the last index down, drawing `Int(i + 1)` from the
   **unsynced** stream, `random.md` §3.1, `game-loop.md` §3 item 3). Gaps run in that
   order (§5). Each change is immediate, so with several gaps on one room the shuffled
   order decides which gap moves water first and how the per-tick outside propagation
   caps (§8.4) apply. The shuffle is not synchronised: **water simulation is not
   bit-deterministic across machines** and multiplayer relies on server corrections (§12).
4. Items (pumps, vents, …) then bodies (`game-loop.md` §7 steps 5–6).

Other randomness: a gap draws its glow phase (one unsynced float in [0, 1)) at
construction — this consumes the unsynced stream; client particles draw from the unsynced
stream. Nothing in the water, oxygen or pressure formulas draws random numbers.

Both sides run the full simulation: clients run the same hull and gap updates as the
server (no authority checks in the water code).

## 12. Network (fields only; wire format later)

- Hulls are server-serialisable entities. A **status** event carries: oxygen % (clamped to
  0..100, ranged 8-bit), water volume (raw 32-bit float), fire count (0..16) and per fire
  normalised x, y and width (8-bit each). Other hull events: background sections, decals,
  ballast flora (`ballast-flora.md` §19).
- **[server]** Status events are created only if some client's character or spectator
  position is within 20 000 px of the hull (hulls with freed ids — docking hulls — never):
  when water changed by > 10 % of the volume, oxygen by > 5 points or the fire count
  changed, and at least 0.5 s passed since the last one; or unconditionally every 5 s.
- **[client]** On receipt the values are stored and applied immediately (water through the
  setter, oxygen % through its setter, fires matched by index) unless a local edit happened
  within the last 0.5 s; then they apply when that delay runs out (checked every tick in
  the hull update). Surfaces are not snapped; they ease toward the new level.
- **Gaps are not network entities.** Their open amount reaches clients through the owning
  door's state and the wall's damage events; links are recomputed locally.
- Clients may send a status event for console water/fire edits (permission-checked).

## 13. What the renderer reads

`world-rendering.md` §6.1–6.4. Per hull: the rect, the submarine draw position, the
**draw surface** (not the simulated surface), the wave heights per column (each 32-px quad
between columns i and i+1 uses heights i and i+1), and the **update flag** (a hull whose
flag is down is drawn as all air, whatever its water amount). Per gap (client): smoothed and
current flow force, flow target hull, higher/lower surface and open, for particles and
debug drawing.

## 14. Edge cases

- **Zero width**: one wave column; water / W is NaN (0/0) so pressure and surface become
  NaN; a horizontal room-to-room flow would index column −1 (crash in the original). Zero
  height: volume 0 → water and oxygen clamp to 0, oxygen % reads 100, water % is NaN. Not
  present in vanilla data (§2.1). Abyssal: reject or ignore such hulls with a reported
  error instead of crashing (no observable difference for valid content).
- **Hull without gaps**: water only changes through items, effects, fires and edits; the
  update flag clears once it is dry and settled.
- **Unlinked gap** (no hull found): does nothing except zero its smoothed force.
- **Both search points in the same hull**: two equal links; counts as room-to-room;
  the update stops at §5.2 step 5 every run, so it never moves water or oxygen, but it
  still appears (once) in that hull's gap list and takes part in overlap calculations as a
  room-to-room gap. If horizontal and open, wave coupling (§3 step 10.2) treats it as a
  link from the hull to itself: with the surface inside the gap's extent, d = 0, and the
  hull's last and first columns are coupled and then both snapped to 0.
- **Gaps between submarines** (docking): §4.5 and §7.1; waves are not disturbed by flow
  when the offset is non-zero; coupling uses raw surfaces without the offset.
- **Gap without submarine linking hulls of a submarine**: the offset computation reads the
  gap's missing submarine and fails in the original (no such case in vanilla content
  known; Abyssal: treat the missing submarine as offset 0 and log).
- **Water above volume**: allowed up to 1.05 V (§2.2); surfaces may exceed the top; the
  wave clamp then pushes wave heights negative.
- **NaN guards**: water and oxygen setters ignore NaN/±∞; open ignores NaN (+∞ clamps to
  1); lethal pressure, pressure, surface and wave arrays have no guard.
- **Hull removal**: removed from the hull list; when its submarine is not loading or
  unloading, all items and all gaps re-link (§4.4) — gaps drop the removed link (a
  room-to-room gap may become room-to-outside and start flooding the remaining hull);
  its fires are removed. **Gap removal**: removed from the gap list and from **every**
  hull's connected-gap list; its outside collider is destroyed.
- **Wall gap repaired**: open set to 0 and the gap removed; **door closed**: open 0, the
  gap stays and runs §5.2 up to step 4 each interval.

## 15. What Abyssal must reproduce exactly vs. may change

Exact (observable in single player and needed so multiplayer corrections stay small):
all constants of §1.1, the setter rules, the hull update order and wave step, the
linking rule and link order, the gap throttle with scaled dt, the oxygen, room-to-room,
room-to-outside and propagation formulas including the quirks marked "reproduce",
immediate application in gap order. The gap order itself is unsynced: Abyssal may use any
generator for the shuffle but **must shuffle** (a fixed order changes behaviour).
Free: data layout (ECS components for hull water, waves, gap state), the redundant second
lookup, NaN/crash handling of degenerate content (report instead).

## 16. Test plan

Hand-written fixtures (no install data), run with a fixed shuffle seed or with one gap so
the order does not matter:

1. **Setter**: water −5 → 0; 1.1 V → 1.05 V; NaN ignored; pressure follows the level only
   up to V; update flag rises on positive water.
2. **Load/move**: a hull with `water` = half volume starts with surface = pressure = the
   half level after the load-time move; oxygen default = volume when the attribute is
   missing.
3. **Wave step**: §3.1 numbers; bounce at the top (height that would cross the top ends at
   top − surface with velocity × −0.5).
4. **Sleep**: an emptied hull clears its flag only when interior waves ≤ 0.1 (client also
   draw surface ≤ bottom + 1); lethal pressure forced to 0 while asleep.
5. **Two hulls, horizontal gap**: §7.5 for ticks 8–10 (amounts, pressures, force,
   smoothed force, wave velocities, interval switches at ΔP 0.632 and 0.2).
6. **Two hulls, vertical gap**: §7.6 (down drain to zero, force clamp −200); and an
   up-flow case: lower hull overfull at 1.05 V with pressure raised above the upper floor.
7. **Room to outside**: §8.6 (inflow per run, interval 4, wave velocities, fill time,
   overpressure +100/s, lethal build-up 3.75/s once full, none with a level absent at
   damage depth).
8. **Propagation**: hull A with an outside gap and lethal > 0, room-to-room gap to B
   (full): B receives min(caps) × 0.95 (× 0.5 if A and B are not linked) and inherits
   lethal pressure by the 0.1 lerp; a gap that already moved water this tick caps it.
9. **Oxygen**: §6 example; horizontal gap blocked when the water is above its top;
   vertical never blocked; no oxygen loss through outside gaps.
10. **Overlaps**: a door gap and a half-open wall gap on the same opening: reduction =
    overlap fraction × other open; equal open → the newer gap is reduced; same-hulls
    double count.
11. **Linking**: touching hulls (point on a shared edge → earlier hull in the list wins);
    a gap fully inside one hull (two equal links); a gap at the sub edge (one link, left/
    upper swap); re-link after hull removal turns room-to-room into room-to-outside.
12. **Throttle**: a new gap first runs on tick 8 with dt = 8 × step; lethal mismatch
    forces interval 1.

Parity against the original (need the game, Windows build under Wine with a debug probe or
the in-game debug console):
- Load a vanilla submarine in sub editor **test mode**, open an airlock outer door (or damage
  a wall at a known spot), sample `water` per hull every second (debug draw shows hull
  water; or a Lua/C# probe printing hull water/pressure/lethal), compare curves with
  Abyssal's for 30 s. Expect small differences only from the shuffle.
- Same with two hulls connected by a door: pour water with the `editwater` cheat into one,
  open the door, compare the equalisation curve.
- Saves: a mid-flood save (water above volume) loaded in both, compare the first seconds.

## 17. Open questions / UNVERIFIED

- **UNVERIFIED** water enters in sub editor test mode through open outside gaps exactly as
  in a level (§8.5): derived from the absence of any level check; verify by opening an
  airlock in test mode.
- **UNVERIFIED** second docking hull not registered with the docking gap (§4.5): derived;
  verify by docking in game and checking that items in the second docking hull feel no gap
  force (or with a probe listing the hull's connected gaps).
- **UNVERIFIED** shipped 1.15.40.0 build identical to the reference commit for these files:
  compare the §16 parity curves.
- `FindHull` grid cell order (§4.3) belongs to the entity-grid/character spec.
- Depth and crush-depth formulas behind "damage depth" (§8.5): submarine/level spec.
- Pump, vent, oxygen generator, fire and character oxygen/pressure formulas: their specs
  (§10).

## 18. Implementation status (Abyssal)

Outside barrier (§5.4, 2026-12-22): `crates/abyssal-sim/src/sim/gap_barriers.rs`, refreshed after all
ragdolls instead of inside each one's update. A gap gets its body and its first test when a character
first stands beside it, not at creation. Tests: `crates/abyssal-sim/tests/gap_barriers.rs`.

2026-12-21: §8.5 damage depth: `sim/level.rs` `DamageDepth` is refreshed every tick before
the hulls (level loaded, sub body, real-world depth of the sub's world y deeper than the
level's crush depth and the sub's own, the smallest `CrushDepth` of its body walls that are
not indestructible); room-to-outside gaps of such a sub build lethal pressure with 100.

Glow phase (§11, 2026-12-21): `GapState::glow_phase`. Loaded gaps draw it right after the
unsynced stream is created, one `Value()` each in gap-list order (they are the stream's first
draws); runtime gaps (breaches, docking) draw it at construction after taking and freeing their
id (`water::runtime_gap_identity`). `GapSnapshot` carries `glow_phase` and the unique
`creation` index (runtime gaps can share a freed id). Test: `tests/runtime_gaps.rs`.

Implemented in `crates/abyssal-sim/src/sim/water.rs` (ECS components `HullState`,
`GapState`, resource `SubFrames`; systems in `TickSet::Hulls` and `TickSet::Gaps`,
ADR 0013):

- §2 setters (water, oxygen, lethal pressure), pressure, surface and draw surface easing,
  update flag, wave arrays; load state of §2.9 (surface at the level).
- §3 hull update: oxygen deterioration, wave step, spread, coupling across horizontal
  room-to-room gaps (including a gap linking a hull to itself), lethal decay and sleep.
- §4.3 linking at load in hidden space (first hull in list order, edges inclusive), hull
  connected-gap lists, hull-to-hull links for §8.4.
- §4.6 open setter, §4.7 overlaps (including the double count), §5 throttle with scaled
  dt, steps, force clamp and smoothing, §6 oxygen, §7 room-to-room (horizontal and
  vertical), §7.4, §8.1–§8.4 room-to-outside, leak waves, propagation. No level: B = 15
  always (§8.5).
- §11 gap shuffle with the unsynced stream (a seeded `MtRandom`).
- Debug water edit (`Simulation::edit_water`, keys F/G in `play --sub`).

Cross-submarine values are compared in world space (`SubFrames`); identical to the
original's hidden-space rule within one submarine. Docking gaps (§4.5) are created by
`sim/docking` (`docking-port.md` §24): explicit links, "disable hull rechecks", and the
global re-link of the other gaps after a docking hull is created or removed (§4.4).

Not yet (fires are implemented since, `fire.md` §22): characters, pumps/vents, wall breach gaps (structure damage), re-linking
after hull/gap changes at runtime (§4.4), door-driven open amounts each tick (`doors.md` §4.3;
doors are not simulated; open state stays as loaded), network status events (§12), the outside
collider (§5.2 step 3, needs a level), damage depth.

Tests: `crates/abyssal-sim/src/sim/water.rs` (setters, §3.1, wave bounce, sleep, lookup),
`crates/abyssal-sim/tests/simulation.rs` (§7.5, §7.6, §8.6, fill and lethal build-up, §6,
dry sub), ignored install test `every_install_sub_simulates_water` (301 subs, no NaN;
only outposts, alien ruins and wrecks take water through open outside gaps).

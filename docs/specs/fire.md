# Fire sources in hulls (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
simulates fires inside rooms: the state of a fire source, how fires are started (callers
only as hooks), how they grow, consume oxygen, are put out by water and extinguishers,
merge, spread to neighbouring rooms, which characters and items they affect, the psychosis
"fake" fires, what clients receive and what the renderer and audio read. Where a fire sits
in the tick is owned by `game-loop.md` §3.1 step 4 and `hull-water.md` §3 step 4; the
hull-side contact points are summarised in `hull-water.md` §2.11. This spec owns the
**formulas** and the per-fire order and does not repeat those two.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§19 says how).
Burn afflictions (what a burn of a given strength does), item `OnFire` status effects,
decals, particles and sounds as systems, AI and door states are out of scope; §3.2, §9,
§10, §14 only name where they hook in, with the numbers fire passes to them.

Related: `hull-water.md` (§1 units, §2.5 surface, §2.8 oxygen setter, §2.2 water setter,
§4.1–4.2 gap links and orientation, §12 hull status events, §14 hull removal),
`game-loop.md` (§3.1 hull update, §3.6 status effects, §8 random streams), `power.md`
(§7.3 junction box overvoltage), `random.md` (§3.1 streams, §3.3 scalar helpers, §3.4
collection helpers), `submarine-format.md` (§5 hidden position), `doors.md` (§2.3–2.4
door state, §5.6 client prediction, §7.5 readers: the path rule of §9.4),
`character-health.md` (§5.5 `DamageLimb`, §13 burns, §16.3 client health read),
`afflictions.md` (psychosis sub-updates), `attacks-and-explosions.md` (§9.4 `OnFire` on
items), `particles.md` (prefabs, spawning), `world-rendering.md` (§4.1, §4.4 light
sources and shading), `audio.md` (generic sound tags), `signal-components.md` (§24 smoke
detector).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/Map/FireSource.cs` (state, constructor, size limit, per-fire update, merge,
  spreading, oxygen use, character and item damage, water and tool extinguishing, removal)
- `C/Map/FireSource.cs` (light source, flame and smoke particles)
- `S/Map/DummyFireSource.cs` (fake fire overrides)
- `S/Map/Hull.cs` (fire lists, cap of 16, `AddFireSource`, `RemoveFire`, `Extinguish`,
  fake-fire purge and update order in `Update`, removal, status write/read of fires,
  `FindHull`, `GetApproximateDistance`, `WorldSurface`)
- `C/Map/Hull.cs` (remote fire application, `editfire` cheat, debug drawing)
- `V/Map/Hull.cs` (status event trigger on fire count, client fire edits)
- `C/Characters/Health/AfflictionPsychosis.cs` (fake fire creation, fake floods
  extinguishing fake fires)
- `C/Sounds/SoundPlayer.cs` (fire sound loops)
- `S/StatusEffects/StatusEffect.cs` (`<Fire size>` element, fire creation on apply)
- `S/Items/Components/Holdable/RepairTool.cs` (extinguishing along the ray, fire
  probability)
- `S/Items/Components/Power/PowerTransfer.cs` (overvoltage fire, caller only)
- `S/Items/Components/Machines/Reactor.cs` (overheating fire, caller only)
- `S/Events/EventActions/FireAction.cs` (scripted event fire, caller only)
- `S/Map/Explosion.cs`, `S/Items/Item.cs` (`OnFire` on items; no fire sources)
- `S/Items/Components/Signal/SmokeDetector.cs`, `S/Items/Components/Growable.cs`,
  `S/Map/Creatures/BallastFloraBehavior.cs`, `S/Events/EventManager.cs`,
  `S/Events/EventActions/CheckFireAction.cs`, `S/Characters/AI/...` (readers, §9.5)
- `S/Map/Structure.cs` (`LargeGapOpenness` = 0.75), `S/Map/Gap.cs` (room-to-room,
  orientation), `S/Map/MapEntity.cs` (position = rect centre)
- `S/Networking/NetConfig.cs` (hull status intervals)
- `S/Characters/Character.cs` (`DamageLimb`: friendly-fire rule, limb damage path)
- Install data: `Content/Characters/Human/Ragdolls/HumanDefaultRagdoll.xml` (15 limbs,
  §18.5), `Content/Items/OxygenGenerator/oxygengenerator.xml`,
  `Content/Items/Electricity/poweritems.xml` (`OnFire` effects, §9.2)

## 1. Units, coordinates, time

Same conventions as `hull-water.md` §1: display units (px), **Y up**, a rect is
`(X, Y, W, H)` with `Y` the **top** edge, all arithmetic `f32`.

- A fire's **position** is its **top-left corner**: `left = x`, `top = y`. Its **size** is
  `(w, h)`; `w` is "the size of the fire" everywhere (oxygen use, damage, network, AI),
  `h` is a visual height clamped to 10..50 that also bounds the vertical ranges.
  Derived edges: `right = x + w`, `base = y − h` (the bottom of the flames).
- Position is stored in the **hull's local space** (the space of the hull rect, i.e. the
  submarine's hidden space of `submarine-format.md` §5): world = local + the
  submarine's current position; for a hull without a submarine local = world.
- dt = the hull update's dt = `Timing.Step` = 1/60 s (fires never run throttled).
  Rates are per second × dt unless marked **per tick**.

### 1.1 Constants

| Name | Value | Meaning |
|---|---|---|
| Max real fires per hull | 16 | further creations are refused (§3.3) |
| Initial size | (10, 10) | every new fire |
| Creation offset | (+5, −5) | from the given point to the top-left corner |
| Grow speed | 20 px/s | width and height growth × growth modifier |
| Height clamp | 10..50 | after each growth step |
| Settle threshold | w > 50 | then the top eases toward floor + h |
| Oxygen consumption | 50 /s per px of width | oxygen removed = w × 50 × dt |
| Growth modifier | min(oxygen % / 10 − 1, 1) | 1 at ≥ 20 %, 0 at 10 %, −1 at 0 % |
| Removal threshold | w < 1 | **[authority]** only |
| Spread check interval | 5 s | first check on the first update |
| Spread probability | 0.15 | per eligible gap per check (fake fires: 0) |
| Spread spawn offset | 20 px | into the other hull |
| Damage range (real) | min(10 √w, 250) | horizontal margin for characters |
| Damage range (fake) | 5 | |
| Max damage range | 250 | reached at w = 625 |
| Flame height | clamp(3 w, 50, 400) | vertical reach above the top |
| Character burn | √min(w, 500) per s | per character, split over limbs |
| Path distance search limit | 10 000 px | §9.4 |
| Minimum gap openness for damage paths | 0.75 | `LargeGapOpenness` |
| Item range | 10 √w (no cap) | horizontal margin for items |
| Positional extinguish margin | 100 px | §6.3 |
| Burn decal threshold | w > 256 | decal identifier `burnt` |
| Burn decal spacing | 256 px | §10 |
| Max decals per hull | 10 | hull limit |
| Light: initial | range 50, colour bytes (255, 229, 178, 255) | at creation |
| Light: burning | colour bytes (255, 114, 76, ⌊255 × U(0.8, 1)⌋); range 5 × max(w, h) | §14.1 |
| Light offset | 30 px above the top | after the first move |
| Flame particles | clamp(w / 2, 10, 200) per s | §14.2 |
| Smoke chance | 1 in 5 flame particles | |
| Fire sound range | 1000 px (play range 1500) | §14.3 |
| Medium / large sound limit | w > 100 / w > 200 | |
| Psychosis fake fires | max 10, interval lerp(240, 30, strength/100) s, max size 500 × 500 | §11 |
| Tool extinguish (vanilla extinguisher) | `extinguishamount` 60 px/s | install data |
| Console fire edit extinguish | 120 px/s | `editfire` cheat |
| Hull status event interval | 0.5 s / 5 s forced | `hull-water.md` §12 |

All values are "Matches original behaviour" constants; Abyssal reproduces them exactly.

## 2. Fire source state

Per fire:

- **hull** (the room it burns in; fixed for its whole life);
- **submarine** (the hull's submarine, or none);
- **position** `(x, y)` top-left, local space (§1); a setter ignores NaN/∞;
- **size** `(w, h)`;
- **spread timer** (s), starts at **0**;
- **source character** (optional; blamed for damage, §9.1);
- **damages characters** flag (default on), **damages items** flag (default on);
- **removed** flag;
- **burn decals**: an ordered list of decals it keeps alive (§10);
- **[client]** a light source and a particle timer (§14).

Kinds: **real** fires live in the hull's real-fire list; **fake** fires (§11) live in a
separate fake-fire list of the same hull. The two lists never mix.

**Size setter** (used by network, status effects, events): if the new size equals the
current one nothing happens; else `x −= (new w − old w) / 2` (the fire stays centred
horizontally), size := new, then the size limit (§4.3) runs. Direct internal growth and
merging write the fields without this setter.

## 3. Creating a fire

### 3.1 Rules

Input: a world point `p`, an optional hull hint, an optional source character, and a
"from network" flag.

1. The hull = the room containing `p` (inclusive edges), checking the hint first, then
   the general hull lookup (`hull-water.md` §4.3 lookup; grids of submarines that are
   still loading are skipped). No hull, or `p.y` below the hull's **world surface**
   (simulated surface + submarine Y; for an empty hull the surface is the floor) →
   **no fire** (the object is discarded unused).
2. **[client, multiplayer]** If the creation is not from the network (or the `editfire`
   cheat, which counts as network) → no fire. Clients get fires only through status
   events (§13).
3. The hull takes the fire (§3.3) — this may refuse it.
4. Position = `p + (5, −5)` converted to the hull's local space; size = (10, 10).
   So the fire spans `[p.x + 5, p.x + 15]` horizontally, its top is 5 below `p` and its
   base 15 below `p`.
5. **[client]** A light source is created (§14.1) — even when step 3 refused the fire
   (see §16).

The surface test uses `p`, not the fire's base: a fire may be created exactly at the
water line and then have its base 15 px under water.

### 3.2 Callers (hooks; their own specs own when they fire)

| Caller | Stage (`TickSet`) | Point | Hint | Size after creation | Notes |
|---|---|---|---|---|---|
| Status effect with a `<Fire size="S"/>` element (default S = 10) | where the effect is applied (`StatusEffects`, `Items`, `Characters`, …; `game-loop.md` §3.6) | the effect's position (entity/limb/contained item position + offset + random offset; status-effect spec) | the effect entity's current hull | size setter (S, 10) → centred on `p.x + 10` | source character = the effect's user. Only if the effect has an entity. Vanilla S: 1, 10 (two items + one default), 400 (Molotov), 500 (IC-4 block) |
| Junction box / power distributor overvoltage break (relays that break from overvoltage never start a fire, `power.md` §8.5) | `Items` (`TickSet::Items`, power item update) | the item's world position | none | 10 | `power.md` §7.3 step 6: **[authority]**, after OnBroken and (single player) the zap sparks; unsynced draw < lerp(p, 0.1 p, event intensity), p = `fireprobability` (default 0.15; −10 % per `increaseovervoltageresistance` level) → 0.0825 at intensity 0.5 |
| Reactor overheating | `Items` | reactor world position | none | 10 | fire timer += lerp(2 dt, dt, condition fraction) while temperature > optimal maximum, else −dt (floor 0); fire when timer ≥ `firedelay` (default 30 s, vanilla data 20), timer := 0 (reactor spec) |
| Repair tool with `fireprobability` > 0 (flamers; vanilla welders have 0) | `Characters` for held tools (character/AI use), `Items` for engine/turret-driven tools (`repair-tool.md` §16) | the ray point at 0.9 × the picked fraction, + submarine position | none | 10 | **[authority]**; per tick unsynced `Range(0, 1)` < fireprobability × dt and the tool has a hull; source character = user |
| Scripted event `FireAction` | `Session` (event update) | each target's world position | none | size setter (S, S); S default 10 | the height S is not clamped to 50 until the fire's first update (§4.2 step 7) |
| Spreading from a neighbour fire | `Hulls` | §8 | the other hull | 10 | |
| Network status / client fire edit | `Hulls` (client) / `NetworkApply` (server) | §13 | none | from the message | from network |
| `editfire` console cheat [client] | `Hulls` (hull debug input, `game-loop.md` §3 item 1) | cursor world position, each tick the primary button is held | the hull under the cursor | 10 | permission "fire"; then a status event to the server |
| Psychosis (fake fires) | `Characters` | §11 | the chosen hull | 10 | fake |

**Explosions never create fire sources.** An explosion with fire effects runs the
`OnFire` status effects (dt = 1.0) of items within half its display range (not
fire-proof, not in a fire-proof container, not ignored by tag); those item effects may
contain `<Fire>` (`attacks-and-explosions.md` §9.4). The Reactor and repair-tool rows are hooks only.

### 3.3 Hull admission and the cap

- **[client, multiplayer]** A hull whose entity id was freed (temporary docking hulls)
  refuses every fire, real or fake.
- Fake fires are always appended to the fake list (no cap).
- Real fires are appended to the real list unless it already holds **16**; then the fire
  is refused silently. A refused fire is never updated, never sent, never drawn except
  for its stray light (§16).
- List order = creation order; it matters for merging (§7), network matching (§13) and
  update order (§4).

## 4. Per-tick update

### 4.1 Order inside the hull update

Inside each hull's update (`TickSet::Hulls`, hull-list order), after oxygen
deterioration (`hull-water.md` §3 step 3):

1. If the hull has fake fires: if the **locally controlled** character's psychosis
   strength is ≤ 0 (or there is no controlled character), every fake fire created by
   psychosis is removed. Then the fake list is updated (§4.2, from the last index to the
   first) and merged (§7).
2. The real list is updated (§4.2, from the last index to the first), then merged (§7).

Consequences of the order:

- Fires earlier in a list see the oxygen already consumed by the fires after them in
  the same tick (the growth modifier reads the current oxygen).
- A fire spread into another hull (§8) is appended to that hull's list. If that hull
  comes **later** in the hull list it is updated in the same tick (including its own
  first spread check); if earlier, from the next tick.
- Removals during the loop only remove the fire being updated, so the descending loop
  never skips one.

### 4.2 Steps of one fire

1. **Growth modifier** `g = min(oxygen % / 10 − 1, 1)` from the hull's current oxygen
   percentage (`hull-water.md` §2.1; 100 % for a zero-volume hull).
2. If the fire damages characters: character damage (§9.1).
3. If the fire damages items: item damage (§9.2).
4. If the hull's water volume > 0: water extinguishing (§6.1). If that removed the fire,
   **stop** (no oxygen use, growth or anything below).
5. Real fires only: oxygen use (§5).
6. Horizontal drift: real fires `x −= 20 × g × 0.5 × dt` (keeps the fire centred while it
   grows; moves it right while it shrinks). Fake fires: no drift (they grow to the right
   only).
7. Growth: `w += 20 × g × dt`; `h = clamp(h + 20 × g × dt, 10, 50)`.
8. Settling: if `w > 50`: `y = lerp(y, hull bottom + h, dt)` — the top eases toward
   "floor + height", so the base eases toward the floor (factor dt per tick, i.e. a time
   constant of about 1 s). Before that a fire keeps the height it was created at.
9. Size limit (§4.3).
10. Spreading: only if the kind's spread probability is > 0 (real fires): spread timer
    −= dt; if ≤ 0: try spreading (§8), then timer := 5. Fake fires skip this step
    entirely (no timer change, no draws).
11. Real fires only: burn decals (§10). Then every decal in the fire's list has its fade
    timer refreshed (decal spec) so it does not fade while the fire lives.
12. **[client]** Light and flame particles (§14.1, §14.2).
13. If `w < 1` and this machine has **authority** (single player or server): remove the
    fire (§4.4).

Note that g < 0 makes `w` shrink; with no authority (multiplayer client) nothing
removes the fire, so `w` may become 0 or negative until the next status event (§16).

### 4.3 Size limit

In the hull's local rect (left `X`, top `Y`, width `W`, height `H`), in this order:

1. `x = max(x, X)`; `y = min(y, Y)`;
2. `w = min(w, W − (x − X))` (the right edge never passes the right wall);
   `h = min(h, H − (Y − y))` (the base never goes below the floor).
3. Fake fires additionally: `w = min(w, max w)`, `h = min(h, max h)` (§11).

There is no lower bound: a negative `w` stays negative. A fire against the left wall
keeps growing to the right; a fire as wide as the room stays at `W`.

### 4.4 Removal

Removing a fire: **[client]** its light is removed; each of its burn decals stops
fading in (decal spec); it is taken out of its hull's list (real or fake); it is marked
removed. Removal does not touch water, oxygen or anything else.

Fires are removed: by §4.2 step 13, by extinguishing (§6) when `w < 1` **[authority]**,
by psychosis ending (fake), by merging (§7), by network application (§13), by the
`editfire` cheat (double-click with the secondary button removes all fires of the
hull), and with their hull: removing a hull removes its real fires; unloading
(shallow removal) removes real and fake fires (`hull-water.md` §14).

## 5. Oxygen consumption

Real fires: hull oxygen −= `w × 50 × dt` through the oxygen setter (`hull-water.md`
§2.8: clamped at 0). The amount does not depend on `g`: a shrinking fire in a room with
no oxygen still "consumes" (the setter keeps the hull at 0). Fake fires consume nothing.

Per tick at dt = 1/60: `w × 0.8333`. A 100-px fire burns 5000 oxygen per second; a
standard 1000 × 200 room (200 000 oxygen) loses 2.5 % per second to it.

## 6. Extinguishing

All three ways shrink the fire by an amount `a` ≥ 0 (already multiplied by dt), in the
same way:

- `a = min(a, w)`; `x += a / 2`; `w −= a` (the fire shrinks toward its centre);
- the hull's water volume −= `a` (through the water setter: clamped at 0, `hull-water.md`
  §2.2) — "evaporation". The unit mismatch is original: `a` is a length (px) but is
  subtracted from an area (px²), so evaporation is tiny;
- if `w < 1` and **[authority]**: remove the fire.

`h` and `y` are not changed by extinguishing.

### 6.1 Hull water

Runs in §4.2 step 4, only when the hull's water volume > 0:

- `a = (hull surface − base) × dt`, with the hull's **simulated** surface
  (`hull-water.md` §2.5, local space, not the draw surface) and `base = y − h`.
- If `a < 0` (the base is above the surface) nothing happens.
- **[client]** steam particles (§14.2) are emitted before the clamp.
- Then the common rule above.

Balance with growth: with plenty of oxygen (g = 1) a fire grows 20 px/s, so water puts
it out only when the surface is **more than 20 px above its base**; at exactly 20 px
the two cancel and the width stays constant (worked example §18.2). Because the base
eases down to the floor once `w > 50` (§4.2 step 8), water depth above the floor is what
matters for a burning room.

Fake fires run this too and **also evaporate real hull water** (derived; §16).

### 6.2 Extinguishing by an amount (tools, effects, cheats)

`a = amount × dt`, then **[client]** steam particles (§14.2), then the common rule.
Callers:

- **Repair tools with `extinguishamount` > 0** (the vanilla fire extinguisher: 60 px/s),
  stage `Characters` for held tools (character or AI use; so a fire is shrunk **before**
  its own growth in that tick) and `Items` for engine/turret-driven tools
  (`repair-tool.md` §16), every tick the tool is used, on every machine (clients shrink locally
  but cannot remove): the ray from the barrel is sampled at fractions 0, 0.1, 0.2, … (an
  `f32` sum of 0.1 steps) while ≤ the picked fraction (the hit point or full range; at
  fraction 1 the `f32` sum yields 10 samples, 0 … 0.9, so the ray end is never sampled;
  the vanilla extinguisher ray ignores items and so passes closed doors,
  `repair-tool.md` §17 item 7); each sample point (world) finds its
  hull (hint: the tool's hull); every real **and fake** fire of that hull whose
  positional range (§6.3 test, margin 100) contains the point is collected once; then
  each collected fire is extinguished with the tool's amount. **[server]** karma hook
  for real fires (karma spec).
- **`editfire` cheat** [client]: secondary button held → every fire of the hull under the
  cursor, amount 120.
- **Psychosis fake floods** [client]: every fake fire of every hull, amount 50 (minor
  flood) or 200 (major flood, disabled in this version), every tick of the flood
  (affliction update, `TickSet::Characters`).
- The hull-level positional extinguish (§6.3) exists but has **no caller** in this
  version.

No status effect property extinguishes fires directly in this version; extinguishing by
status effects happens only by adding hull water (which then runs §6.1).

### 6.3 Positional extinguish

Extinguish with an amount only if a world point lies inside the fire's **range box**
with margin `m` = 100:

- x within `[world left − m, world right + m]`;
- y within `[world base, max(hull world top, world top + flame height)]`.

(The same box is used with other margins by readers, §9.5.) The hull-level variant
applies this to all real fires (optionally) and all fake fires (optionally), from the
last index to the first.

## 7. Merging overlapping fires

After every fire of a list was updated (§4.1), overlapping fires of the **same list**
are merged. Two fires A, B overlap when their horizontal spans touch or intersect:
not (`A.left > B.right` or `A.right < B.left`) — touching edges count. Vertical
positions are ignored. A real and a fake fire never overlap (they are never in the same
list anyway).

Iteration (reproduce exactly; it decides which fire survives and therefore the list
order sent to clients):

- An outer index `i` runs from the last index down to 0; for each, an inner index `j`
  runs from `i − 1` down to 0.
- At the start of every inner step, `i` is lowered to at most (count − 1) and then `j` to
  at most `i − 1` (this matters only after a removal).
- If fire `i` and fire `j` overlap: fire `j` absorbs fire `i`: `j.left` = the smaller
  left edge, `j.w` = (the larger right edge) − that left edge; `j.y`, `j.h`, timers and
  source character are kept; **real lists only**: `j` takes over `i`'s burn decals and
  re-sorts them by world X ascending. Then fire `i` is removed (§4.4).

The **lower-index (older) fire always survives** and the newer one disappears. After a
merge the surviving fire may be compared again with lower indices in the same pass,
so chains collapse in one tick. The size limit is not applied to the merged fire until
its next update (the union of two in-hull spans is inside the hull anyway).

Example: spans F0 = [0, 50], F1 = [200, 210], F2 = [40, 205]. i = 2, j = 1: overlap → F1
becomes [40, 210], F2 removed (count 2). Next inner step: i lowered to 1, j = 0: F1
overlaps F0 → F0 becomes [0, 210], F1 removed. One fire [0, 210] remains at index 0.

## 8. Spreading to neighbouring hulls

Runs in §4.2 step 10 for real fires, every 5 s per fire, starting with the fire's first
update. For each gap in the hull's **connected-gap list** (`hull-water.md` §4.3, list
order):

1. Skip unless the gap is room-to-room (links two hulls) and its open amount > 0
   (`hull-water.md` §4.6; a closed door's gap is 0).
2. Draw `u = Range(0, 1)` from the **unsynced** stream; skip if `u > 0.15`. The draw is
   made for every gap passing step 1, **before** the remaining checks.
3. The other hull = the first linked hull that is not this hull; none → skip.
4. Contact test in local space (fire and gap of the same submarine): skip if
   `left > gap right`, or `right < gap left`, or `top + flame height < gap bottom`, or
   `base > gap top`. So the flames reach a gap above them up to the flame height.
5. Spawn point, starting from the gap's world centre:
   - **horizontal gap** (flow left–right, `hull-water.md` §4.2): if the other hull's
     centre X is left of this hull's centre X, X = other hull's world right edge − 20; if
     right of it, X = other hull's world left edge + 20; equal → X stays the gap centre.
     Y stays the gap's centre Y.
   - **vertical gap**: X = the gap centre X clamped to `[left, right]` of the fire —
     **the clamp mixes the gap's world X with the fire's local span** (reproduce: for a
     submarine away from the origin the clamp usually pins X to one end of the local
     span, i.e. a world X outside the submarine, and the creation then finds no hull).
     The clamp tests the upper bound first, then the lower one, so with a reversed span
     (`w < 0`, possible only on multiplayer clients, which create nothing anyway) the
     result is always `left`;
     if the other hull's centre is above, Y = other hull's world bottom + 20; if below,
     Y = other hull's world top − 20; equal → Y stays.
6. Create a fire at that point with the other hull as hint and **no source character**
   (the parent's source is not inherited) (§3.1: may land in a different hull if the
   point is outside the other hull, may fail under water, may be refused by the cap, does
   nothing on multiplayer clients).

Probability: 15 % per check per touching open gap, so on average a touching fire
spreads through a given gap after about 5 / 0.15 ≈ 33 s (the first check is immediate).
The new fire starts at size 10 at the gap's mid-height (horizontal gap) and settles to
the floor only after it grew past 50 px.

## 9. Damage and effects in range

### 9.1 Characters

Runs on **every machine** in §4.2 step 2 when the fire damages characters and `w > 0`.
For each character in the character list (list order) that has a current hull and is
not dead:

1. **Range box** in local coordinates with the fire's damage range `R` (§1.1): the
   character's position (local, collider) has x within `[left − R, right + R]` and y
   within `[base, max(hull top, top + flame height)]`. Note the upper bound reaches at
   least the room's ceiling.
2. **Path distance** (§9.4) from the fire's world position (its top-left corner) to the
   character's world position, target = the character's hull, must be ≤
   `w + R + flame height`; blocked or too far → skip.
3. Burn per limb: `d = √min(w, 500) × dt / N`, N = number of limbs that are neither
   severed nor hidden. Every limb that is not severed (hidden limbs included) receives a
   burn affliction of strength `d` at the fire's world position: no stun, no sound, no
   impulse, attacker = the source character, and the character's last damage source :=
   the source character (`character-health.md` §5.5, §13). The stun argument 0 goes
   through the stun setter that never lowers a stun. **Friendly fire**: in multiplayer
   with friendly fire disabled, a fire whose source character is on the player team
   burns nobody of that character's team except the source character itself (the burn
   is not a buff); in single player there is no such rule. So a character takes
   `√min(w, 500)` burn per second in total (more if it has hidden limbs).
   `d` is the strength **handed to** `DamageLimb`; the limb's own damage modifiers and
   those of worn items (e.g. fire-resistant suits) scale it there
   (`character-health.md` §5.5). Arithmetic in `f32`: `√` is taken in double of
   `min(w, 500)` and rounded to `f32`, then × dt, then ÷ N (worked example §18.5).
4. **[client]** the displayed vitality is refreshed at once (HUD).
5. The character's `OnFire` status effects are applied with dt (status-effect spec).

On a multiplayer client the burn is applied **locally** (prediction): clients run the
full health update between health messages, and the next message from the server
replaces the local affliction strengths (`character-health.md` §16.3). Deaths from fire
happen on clients only by message. The server's burn is authoritative.

### 9.2 Items

**[not on multiplayer clients]** In §4.2 step 3 when the fire damages items and `w > 0`.
For each item in the item list (list order):

- skip unless the item's current hull is the fire's hull, the item is not fire-proof,
  its condition > 0, and no container up its container chain is fire-proof;
- range `r = 10 √w` (**not** capped at 250): item local position x within
  `[left − r, right + r]` and y within `[base, hull top]`;
- apply the item's `OnFire` status effects with dt (fires do no direct condition
  damage; items lose condition only through their own `OnFire` effects, e.g. the
  vanilla `Condition` deltas in item XML). The loss rate therefore does **not** depend
  on the fire's size: any fire whose box reaches the item applies the same effects.
  Several fires in range each apply them; an instant effect then acts once per fire,
  while a non-stackable duration effect (all vanilla machine `OnFire` effects) is only
  refreshed to max(remaining, duration) (`status-effects.md`). Vanilla machines with
  `OnFire` effects are listed in `repair.md` §5.3 (worked example §18.5). The
  reactor (`reactor1`) and its fuel rods have none, so a fire never damages or heats a
  reactor; the reactor's own overheating starts fires instead (`reactor.md` §8.1, §8.2
  "Fire and the reactor");
- **[server]** if the item's condition is ≤ 0 afterwards, an entity event tells clients
  to run its `OnFire` effects once (item network spec).

### 9.3 Structures

Fires do **not** damage walls or any structure in this version. Only burn decals
appear on the hull (§10).

### 9.4 Path distance between hulls (hook)

A shortest-path search over hulls through gaps, used here with limit 10 000 and
minimum openness 0.75 (the helper itself belongs to the hull/AI spec; door state comes
from `doors.md` §2.3–2.4, §5.6, §7.5; the rules needed for fire):

- Start at the fire's hull with the start point; target = the character's hull. When the
  target hull is taken from the queue, the result is its path length + the distance from
  its entry point to the end point. Same hull → straight distance.
- A node taken from the queue with a path length > the limit → result "infinite".
- From a hull, each connected gap is passable unless: it belongs to a door that is not
  broken and is closed (or predicted closed on a client) with an open state < 0.1 —
  blocked; or it has no working door (none, or broken) and its open amount < 0.75 —
  blocked. An open or opening door passes whatever its gap's open amount (door spec).
- Crossing a gap to each other linked hull (at most the first two links) costs the
  distance from the current point to the closest point on the gap's centre line
  (vertical line for horizontal gaps, horizontal line for vertical gaps); that point
  becomes the entry point. Ordinary Dijkstra relaxation.
- No path → "infinite" (> any threshold).

### 9.5 Other readers (hooks)

- **Smoke detector** item (`signal-components.md` §24): every check interval (1 s), if
  not in water: any real fire in the
  hulls connected to its hull (depth 10, closed gaps ignored) whose range box (§6.3)
  with margin `max(2 R, 500)` contains the detector's world position.
- **Growables** (planters): every 10 s, health −= fire vulnerability for each real fire of
  their hull whose range box with margin `R` contains them (`growables.md` §11; no vanilla
  plant has a fire vulnerability).
- **Ballast flora** (`ballast-flora.md` §10.4): only after the flora has broken through,
  every 10 s, branches inside a real fire's range box (margin `R`) of their hull are listed
  as vulnerable — once per such fire — and take the flora's fire vulnerability × dt per
  listing every tick until the next refresh.
- **Event manager** intensity: sum of real fire widths in player-team submarines;
  `CheckFireAction`: sum of widths in its hulls.
- **AI**: fire severity = clamp(sum of real widths / 500, 0, 1); path penalty 10 × w per fire
  in a waypoint's hull; range-box checks with `R`; hulls with fires excluded from many
  objectives; HUD crew warnings read the count.
- Debug drawing [client]: each fire's rect and its damage-range rect.

## 10. Burn decals

Real fires only, **[authority]** in practice (a client's decal creation without a
network event returns nothing). Each update, if `w > 256`:

- no decals yet → add a `burnt` decal at world `(left + w/2, top + h/2)` (Y up: that point
  is **above** the fire's top — reproduce), scale 1;
- else if world left < (first decal's world X) − 256 → add one at the world top-left
  corner, insert at the front;
- else if world right > (last decal's world X) + 256 → add one at the world top-right
  corner, append.

At most one decal per tick; a full hull (10 decals) returns none (nothing is added to
the list).

A decal's **world X** (used above and for the sort after merging) is the horizontal
centre of the decal's **visible** part: the decal sprite (random variant and random
scale within the prefab's range, decal spec) is centred on the creation point and
clipped to the hull rect, and the centre of what remains is reported. For a decal not
clipped by the hull's left or right wall this equals the creation X; clipped by
`oL` px on the left and `oR` px on the right it is creation X + (oL − oR)/2 (the
truncations to whole source pixels belong to the decal spec). It is measured with the
submarine's **draw** (interpolated) position, the fire's own world position with its
simulated position; the difference is below one tick of submarine movement. Abyssal may
use the simulated position for both (decals are visual only). Decals are created without a network event flag; the hull sends its decal
event itself (decal/hull spec). Fake fires make no decals.

## 11. Fake fires (psychosis)

Created only on the client of the **locally controlled** character with the psychosis
affliction (stage `Characters`, affliction update; never on a dedicated server):

- A timer accumulates dt; the affliction remembers up to **10** fake fires it created
  (entries marked removed are dropped first). When it holds fewer than 10, the character
  is in a submarine, and the timer exceeds `lerp(240, 30, strength / 100)` s: pick a
  random hull of the character's submarine (unsynced, `random.md` §3.4 filtered random
  element); none → try again next frame. Point: x = unsynced `Range(hull world left,
  hull world right)`, y = hull world centre Y + 1. Create a fake fire there with the
  hull as hint, as if from the network, max size 500 × 500, marked "caused by
  psychosis", damaging neither items nor characters; timer := 0.
- A creation that fails (point under water, no hull) still yields an unremoved,
  never-updated entry that stays in the affliction's list of 10 for good: only entries
  marked removed are dropped, and a fire that never entered a hull is never marked
  removed. After ten failures (likely in a flooded submarine, since the point is at
  mid-height) that affliction instance makes no more fake fires. Reproduce.
- The order of the psychosis sub-updates (floods, sounds, fires, …) and the skipping of
  the others while a fake flood runs are `afflictions.md`'s.

Differences from real fires:

| Aspect | Real | Fake |
|---|---|---|
| List, cap | real list, 16 | fake list, no cap |
| Oxygen use | yes | no |
| Horizontal drift | yes (centred growth) | no (grows to the right) |
| Size limit | hull | hull and 500 × 500 |
| Damage range | min(10 √w, 250) | 5 (unused: psychosis turns damage off) |
| Spreading | yes | never (no draws) |
| Burn decals | yes | no |
| Merging | yes, takes decals | yes, no decals |
| Water extinguishing | yes, evaporates hull water | yes, **also evaporates real hull water** |
| Extinguisher | yes | yes (no karma) |
| Network | sent in status events | never sent |
| Light, particles, sound | yes | yes (identical look) |
| Removal | §4.4 | also when the controlled character's psychosis strength is ≤ 0 (§4.1) |

Everything else (growth modifier from the hull's real oxygen, settling, `w < 1` removal
with authority) is the same. A fake fire starts at mid-height of the room and drops to
the floor once wider than 50 px. In multiplayer the client never has authority, so fake
fires there are removed only by psychosis ending or by their hull going away.

## 12. Randomness

| Draw | Stream | Where |
|---|---|---|
| Spread check, 1 × `Range(0, 1)` per open room-to-room gap per check | unsynced | §8, all machines (clients draw too, then create nothing) |
| Overvoltage fire chance | unsynced | `power.md` §7.3 |
| Repair tool fire chance, `Range(0, 1)` per tick | unsynced | §3.2, authority |
| Status effect random offset (if any) | unsynced | status-effect spec |
| Psychosis: hull choice, x | unsynced | §11, client |
| Light flicker, 1 × `Range(0.8, 1)` per fire per update | unsynced | §14.1, client |
| Flame/smoke/steam particles | unsynced | §14.2, client |

No fire rule uses the server-and-client stream. Fires are **not** bit-deterministic
across machines (spreading, the gap shuffle that moves water, unsynced draws); clients
follow the server through status events (§13). Abyssal may use any generator for these
draws, but must draw where the original draws a decision (spreading per gap with
probability 0.15, etc.).

## 13. Network and saves

### 13.1 Hull status events

The hull status event (`hull-water.md` §12) carries, after the water volume: the real
fire count (ranged integer 0..16, never more than 16) and per fire, in list order:

- normalised x = (x − hull left) / W, clamped to 0..1, 8 bits over 0..1;
- normalised y = (**top** y − hull bottom) / H, clamped to 0..1, 8 bits;
- normalised width = w / W, clamped to 0..1, 8 bits.

`h` is not sent. Fake fires are never sent. **[server]** A change of the real fire count
since the last sent event is one of the status event triggers (`hull-water.md` §12);
growth alone is sent only with other triggers or the forced 5-s event.

### 13.2 Applying received fires

On the receiving side the normalised x and y are clamped to **0.05..0.95** (asymmetric
with the writer), then: local x = left + nx × W, local top y = bottom + ny × H,
w = nw × W. For each received fire `k` in order:

1. If the hull has a fire at index `k`, take it; else create one from the network at
   that point converted to world space (§3.1 rules: the room lookup and the surface test
   apply; it may land in another hull).
2. Set its position to the received point (setter), then set its size to
   `(received w, current h)` with the size setter (§2) — which **shifts x by
   −(new w − old w)/2 after the position was set** (reproduce: a client fire is offset
   from the server's by half the width change; a new fire starts at w = 10).
3. If the fire is not in this hull's real list (refused, or created in another room):
   remove it and continue.

Then real fires with index ≥ the received count are removed (from the last down).
Existing fires are matched **by index only**: no identity, so a server-side merge can
make a client fire jump.

When it happens:

- **[client]** the latest received status is applied in the hull update when the local
  edit delay has run out (`hull-water.md` §12); oxygen and water are applied first.
- **[server]** a client status event (from the `editwater`/`editfire` cheats) is applied
  only if the client has console-command permission for `fire` or `editfire` (checked
  for the whole status message, water included); water is set; if the received count
  differs from the hull's, a status event is forced back; fires are applied as above.

### 13.3 Saves

Fires are **not saved**: the hull element written to the submarine file and to the
campaign save holds the rect, water, links, ambient light, painted background sections,
decals and the hull's saveable properties; the fire count is not a saveable property and
no other writer stores fires. A loaded save starts without fires; burn decals follow the
decal save rules (decal spec). Round-trip check: §19 item 13.

## 14. What the renderer and audio read

### 14.1 Light **[client]**

One point light per fire (real and fake), parented to the hull's submarine, in local
space:

- at creation: at the fire's position, range 50, colour (1, 0.9, 0.7) converted to
  bytes by truncation: (255, 229, 178), alpha 255;
- every update: colour = (1, 0.45, 0.3) → bytes (255, 114, 76), then multiplied by
  `Range(0.8, 1)`: the bundled colour type's "colour × float" scales **only the alpha**
  (truncated): alpha 204..255. The light's intensity is its RGB × alpha / 255
  (`world-rendering.md` §4.1, §4.4), so the flicker is an intensity flicker of 0.8..1
  with a constant hue; if |range × 0.2 − max(w, h)| > 1 → range =
  5 × max(w, h); if the light is more than √5 px from the fire position →
  position = fire position + (0, 30). The light therefore stays on the top-left corner
  until the fire has moved about 2.24 px (≈ 14 ticks of growth at g = 1), then sits 30 px
  above the corner and follows it every tick.
- removed with the fire.

The renderer needs per fire: world position, size, the light (position, range,
colour). It is an ordinary shadow-casting point light with default parameters
(`world-rendering.md` §4.1–4.5).

### 14.2 Particles **[client]**

Particles are client-side visuals (`particles.md`; directly created particles get the
default draw order); fires only spawn them:

- **Flames** (prefab `flame`, from the install): rate `clamp(w / 2, 10, 200)` per second,
  accumulated by a timer (several per tick when the interval is shorter than dt). Each:
  world x = left + `Range(0, w)`, world y = base + the prefab's collision radius;
  velocity x = (spawn x − centre x) clamped to ±200, velocity y =
  max(√w × `Range(0, 15)` × g, 0) (no upward speed when shrinking); size × clamp(w / 60 ×
  max(hull oxygen / volume, 0.4), 0.5, 1); in the hull.
- **Smoke**: when `Int(5) == 1` (1 in 5) for a flame particle, a `smoke` particle at the
  same point with velocity (vx, vy × 0.1), size × clamp(w / 100 × max(oxygen fraction,
  0.4), 0.5, 1).
- **Steam** on extinguishing (prefab `steam`): count = `Range(−5, c)` with c =
  min(a × 100, 10) for water (a = the per-tick amount before the clamp) or c = √amount
  for tools; one particle per started unit while the counter is below the count (so
  none when the draw is ≤ 0). Water: at world (left + `Range(0, w)`, top + 10). Tools:
  at (`Range(left, right)`, `Range(base, top)` + 10) taken in **local** space but used
  as world (visual quirk, appears displaced for a submarine away from the origin).
  Velocity (spawn x − centre x, √w × `Range(20, 25)`).

These draws consume the unsynced stream; they never affect the simulation.

### 14.3 Sounds **[client, per frame]**

Three looping sounds by sound tag `fire`, `firemedium`, `firelarge` (install
`sounds.xml`). Each frame, for every hull (hull order), real fires then fake fires,
relative to the listener:

- skip unless the fire's point (world left + w/2, world top + h/2) is within 1000 px of
  the listener on both axes;
- left contribution: from the point (world right, top + h/2) (its x offset taken as 0 when
  the listener is within w/2 of the fire's centre); counted if that point is not right of
  the listener: f = 1 − distance / 1000 when distance / 1000 < 0.99; small += f; medium
  += f × (w − 100)/100 if 100 < w ≤ 200; large += f × (w − 200)/200 if w > 200;
- right contribution likewise from (world left, top + h/2), counted if not left of the
  listener.

Per size class: if both sides < 0.05 the loop fades out; else it plays (range 1500) at
listener x + (right − left) × 100 with gain = max(left, right). Each tag is a generic
sound prefab name (`audio.md`: a random prefab of that element name); the audio spec
owns playback. Game screen only.

## 15. Tick stages (Abyssal `TickSet`)

| Part | Stage |
|---|---|
| Fire update, merge, spreading, character and item damage, water extinguishing, decals | `TickSet::Hulls` (inside each hull's update, §4.1) |
| Client application of received fires | `TickSet::Hulls` (hull update step 2) |
| Server application of client fire edits | `TickSet::NetworkApply` |
| Overvoltage and reactor fires | `TickSet::Items` |
| Repair-tool fires and extinguishing | `TickSet::Characters` (held tools), `TickSet::Items` (engine/turret-driven tools) |
| Status-effect fires | the stage that applies the effect (`TickSet::StatusEffects` for duration/delayed effects, else the stage of the entity running it) |
| Scripted event fires | `TickSet::Session` |
| Psychosis fake fires and fake floods | `TickSet::Characters` (affliction update) |
| Status events with fires | written in `TickSet::Hulls` (event created), sent in `TickSet::NetworkWrite` |
| Light, particles | client, from the snapshot (renderer); spawned during `TickSet::Hulls` |
| Fire sounds | client frame, outside the tick |

## 16. Edge cases

- **Refused fire still lights** [client builds, single player included]: a fire refused
  by the cap of 16 (or by a freed-id hull) has already created its light source in the
  constructor and nothing removes it: the light is registered with the light manager
  at construction and stays until the lights are cleared when the submarines unload
  (end of the round). So a static light (range 50, colour (255, 229, 178), alpha 255,
  casting shadows) stays at that point, 5 px right of and 5 px below the requested
  point, parented to the submarine. Abyssal: do not create the light for a refused fire
  (a visual bug, no simulation effect); the ledger note says so.
- **Negative width on clients**: with g < 0 (oxygen < 10 %) and no authority, `w` falls
  below 1 and below 0 without removal; damage is skipped (`w ≤ 0`), the damage range is
  NaN (√ of a negative), so range-box tests by AI readers pass on the X axis (NaN
  comparisons are false). Lasts until the next status event. Abyssal: reproduce the
  missing removal; NaN handling may be guarded (no visible difference beyond AI hints).
- **No hull / under water**: creation silently does nothing (§3.1). Spawn points of
  spreading that land outside the other hull (vertical-gap clamp quirk §8, horizontal
  gap with equal centres) go through the general lookup.
- **Fire at the water line**: base 15 px under the surface → extinguish 15 px/s against
  growth 20 px/s: the fire still grows at 5 px/s until it settles toward the floor and
  the depth over its base exceeds 20 px.
- **Rooms without oxygen**: g = −1 → shrinks 20 px/s symmetrically; h falls to 10.
  Oxygen stays 0 (consumption clamped). Growth modifier between 10 % and 20 % is
  fractional; exactly 10 % freezes the size.
- **Zero-volume hull** (not in vanilla): oxygen % reads 100 → g = 1; water extinguish
  uses the surface as usual. Abyssal rejects such hulls (`hull-water.md` §14).
- **Hidden limbs**: burn per limb is divided by the visible-limb count but applied to
  hidden limbs too (total burn > √min(w, 500)/s). If every unsevered limb is hidden, N =
  0 and the per-limb burn is +∞ (original). A limb is hidden by its ragdoll `hide`
  attribute, by a status effect, or when replaced by a prosthesis. Install data
  (measured): 18 vanilla ragdolls have limbs with `hide="true"` (crawlers, hammerheads,
  mudraptors, latcher, charybdis, …); none has all limbs hidden; humans have none. So
  these monsters take more than √min(w, 500)/s in total. Abyssal: reproduce the split;
  treat N = 0 as "no burn" and log (unreachable with vanilla content).
- **Characters in another submarine** (docked): the range box compares the
  character's position in its own submarine's hidden space with the fire's position in
  the fire's submarine's hidden space. Hidden positions of loaded submarines are at
  least 5 000 px apart vertically and alternate between X = ±50 000
  (`submarine-format.md` §5 step 3), far more than any fire box (hull height + 400). So a
  fire never burns a character standing in a hull of another submarine, even next to a
  docking port; a character in the fire's own submarine (including one who walked over)
  is in the same space and is burnt normally. Reproduce by comparing in hidden space.
- **Docking gaps** (`hull-water.md` §4.5): a docking gap belongs to the first
  submarine and is registered only with the first docking hull, so a fire in the first
  docking hull can spread through it and one in the second cannot. The spawn side is
  chosen by comparing hull centres in hidden space, which for two submarines compares
  different regions: the side follows the hidden layout, not the world (the point
  still lands 20 px inside one edge of the other docking hull when that hull is wider
  and taller than 20 px). Docking hulls have freed ids, so clients never hold fires in
  them.
- **Source character removed**: damage is attributed to nobody.
- **Merging decals**: after a merge the surviving fire's decal list is sorted by X, so its
  front/back spacing rules (§10) continue from the combined extremes.
- **A fire as wide as the room**: x = room left, w = W; drift and growth are undone by the
  size limit each tick; spreading still checks every gap it touches.
- **The `FireAction` size** sets h = S (may exceed 50) until the first update clamps it.
- **Status-effect size < 10**: the setter shrinks it around its centre (S = 1 → w = 1, at
  the next update `w` becomes 1.33 with g = 1; if its base is below the water surface,
  any positive extinguish amount takes it under 1 and it dies in its first update).
- **Hull removed while fires burn**: real fires removed; fake fires stay referenced only
  by the affliction (they are no longer updated; removed on unload).

## 17. What Abyssal must reproduce exactly vs. may change

Exact: all constants of §1.1; creation offset and surface test; the cap and admission
rules; the per-fire step order of §4.2 (including the early stop after a water removal
and the order damage → water → oxygen → growth); growth modifier; settling lerp; the
size limit (no lower bound); oxygen use; the three extinguish forms and the evaporation
amount; the merge iteration and its survivor rule; the spread rule with one draw per
eligible gap before the contact test and the vertical-gap clamp quirk; damage boxes,
path rule, burn split and `OnFire` dt; authority-only removal and item damage; the
network fields, clamps, index matching and the size-setter shift; fake-fire differences.

Free: data layout (ECS components for fires, e.g. a per-hull fire list component),
the random generator for unsynced draws, particle and light implementation (as long as
the look matches), the stray light of refused fires (§16), NaN guards.

## 18. Worked examples

All at dt = 1/60, `f32`, one fire, no water unless said. Numbers from a step-by-step
simulation of the rules above. Water and oxygen amounts are hull values updated in `f32`
through their setters, so subtracting small amounts from large volumes rounds (e.g.
331.7 px² taken from 50 000 px² in 398 steps leaves 49 668.85, i.e. 331.15 removed).

### 18.1 Growth until the oxygen runs out

Hull without submarine: rect X = 0, Y = 200, W = 1000, H = 200 (floor 0, volume
200 000), oxygen 100 %, no gaps, nobody inside. Fire created at (500, 100): surface
check passes (empty hull, surface 0); position (505, 95), size (10, 10), base 85.

Tick 1: g = 1; oxygen −= 10 × 50/60 = 8.333; x = 505 − 0.1667 = 504.833; w = h = 10.333;
spread check runs immediately (no gaps), timer := 5.

In the table, x, y, w, h are the values **after** the tick at time t (tick n = 60 t);
"oxygen %" and g are the values the growth modifier reads **in** that tick, i.e. after
the hull's deterioration and before this fire's consumption. The ticks 1046 and 1111
below are the first ticks whose modifier reads less than 20 % and 10 %.

| t (s) | x | y (top) | w | h | oxygen % | g |
|---|---|---|---|---|---|---|
| 1 | 495.00 | 95.00 | 30.00 | 30.00 | 99.52 | 1 |
| 2 | 485.00 | 95.00 | 50.00 | 50.00 | 98.53 | 1 |
| 3 | 475.00 | 66.42 | 70.00 | 50 | 97.04 | 1 |
| 5 | 455.00 | 52.18 | 110.0 | 50 | 92.57 | 1 |
| 10 | 405.01 | 50.01 | 210.0 | 50 | 72.63 | 1 |
| 15 | 355.01 | 50.00 | 310.0 | 50 | 40.19 | 1 |
| 17.43 | 330.68 | 50.00 | 358.7 | 50 | 19.88 | 0.988 |
| 18.52 | 325.39 | 50.00 | 369.2 | 50.0 | 9.98 | −0.002 |
| 20 | 334.88 | 42.74 | 350.3 | 31.0 | 0 | −1 |
| 25 | 384.88 | 10.32 | 250.3 | 10 | 0 | −1 |
| 30 | 434.88 | 10.00 | 150.3 | 10 | 0 | −1 |

The centre stays at x + w/2 = 510 throughout. The top settles from 95 to floor + 50 = 50
after w passes 50 (t = 2 s), so the base reaches the floor. Oxygen first drops below 20 %
at tick 1046 (17.43 s), below 10 % at tick 1111 (18.52 s); the peak width is ≈ 369. The
fire is removed at tick 2248 (37.47 s, w = 0.92 < 1). Burn decals: one at t ≈ 12.3 s
(w > 256) at (x + w/2, top + h/2); the left edge then moves only to ≈ 325, less than
256 past the first decal's X, so no second decal.

### 18.2 Water

A settled fire: y = 50, h = 50 (base 0, on the floor), w = 200, in a room with plenty of
oxygen (g = 1) and water whose surface stays at 50 (depth 50 px).

Per tick: a = (50 − 0)/60 = 0.8333 → w −= 0.8333, x += 0.4167, water −= 0.8333 px²; then
growth w += 0.3333, x −= 0.1667. Net −0.5 px per tick = −30 px/s. Before tick n the
width is 200 − 0.5 (n − 1); after the extinguish of tick 398 it is 0.667 < 1 → removed in
the water step (6.63 s). Water evaporated: 398 × 0.8333 ≈ 331.7 px² as an exact sum (a
room 1000 wide with 50 px of water holds 50 000 px²; in `f32` the hull then loses
331.15, see the note at the top of §18).

With the surface at 20 px above the base, a = growth: the width stays constant. With
10 px it grows 10 px/s.

### 18.3 Extinguisher

Vanilla extinguisher, 60 px/s, on a 400-px fire (a Molotov: status-effect fire size 400)
with g = 1, held (extinguish in `TickSet::Characters`, then growth in the hull update):
per tick w −= `60 × f32(1/60)` = 1.0, water −= 1 px² (if any), then w += 0.333: net 40
px/s: removed on tick **599** (9.98 s) of continuous hits on a sample point within 100 px
of the fire's span (room wider than 400 px, so the size limit does not cut it). A
100-px fire is removed (w < 1 inside the extinguish) on tick **149** (`repair-tool.md`
§18.3). The fire's
span narrows toward its centre while it is hit.

### 18.4 Spreading

Hull A: X = 0, Y = 200, W = 400, H = 200; hull B: X = 410, Y = 200, W = 400, H = 200; a door
gap X = 400, Y = 150, W = 10, H = 150 (horizontal: W < H), linked A then B, open 1.
Fire in A: x = 300, y = 50, w = 100 (right edge at A's wall), h = 50, flame height 300.

Contact: 300 > 410? no; 400 < 400? no; 50 + 300 < 0? no; 0 > 150? no → touching. One
unsynced draw u; if u ≤ 0.15: spawn point starts at the gap centre (405, 75); B's centre
X 610 > A's 200 → X = B left + 20 = 430; Y = 75. New fire in B: position (435, 70), size
(10, 10), base 60. If the door is closed (open 0), no draw is made.

### 18.5 Character and item damage

w = 100: R = min(10 × 10, 250) = 100, flame height = 300. A character standing in the
same room within `[left − 100, right + 100]` and between the base and max(ceiling, top +
300) takes √100 = 10 burn per second in total, split over its visible limbs. A vanilla
human (`HumanDefaultRagdoll.xml`: 15 limbs, none hidden) gets per limb per tick
`d = f32(f32(10 × f32(1/60)) / 15)` = **0.011111111**, 15 × d = 0.16666667 per tick. At
w ≥ 500 the total is √500 = 22.36068/s (`f32`), per human limb per tick **0.024845202**;
w = 50: 7.071068/s, per limb **0.0078567425**. R is capped at 250 from w = 625. Path
limit for w = 100: `w + R + flame height` = 100 + 100 + 300 = 500 px. A character behind
a closed door (open state < 0.1) is not burnt. Values are before the limb/armour
modifiers of `character-health.md` §5.5.

Items (§9.2) with w = 100: range `r = 10 √100 = 100` (no 250 cap: w = 900 → r = 300). A
vanilla `oxygenerator` (`OnFire`: `Condition −0.5`, duration 10, not stackable) inside the
box loses 0.5 × dt = 0.008333334 per tick through the duration list while it stays in
range and for 10 s after it leaves it (or the fire dies); an
`ethanolpowergenerator` loses 10/s the same way with duration 1. The fire's width does
not change these rates.

## 19. Test plan

Hand-written fixtures (no install data), fixed seeds for the unsynced stream:

1. **Creation**: point inside a dry hull → fire at +5/−5, size 10; point below the
   surface → none; point outside every hull → none; 17th real fire refused (list length
   16); fake fires unlimited; hint used first, lookup otherwise.
2. **Growth table**: §18.1 rows (position, size, oxygen, g, removal tick 2248).
3. **Size limit**: fire against the left wall grows right only; width capped at the room
   width; h capped by the floor; fake fire capped at its max size.
4. **Water**: §18.2 (removal tick 398, evaporation 331.7); depth 20 → constant width; base
   above the surface → no change; removal inside the water step skips oxygen use (oxygen
   unchanged that tick apart from deterioration and other fires).
5. **Extinguish by amount**: §18.3; positional variant with the 100-px box; the hull
   water decreases by the same amount; no removal without authority.
6. **Merge**: §7 example (survivor index 0, span [0, 210]); touching edges merge; real
   and fake lists merge separately; decal lists combined and sorted.
7. **Spreading**: §18.4 with draws forced to 0.1 (spreads) and 0.2 (does not); draw
   consumed for a non-touching open gap; none for a closed gap; vertical gap above
   (flame height reach) and below; first check on the first update, then every 5 s
   (300 ticks); the new fire is updated in the same tick when its hull is later in the
   hull list.
8. **Character damage**: range box edges (inclusive), the ceiling rule, path blocked by a
   closed door and by a wall gap with open 0.5 (< 0.75), passing an open door; burn split
   by visible limbs (§18.5: 15-limb fixture, w = 100 → 0.011111111 per limb per tick;
   w = 600 → capped at √500, 0.024845202); `OnFire` called with dt.
9. **Item damage**: item outside the hull ignored; fire-proof container chain; range
   10 √w uncapped; no calls on a multiplayer client.
10. **Network**: write/read a status with 3 fires: quantisation to 8 bits, read clamp
    0.05..0.95, index matching, size-setter shift (`x` = received x − (w − old w)/2),
    excess fires removed, a received fire under water discarded.
11. **Fake fires**: no oxygen use, no drift, no spreading draws, no decals, removed when
    psychosis strength reaches 0, evaporates real water; affliction cap of 10 including
    failed creations.
12. **Light/particles** (client, unit level): light jumps to +30 after the fire moved
    > √5 px; range 5 × max(w, h); particle count per second for w = 10, 100, 500 (10, 50,
    200); colour bytes (255, 114, 76) with alpha ⌊255 × u⌋ for u = 0.8 → 204.
13. **Saves**: save a hull with burning fires and reload: no fires; water, oxygen and
    decals as saved (round trip with the save writer).
14. **Friendly fire / spaces**: a fire with a player-team source character in a
    multiplayer setting with friendly fire off burns the source but not its teammates;
    a character in a docked submarine's hull next to the fire is not in range (hidden
    spaces ≥ 5 000 px apart); the same character after walking into the fire's
    submarine is.

Parity against the original (game under Wine, debug console with cheats, or a Lua/C#
probe printing fire lists):

- Sub editor test mode, a vanilla submarine: start a fire with the `fire` console
  command in a closed dry room; sample each fire's position, size and the room's oxygen
  every second; compare with Abyssal's curve (§18.1 shape: growth 20 px/s, burn-out when
  oxygen is gone).
- Same room with 10 / 20 / 30 px of water (`editwater`): constant / shrinking widths as in
  §6.1.
- An open door between two rooms: count the time to spread over many runs (mean ≈ 33 s
  after contact); closed door: never.
- Multiplayer (Abyssal server, original client and vice versa): the client's fire list
  follows the server's within one status event.

## 20. Open questions / UNVERIFIED

- **UNVERIFIED** shipped 1.15.40.0 build identical to the reference commit for these
  files (no reason to doubt it, but nothing was compared): run the §19 parity checks.
  The single-player observations to make there also confirm the derived quirks: the
  20-px water threshold (§6.1), the stray light of a refused fire (§16) and the
  no-fire-in-saves rule (§13.3).
- **UNVERIFIED** psychosis fake fires blocked after ten failed creations (§11): the rule
  follows from the code, but is hard to observe; check with a probe that counts the
  affliction's list (or skip: it only changes how many hallucinated fires appear).
- Open, owned by other specs: the wire encoding of the 8-bit ranged floats in hull
  status events (network spec; `hull-water.md` §12 names the fields); the burn
  affliction itself and the health network messages (`character-health.md`,
  `afflictions.md`); the reactor's temperature model (reactor spec); the status-effect
  position rules (status-effect spec); decals (decal spec).

## 21. Ledger notes (to apply)

One line per original file, `ledger/map.toml` style (`notes = "…"`, source =
"reference"):

- `Barotrauma/BarotraumaShared/SharedSource/Map/FireSource.cs` — "Fire state (top-left
  local position, size, spread timer), creation at +5/−5 with size 10 and surface test,
  growth 20 px/s × min(O2%/10 − 1, 1), settling lerp, size limit, oxygen use 50 × w,
  water/tool extinguish with evaporation, merge (older survives), spreading 15 % per gap
  every 5 s, character burn √min(w,500)/s and item OnFire, authority-only removal, burn
  decals. (spec: docs/specs/fire.md §2–§10, §12)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/FireSource.cs` — "Fire light (range
  5 × max size, colour (255,114,76) with alpha flicker 204..255, +30 offset; a refused
  fire leaks its light until unload, not reproduced) and flame/smoke particles
  (clamp(w/2,10,200)/s); unsynced draws, visual only. (spec: docs/specs/fire.md §14.1,
  §14.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/DummyFireSource.cs` — "Fake fire: max
  size, damage range 5, no oxygen use, no drift, no spreading; still evaporates hull
  water. (spec: docs/specs/fire.md §11)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Hull.cs` — "Fires: real/fake lists, cap
  16, fake purge without psychosis then fake and real update/merge in the hull update,
  status write of fire count and normalised x/top/width, read clamp 0.05..0.95,
  positional extinguish (no caller). (spec: docs/specs/fire.md §3.3, §4.1, §6.3, §13)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Hull.cs` — "Remote fire application by
  index with size-setter shift; editfire cheat (create, extinguish 120/s, remove all).
  (spec: docs/specs/fire.md §3.2, §6.2, §13.2)"
- `Barotrauma/BarotraumaServer/ServerSource/Map/Hull.cs` — "Fire count change triggers
  status events; client fire edits need fire/editfire permission, forced status update
  on count mismatch. (spec: docs/specs/fire.md §13)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Health/AfflictionPsychosis.cs` —
  "Fake fires: max 10, interval lerp(240,30,strength/100), random hull of the sub at
  mid-height, max size 500; fake floods extinguish fake fires 50/s. (spec:
  docs/specs/fire.md §11, §6.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Sounds/SoundPlayer.cs` — "Fire loops
  fire/firemedium/firelarge: range 1000, medium above w 100, large above w 200, left/right
  gains. (spec: docs/specs/fire.md §14.3)"
- `Barotrauma/BarotraumaShared/SharedSource/StatusEffects/StatusEffect.cs` — "`<Fire
  size>` (default 10) creates a fire at the effect position in the entity's hull, size
  set centred. (spec: docs/specs/fire.md §3.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/RepairTool.cs` —
  "Extinguishing along the ray at 10 % steps, 100-px box, real and fake fires;
  fireprobability × dt chance of a fire at 0.9 of the ray (authority). (spec:
  docs/specs/fire.md §3.2, §6.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/Reactor.cs` —
  "Overheating fire timer and firedelay (default 30) creating a fire at the reactor.
  (spec: docs/specs/fire.md §3.2; reactor spec later)"
- `Barotrauma/BarotraumaShared/SharedSource/Events/EventActions/FireAction.cs` —
  "Scripted fire at each target, size (S, S), default 10. (spec: docs/specs/fire.md
  §3.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Explosion.cs` — "Explosions create no fire
  sources; they run OnFire effects (dt 1) of items within half the display range. (spec:
  docs/specs/fire.md §3.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Power/PowerTransfer.cs` —
  add to the existing note: "overvoltage fire creation point and size. (spec:
  docs/specs/fire.md §3.2)"

## 22. Implementation status (Abyssal)

Implemented in `crates/abyssal-sim/src/sim/fire.rs` (component `HullFires` on every hull,
resource `Fires`; the per-hull step runs inside `water::update_hulls` between oxygen
deterioration and the water part, `hull-water.md` §3 steps 3 → 4 → 7):

- §2 state (`FireSource`: top-left local position, size, spread timer, source, damage
  flags, fake marker, decal list), position and size setters.
- §3.1 creation (hint, then hull lookup; surface test; no creation without authority
  unless from the network), §3.3 admission and the cap of 16; size after creation via the
  size setter (`Simulation::start_fire(point, size)`).
- §4.1 order (fake purge without psychosis, fake update + merge, real update + merge;
  descending loops; a fire spread into a later hull burns in the same tick), §4.2 all
  simulation steps including the early stop after a water removal, §4.3, §4.4.
- §5 oxygen use, §6.1 water extinguishing with evaporation, §6.2 tool extinguishing as an
  API over caller-supplied world sample points (`Simulation::extinguish_at`, margin 100,
  each fire once, real and fake) and psychosis fake floods
  (`Simulation::extinguish_fake_fires`).
- §7 merge with the exact index arithmetic (older survives, decals combined and sorted).
- §8 spreading: one unsynced `Range(0, 1)` per open room-to-room gap before the contact
  test, spawn points for horizontal and vertical gaps (vertical clamp quirk reproduced).
- §9.1 / §9.2 as an outbox: each tick's `FireDamageArea`s (box, path limit, burn per
  second, dt, source) in `Fires::damage` / `Simulation::fire_damage()`; item areas only
  with authority. Item areas are consumed by `effects::triggers::fire_effects`
  (`TickSet::Structures`): items with `OnFire` effects, condition > 0, the fire's hull,
  not fire-proof up the container chain, inside the box → `OnFire` with the fire's dt.
- §10 burn decals as positions in the hull's list (cap 10) and the fire's sorted list.
- §11 fake fires as an API: `Simulation::start_fake_fire` (max 500 × 500, psychosis,
  damages nothing, counts as from the network) and `Simulation::set_local_psychosis`.
- Overvoltage fires (`power.md` §7.3 step 6): `PowerNet::fires` requests are consumed in
  `TickSet::SpawnQueue` and started at the item's world position, size 10, no hint.
- Renderer extraction: `SimSnapshot::fires` (id, hull id, world top-left, size, fake).

Not yet (no consumer or caller exists): applying burns to characters and §9.4 path
distance, §9.5 readers, §13 network status and its application,
§14 light/particles/sounds (renderer and audio read the snapshot later), the psychosis
affliction timer and hull choice (§11 first list), reactor / repair-tool / status-effect /
`FireAction` / `editfire` callers, freed-id hull refusal (no docking hulls), hull removal,
decal entities and fading, the hull-level positional extinguish of §6.3 (no caller).

Assumptions (Abyssal choices, not spec facts):

- General hull lookup for fires walks the hull list in order instead of entity-grid cells
  (same answer unless hulls overlap; grid order is UNVERIFIED in `hull-water.md` §4.3). The
  hint is tested against its **world** rect.
- Overvoltage fires start right after the item stage instead of inside the junction box's
  update; nothing in between reads hull fires yet.
- Damage areas are published during the hull update; their future consumers apply them
  later in the same tick.
- Refused fires create no light (§16, allowed by §17).
- Spread contact test compares world coordinates (identical to local within one
  submarine). The vertical-gap clamp uses the upper bound first, so reversed bounds
  (negative width, clients only) do not panic. Gap and hull centres use float halves.
- Fires created by spreading or by overvoltage have no source character. Fake fires made
  through the API damage nothing (both flags off), like psychosis fires.
- Fire ids (`FireSource::id`) are Abyssal's own identity for tools and the renderer; list
  order still follows the original.

Spec questions (answered in the spec text):

1. §18.1 table: oxygen % and g are read before that tick's consumption, x, y, w, h after
   the tick — now stated above the table (the tests' reading is right).
2. §18.2: 331.7 px² is the exact sum; the `f32` rounding note is at the top of §18.
3. §10: a decal's world X is the centre of its visible (hull-clipped) sprite; it equals
   the creation X unless the hull's side walls clip it — §10. The implementation's
   assumption holds for unclipped decals; clipping needs decal sprite sizes (decal spec).
4. §8 step 5: upper bound first, then lower; a reversed span gives `left` — §8 (matches
   the implementation).
5. Spread fires do not inherit the source character — §8 step 6 (matches the
   implementation).

Tests: unit tests in `crates/abyssal-sim/src/sim/fire.rs` (§18.1 table with removal tick
2248 and one decal at ≈ 12.3 s, §18.2 removal tick 398 and evaporation, depth 20 / 10 /
base above the surface, §18.3, size limit, fake-fire differences, §7 example and touching
edges, §18.4 with forced draws including the draw for a non-touching gap and none for a
closed one, vertical gaps above and below, §18.5 areas, decals);
`crates/abyssal-sim/tests/fire.rs` (creation rules, water line, cap of 16, unlimited fake
fires, psychosis purge, fake floods, sealed room burning out at ≈ tick 2245 through the
whole hull update, spreading into a later hull in the same tick and into an earlier one
the next tick, closed door, extinguisher box, damage areas); ignored install test
`every_install_sub_burns` in `crates/abyssal-sim/tests/real_subs.rs` (300 subs, 3 fires
each, 600 ticks, no NaN, fires inside their rooms, ≥ 1 px wide, ≤ 16 per hull).

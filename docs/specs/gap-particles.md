# Gap water-flow particles (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the particles a gap
emits when water flows through it: when emission runs, the "higher/lower surface" fields,
the base position, the density multiplier, the three regimes (heavy flow, light dripping,
idle) for horizontal and vertical gaps, room-to-room and room-to-outside, rates,
positions, velocities and sizes, the water spatter sprite, and the order of random draws.
The particle system itself (prefabs, pool, update, collision, drawing) is
`particles.md`; the water simulation that produces the flow force is `hull-water.md`.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§16 says how).

Related: `hull-water.md` (§1 coordinates, §2.5 surfaces, §4.1 gap state, §4.3 linking
and flow target, §5 gap update, throttling and smoothing, §7 room-to-room, §8
room-to-outside), `particles.md` (§2.7 the four prefabs, §3.3 direct creation, §4 pool,
§8.4 passes), `wall-damage.md` (§6.6 breach open amounts, §6.7 breach burst particles),
`world-rendering.md` (§8.3 gap glow), `random.md` (§3.3).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources

- `C/Map/Gap.cs` (`EmitParticles` and its two local helpers: spatter and gap size)
- `S/Map/Gap.cs` (fields `flowForce`, `lerpedFlowForce`, `flowTargetHull`,
  `openedTimer`, `higherSurface`, `lowerSurface`, `open`; `Update` (call site and
  throttling), `UpdateRoomToRoom`, `UpdateRoomToOut` (where the surfaces are written),
  `IsRoomToRoom`, `Open`)
- `S/Map/Hull.cs` (`Surface`, `WaveY`, `WaterVolume`, `Volume`, `linkedTo`, `Rect`)
- `S/Map/MapEntity.cs`, `S/Map/Entity.cs` (`Position`, `WorldPosition`, `Rect`)
- `S/Map/Structure.cs` (`WallSectionSize` = 96)
- `C/Particles/ParticleManager.cs` (`ParticleCount`, `MaxParticles`, `CreateParticle`,
  `RemoveParticle`)
- Install data: `Content/Particles/ParticlePrefabs.xml` (`watersplash`, `waterdrop`,
  `waterspatter`, `bubbles`; numbers in `particles.md` §2.7)

## 1. When emission runs

- **Client only** (single player included). The dedicated server has no particles.
- It is the last step of a **running** gap update (`hull-water.md` §5.2 step 10): after
  the flow force is computed, clamped (±500 per axis) and smoothed, and after the opened
  timer was decremented by this run's dt. It does **not** run when the gap update stopped
  earlier: throttled ticks (§5.1 there), `open` exactly 0, no links, or both links the
  same hull.
- dt = the gap's run dt = step × ticks since its last run (1, 4 or 8 ticks). So emission
  happens in bursts on the gap's run ticks; outside gaps with flow run every 4 ticks
  (`hull-water.md` §8.6), room-to-room gaps with flow every tick.
- Gaps run in shuffled order (`hull-water.md` §11): the particles of different gaps are
  created in that order, which affects their draw order (`particles.md` §8.5) and which
  ones the pool limit rejects.

## 2. Inputs

All in the gap's hidden coordinates unless "world" is said (`hull-water.md` §1).

| Input | Meaning |
|---|---|
| `rect` `(X, Y, W, H)` | gap rect, `Y` = top |
| `horizontal` | orientation (`hull-water.md` §4.2) |
| `size` | `H` if horizontal, else `W` |
| `room-to-room` | exactly two links |
| `open` | raw open amount (0 < open ≤ 1 here) |
| `F` | this run's flow force (after the ±500 clamp; (0, 0) if no water moved this run) |
| `L` | smoothed flow force after this run (`hull-water.md` §5.3) |
| `target` | flow target hull (`hull-water.md` §4.3 step 5, §7, §8); **never cleared**: when no water moves it keeps the last target |
| `opened` | opened timer after this run's decrement |
| `higher`, `lower` | "higher/lower surface" (§2.1) |
| `T` | particle timer (per gap, starts at 0) |
| `n`, `N` | live particle count and limit of the pool (`particles.md` §4) |
| `sub` | the gap's submarine (`Position` = hidden → world offset), or none |

### 2.1 Higher and lower surface

Written only by the water rules, used only here, only for **horizontal** gaps (§4).
Both start at 0 and keep their last value when not written.

| Case | `higher` | `lower` |
|---|---|---|
| Room-to-outside, horizontal (`hull-water.md` §8) | the hull's simulated surface | the gap's **top** (`rect.Y`) |
| Room-to-outside, vertical | not written | not written |
| Room-to-room, horizontal (`hull-water.md` §7.2): written after the "both hulls dry" return, before the contact test | `max(S1, S2 + off)` (the higher of the two simulated surfaces, `off` = submarine offset of §7.1 there) | written only when water actually flows (after the source-has-water check): `target surface − target's **last** wave height` (`S1 − y1[n1−1]` when flowing into hull 1, `S2 − y2[n2−1]` when flowing into hull 2) |
| Room-to-room, vertical | not written | not written |

Note the minus sign and the use of the **last** wave column for hull 2 (whose column
next to the gap is the first): derived quirks, reproduce. Room-to-room `higher` does not
add the source's edge wave height.

## 3. Early exits

In order; none of them touches the particle timer:

1. No target hull → nothing.
2. Room-to-room gap whose two links are hulls `A`, `B`: nothing if `A`'s linked entities
   contain `B`, or if any hull linked to `A` has both `A` and `B` among its own linked
   entities, or the same for any hull linked to `B`. ("Linked" = the editor links that
   join several hulls into one room; derived: no flow particles inside one logical room.)

## 4. Base position

`P = gap centre` = `(X + W/2, Y − H/2)` (float halves).

1. Horizontal gap: `P.x += sign(F.x)` (this run's force: 0 when nothing flowed);
   `P.y = clamp(rand(higher, lower), Y − H, Y)` (one draw, **every** time this point is
   reached, whatever regime follows; `rand(a, b)` with `a > b` returns values in `(b, a]`).
2. Clamp into the target hull's rect with a 1-px margin:
   `P.x = clamp(P.x, tX + 1, tX + tW − 1)`, `P.y = clamp(P.y, tY − tH + 1, tY − 1)`
   (the target's hidden rect; if the target is narrower than 2 px the lower bound wins).

World position of a particle spawned at `p` = `p + sub.Position` (or `p` with no
submarine). All particles below are created by name with the target hull as the hull
guess, so they get the target hull as their current hull if the world point is inside
it (`particles.md` §5 step 3), and draw order `Default` (`particles.md` §3.3).

## 5. Density multiplier

`m = (1 − n / N)²` (float division, evaluated once per call before any particle of this
call is created). With an empty pool `m = 1`; at 750/1500 `m = 0.25`; at the limit `m = 0`
(no emission: the interval becomes infinite). With `N = 0` (limit never set) `m` is NaN
and no regime emits (comparisons with NaN are false; the vertical `max(…, 10)` returns
NaN too).

## 6. Regime selection and the particle timer

| Condition (checked in order) | Regime | Timer |
|---|---|---|
| `|L|² > 20 000` (|L| > 141.42) | heavy flow (§7 horizontal, §8 vertical) | `T += dt` first |
| `|L|² > 100` (|L| > 10) **and** (`size ≤ 96` **or** room-to-outside) | light dripping (§9) | `T += dt` first |
| otherwise | idle | `T = 0` |

The thresholds use the **smoothed** force; velocities mostly use the **current** force
(each rule says which). Every regime emits in a loop: with `interval = 1 / rate`,
**while** `T > interval`: emit one group, `T −= interval`. The leftover carries to the
next run.

## 7. Heavy flow, horizontal gap

`rate = open × H × 0.1 × m`; if `opened > 0`: `rate ×= 1 + opened × 10`.

Per loop iteration, with `P` carried between iterations (it is changed by step 3):

1. `v = (clamp(F.x, −5000, 5000) × rand(0.5, 0.7), F.y × rand(0.5, 0.7))` (two draws, x
   first; `F.y` is 0 for horizontal gaps, the draw still happens; the ±5000 clamp never
   binds after the ±500 clamp).
2. If target water < 0.95 × target volume:
   - `watersplash` at world(`P`) − (0, rand(0, 10)) (draw before creation) with
     velocity `v`, rotation 0. If created: if it got **no current hull**, remove it from
     the pool at once; then (also when removed, harmlessly) `size ×= min(|F.x| / 500, 5)`.
   - If `size ≤ 96` or room-to-outside: a water spatter (§10).
3. If `|F.x| > 300` and target water > 0.1 × target volume (bubbles):
   - `P.x += sign(F.x) × 10` (accumulates over iterations; not re-clamped);
   - `P.y = Y − H/2` (**integer** division) if `H < 32`; else
     `P.y = rand(Y − H + 16, clamp(lower, Y − H + 16, Y − 16))`;
   - `bubbles` at world(`P`) with velocity `v`, rotation 0 (kept even without a hull).
   The shifted `P` (x and y) is also used by the splash and spatter of the **following**
   iterations of this call (derived quirk; splashes then drift inward along the jet and may
   leave the target hull, in which case they are removed by step 2).
4. `T −= interval`.

Splash velocity magnitude: 250–350 px/s at the force cap; splash size factor 1 at
`|F.x| = 500`, 0.4 at 200.

## 8. Heavy flow, vertical gap

1. If `sign(target.worldY − gap.worldY) ≠ sign(L.y)` → return **without** emitting (the
   timer was already increased: while the smoothed flow points away from the target, `T`
   keeps growing, and a burst of `T / interval` groups comes out on the first run where
   the directions agree again; derived quirk, reproduce). World Y = rect centre + the
   submarine's `Position.Y`.
2. `rate = max(open × W × m, 10)` (no opened boost).
3. Per iteration:
   1. `P.x = randInt(X, X + W + 1)` (integer range, upper bound exclusive: an integer in
      `[X, X + W]`); `P.y` stays the clamped base value (the target's edge, 1 px inside).
   2. `v = (L.x × rand(0.5, 0.7), clamp(L.y, −500, 1000) × rand(0.5, 0.7))` (smoothed
      force; x first).
   3. If target water < 0.95 × target volume:
      - `watersplash` at world(`P`) with `v`; if created and without a current hull,
        removed; `size ×= clamp(W / 50, 1.5, 4)`;
      - if `size ≤ 96` or room-to-outside: a water spatter (§10).
   4. If `|F.y| > 190` **and** `rand(0, 1) < 0.3` (drawn only if the first test passes)
      **and** target water > 0.1 × target volume: `bubbles` at world(`P`) with velocity
      `F / 2` (current force).
   5. `T −= interval`.

## 9. Light dripping

Only for gaps with `size ≤ 96` or room-to-outside (§6). `rate = open × 10 × m`. Per
iteration, at the base position `P` (§4, not moved):

1. `v = F` (current force); vertical gaps: `v.x ×= rand(1, 3)`.
2. If target water < target volume (note: full volume, not 0.95):
   - prefab = `waterdrop` if `rand(0, open) < 0.05`, else `watersplash` (draw first);
     probability of a drop = `min(1, 0.05 / open)`;
   - create it at world(`P`) with `v`, rotation 0. **No** size change and **no** removal
     when it has no hull.
   - a water spatter (§10).
3. `bubbles` at world(`P`) with `v` — **always**, also when the target is full.
4. `T −= interval`.

## 10. Water spatter

Position `Q = P` (the current `P`, including any bubble shift of §7), then: horizontal
gap: `Q.y = Y − H/2` (integer division), rotation `0` if `L.x > 0` else `π`; vertical gap:
`Q.x = X + W/2` (integer division), rotation `−π/2` if `L.y > 0` else `π/2` (screen-space
rotations: 0 = +x, π = −x, −π/2 = up on screen, π/2 = down). Create `waterspatter` at
world(`Q`), velocity 0, that rotation. If created: removed when it has no current hull;
`size ×= clamp(|L| / 200, 0.5, 1)`.

With the vanilla prefab (`particles.md` §2.7): 256×128 cells with origin (0.1, 0.5), so the
sprite extends from `Q` into the room along the flow direction (rotation ± up to 20°),
appearing after 0–0.2 s and animating 32 frames in 1 s. Its `drawontop` is ignored
(direct creation).

## 11. Prefabs used and where they show

| Prefab | From | Target / blend | Visible (`particles.md` §8.4) |
|---|---|---|---|
| `watersplash` | heavy (§7, §8), drip (§9) | Air / alpha | only in hull air (above the water surface), falls with −980 px/s², bounces off hull walls |
| `waterdrop` | drip (§9) | Air / alpha | hull air; deleted on wall contact |
| `waterspatter` | §10 | Air / alpha | hull air; static |
| `bubbles` | heavy (§7, §8), drip (§9) | Water / alpha | only under water (in-hull ones in the water copy pass); deleted on wall contact; rises 10 px/s² |

Derived look: the jet of a breach is a stream of growing, fading white splash puffs
from the opening into the room plus a static spatter sheet at the opening while the
room is mostly dry; once the water covers the opening the splashes are hidden under the
surface and only bubbles remain visible.

Not emitted by gaps: no particles on the hull water surface itself (`particles.md` §9).
The wall-breach burst (`shrapnel`, `whitespark`) is a one-time wall-damage effect
(`wall-damage.md` §6.7 step 4). The additive glow at outside breaches is a light-map
sprite, not a particle (`world-rendering.md` §8.3).

## 12. Constants

| Name | Value | Rule |
|---|---|---|
| Heavy-flow threshold | `|L|² > 20 000` | §6 |
| Drip threshold | `|L|² > 100` | §6 |
| Drip size limit | gap size ≤ 96 (wall section size) for room-to-room | §6, §7, §8 (spatter) |
| Density multiplier | `(1 − n/N)²` | §5 |
| Horizontal heavy rate | `open × H × 0.1 × m` | §7 |
| Opened boost | `× (1 + opened × 10)` while opened > 0 | §7 |
| Vertical heavy rate | `max(open × W × m, 10)` | §8 |
| Drip rate | `open × 10 × m` | §9 |
| Velocity spread | `× rand(0.5, 0.7)` per axis | §7, §8 |
| Horizontal x clamp | ±5000 | §7 |
| Vertical y clamp | [−500, 1000] (smoothed force) | §8 |
| Splash nearly-full cut | target water < 0.95 V | §7, §8 |
| Drip cut | target water < V | §9 |
| Bubble water minimum | target water > 0.1 V | §7, §8 |
| Horizontal bubble force | `|F.x| > 300` | §7 |
| Vertical bubble force / chance | `|F.y| > 190`, 30 % | §8 |
| Bubble x step | 10 px per bubble | §7 |
| Bubble y margin | 16 px; gaps under 32 px use the centre | §7 |
| Splash y jitter | `rand(0, 10)` px down | §7 |
| Horizontal splash size | `× min(|F.x| / 500, 5)` | §7 |
| Vertical splash size | `× clamp(W / 50, 1.5, 4)` | §8 |
| Drop chance | `rand(0, open) < 0.05` | §9 |
| Vertical drip x spread | `v.x × rand(1, 3)` | §9 |
| Spatter size | `× clamp(|L| / 200, 0.5, 1)` | §10 |
| Target clamp margin | 1 px | §4 |

All "Matches original behaviour" constants.

## 13. Worked examples

Floats rounded for reading; the f32 timer comparisons were checked.

### 13.1 Small breach, room-to-outside, horizontal: dripping

The setup of `hull-water.md` §8.6: hull `(0, 100, 200, 100)`, V = 20 000, empty; breach gap
`(198, 50, 4, 50)`, horizontal, size 50, open 0.5, no submarine offset; empty pool (m = 1).

- First run (tick 8, dt = 8/60): F = L = (−104.17, 0) (jump: opened timer > 0). |L|² =
  10 851: not heavy, but > 100 and room-to-outside → **dripping**. T = 0.13333; rate =
  0.5 × 10 = 5/s, interval 0.2 → nothing yet. `higher` = hull surface (≈ bottom 0, it
  eases up), `lower` = 50.
- Second run (tick 12, dt = 4/60): F = (−104.17, 0), L unchanged. T = 0.20000002 > 0.2 →
  one group, T ≈ 0:
  - `P` = centre (200, 25) → x = 200 + sign(−104.17) = 199; y = clamp(rand(S, 50), 0, 50);
    clamped into the hull: x 199, y ∈ [1, 50];
  - v = (−104.17, 0); water 1250 < 20 000 → `waterdrop` with 10 % probability
    (`rand(0, 0.5) < 0.05`), else `watersplash`, at `P`;
  - spatter at (199, 50 − 25 = 25), rotation π, size × clamp(0.52, 0.5, 1) = 0.52;
  - `bubbles` at `P`, v (−104.17, 0) (invisible while above the water).
- Then one group every third run (12 ticks, 0.2 s): 5 groups/s. A splash leaves the
  opening at 104 px/s and falls: after 0.25 s it is 26 px in and 31 px lower; from at most
  50 px up every one reaches the floor within 0.32 s (bounce: vy × −0.2, vx × 0.99).
- Heavy flow for an outside horizontal gap needs `8.33 × size × open² > 141.42`, i.e.
  `size × open² > 16.97` (with |F| below the 500 cap): this 50-px breach needs open >
  0.58 (damage ratio above ~0.87, `wall-damage.md` §6.6); dripping needs
  `size × open² > 1.2` (open > 0.155).

### 13.2 Fully open outside gap, horizontal: heavy flow

Hull `(0, 200, 400, 200)`, V = 80 000, empty; gap `(398, 150, 4, 100)` horizontal (right
wall), open 1, created at once (opened timer 1.0); m = 1.

- First run (tick 8, dt = 8/60): δ = 500 × 100 × 1 × 8/60 = 6666.7; F.x = −6666.7 / 8 =
  −833.3 → clamped −500; L = (−500, 0). |L|² = 250 000 → **heavy**. Opened = 0.8667 →
  rate = 1 × 100 × 0.1 × (1 + 8.667) = 96.7/s, interval 0.010345; T = 0.13333 →
  **12 groups**, T left 0.00919.
  - `P` = (400 − 1 = 399, clamp(rand(S≈0, 150), 50, 150)) → about a third of the draws
    land on 50 (gap bottom);
  - each group: v.x ∈ [−350, −250], v.y = 0; water 6666.7 < 76 000 → `watersplash` at
    (399, P.y − rand(0, 10)), size × min(500/500, 5) = 1; spatter at (399, 100), rotation
    π, size × clamp(500/200, 0.5, 1) = 1; bubbles: |F.x| = 500 > 300 but water 6666.7 ≤ 8000 → none.
- Second run (dt = 4/60): water 10 000 > 8000 → bubbles now: opened 0.8 → rate 90/s,
  T = 0.0759 → 6 groups. Bubble 1 at x 389, bubble 2 at 379, … (10 px steps), y ∈
  [66, 134]; the splashes of groups 2–6 start from the last bubble's position.
- Opened timer ≤ 0 after ~1 s of runs → 10 groups/s (0.67 per 4-tick run). Splashes and
  spatters stop at 95 % full (76 000); bubbles continue while |F.x| > 300.

### 13.3 Hatch between rooms, vertical, water falling down

Upper hull U `(0, 300, 300, 100)` with 10 000 px² of water, lower hull D `(0, 200, 300,
200)` empty (V = 60 000); hatch gap `(100, 202, 128, 4)`, vertical, open 1 → sizeMod 1.28.

- First run (tick 8): δ = min(10 000, 25 000 × 1.28 × 8/60 = 4266.7) = 4266.7; F.y =
  clamp(−4266.7 / 8, −200, 0) = −200; F.x = wave difference (0 at rest). L = (0, −200),
  |L|² = 40 000 → **heavy**. Target D: worldY 100 < gap 200 → sign −1 = sign(L.y) → emit.
  rate = max(128, 10) = 128/s, interval 0.0078125; T = 0.13333 → **17 groups**.
  - `P.y` = clamp(200, 1, 199) = 199 (1 px inside D's top); each group `P.x` = an integer
    in [100, 228];
  - v = (0, −200 × rand(0.5, 0.7)) = (0, −100 … −140); water 4266.7 < 57 000 →
    `watersplash`, size × clamp(128/50 = 2.56, 1.5, 4) = 2.56; no spatter (128 > 96,
    room-to-room);
  - |F.y| = 200 > 190 → one `rand(0, 1)` per group; water 4266.7 ≤ 6000 → no bubbles.
- Then every tick (room-to-room with flow): rate 128/s → 2–3 groups per tick until U is
  empty; L then decays (`hull-water.md` §5.3) and emission stops once |L| ≤ 141.42 (no
  dripping for a 128-px room-to-room gap).

### 13.4 Door between rooms, horizontal

Left hull A `(0, 100, 200, 100)` with water level 80 (W = 16 000), right hull B
`(202, 100, 200, 100)` empty; door gap `(198, 100, 4, 100)` (centre x 200), open 1, not
just opened (opened ≤ 0).

- Pressures 80 and 0 → flow A → B; δ per tick = 80 × 300 × 1.0 / 60 = 400 → F = (400, 0)
  (below the ±500 clamp), heavy. `higher` = max(80, 0) = 80; `lower` = S_B − y_B[last] = 0.
- `P.x` = 200 + 1 = 201 → clamped into B: 203. `P.y` = clamp(rand(80, 0), 0, 100) ∈ (0, 80]
  → clamped into B [1, 99].
- rate = 1 × 100 × 0.1 = 10/s → one group every 6 ticks: splash v.x 200–280, size × 0.8;
  no spatter (size 100 > 96, room-to-room); bubbles once B holds > 2000 (|F.x| = 400 >
  300), stepping +10 px each.

## 14. Randomness

All draws are on the **unsynced** stream (`random.md` §3.1); nothing here affects the
simulation. Order per call: horizontal gaps: the base-position draw (§4) — always, if the
early exits pass. Then per group, in the order of §7 / §8 / §9 / §10: the velocity draws,
the splash's y jitter (horizontal heavy), the drop/splash choice (drip), the particle's
own initialisation draws (`particles.md` §5; none if the pool rejects or culls it), the
spatter's initialisation draws, the bubble decision draws (`rand(0, 1)` vertical; bubble
`P.y` horizontal when `H ≥ 32`) and the bubble's initialisation draws. Abyssal may use
any unsynced generator (`random.md` §8) but should keep this structure so a seeded test
can compare sequences.

## 15. Edge cases

1. Docking gaps (`hull-water.md` §4.5) belong to the first submarine and link one
   docking hull in each submarine's hidden space. When the target is the docking hull
   of the **gap's own** submarine, everything is consistent. When the target is the
   **other** submarine's hull, the base position (gap's frame) is clamped into the
   target's rect (other frame) and then converted to world with the **gap's** submarine
   offset, so the spawn point lands off by `gapSub.Position − targetSub.Position`
   (the two submarines occupy different hidden regions, `submarine-format.md` §5 step 3,
   so this is normally a large offset). Such particles are usually culled at creation
   (off screen, `particles.md` §4.4); if not, heavy-flow splashes and spatters are
   removed (no hull at that point), drips and bubbles stay at the wrong place. Derived;
   reproduce (no flow particles appear on the other submarine's side of a docking port).
2. Gap without a submarine: world = hidden.
3. `rate` 0 (m = 0): no emission, the timer still grows in heavy/drip regimes (it is only
   reset in the idle regime), so a burst follows when the pool frees up (derived).
4. Vertical heavy blocked by direction (§8 step 1): unbounded timer growth, then a burst.
   Abyssal reproduces it (a cap would change the picture).
5. A stale target (no water moved for a while): emission continues toward the last target
   until L decays below the thresholds.
6. Particles that get no current hull: splashes and spatters of heavy flow are removed at
   once; drip splashes/drops and all bubbles stay as outside particles (world
   coordinates, in water; `particles.md` §8.4).
7. The size of a removed splash is still multiplied (no effect: the next initialisation
   resets it).

## 16. UNVERIFIED

1. Overall look and density against the original: verify with screenshots of the four
   §13 setups in the sub editor test mode (fixed camera, particle count shown by the
   debug HUD "Particle count: n/N").
2. Docking ports (§15.1): expected no visible flow particles on the second
   submarine's side. Verify by flooding one docked sub and watching both sides.
3. Whether players perceive the vertical-gap burst (§8 step 1) — only a fidelity note;
   reproduce regardless.

## 17. Test plan

Fixtures are hand-written hulls and gaps (no vanilla files); particle prefabs are fixture
copies with our own values for the four names (or the real ones in ignored tests).

1. **Exits**: no target; room-to-room between editor-linked hulls (direct link and a
   third hull linking both) → no particles, timer unchanged.
2. **Surfaces**: run the water update for the §2.1 cases and assert `higher`/`lower`
   after each run, including the stale values when water stops.
3. **Regimes and timer**: L just above/below 141.42 and 10, size 96/97 room-to-room vs
   outside, idle reset; f32 timer accumulation of §13.1 (first group on the second run).
4. **Rates**: §13.2 (12 then 6 groups with the opened boost), §13.3 (17 groups), density
   multiplier with a pre-filled pool (n = 750 of 1500 → a quarter of the rate).
5. **Positions and velocities** with a seeded stream: base position clamps, bubble
   x accumulation and its effect on later splashes, vertical integer x range, spatter
   position/rotation per orientation and flow sign, size factors.
6. **Docking**: two fixture subs with different hidden offsets and a docking gap;
   flow into each side; assert the computed world spawn points of §15.1.
7. **Removal**: heavy splash spawned outside the target (bubble-shifted) is removed;
   drip splash outside is kept.
8. **Vertical direction block**: L pointing away for k runs, then back → burst size
   `floor(T / interval)`.
9. **Parity (ignored, needs the install)**: screenshot comparison of §16.1.

## Ledger notes (to apply)

- `Barotrauma/BarotraumaClient/ClientSource/Map/Gap.cs`: "Gap flow particles: exits for
  linked rooms, base position from higher/lower surface clamped into the target hull,
  density (1−n/N)², heavy (|L|²>20000: horizontal open·H·0.1 with opened boost, vertical
  max(open·W,10) with direction check), drip (|L|²>100, size≤96 or outside, open·10),
  watersplash/waterdrop/bubbles/waterspatter rules. (spec: docs/specs/gap-particles.md)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Gap.cs`: "higherSurface/lowerSurface
  written by room-to-room horizontal (max surfaces; target surface − last wave) and
  room-to-outside horizontal (hull surface; gap top); emission is the last step of a
  running update. (spec: docs/specs/gap-particles.md §1, §2.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Structure.cs`: "WallSectionSize 96 also
  limits gap dripping/spatter for room-to-room gaps. (spec: docs/specs/gap-particles.md §6)"

## Implementation status (Abyssal)

Breaches (2026-12-21): breach gaps now keep their freed id, so `flow_view` lists them and
they emit; the per-gap timers are keyed by the gap's creation index instead of its id (two
breaches made in a row share a freed id). Test: `abyssal-sim/tests/runtime_gaps.rs`
(`breach_gaps_keep_their_freed_id_and_reach_the_particles`).

Implemented:

- §1–§2 simulation side (`crates/abyssal-sim/src/sim/water.rs`): `GapState` keeps
  `higher_surface`/`lower_surface` (gap-local, written where §2.1 says) and `emission`
  (the run's dt and its position among this tick's emitting runs, set at the end of a
  running update). `water::flow_view` (also `SimSnapshot::gaps`) exports hulls and gaps
  with links, flow target, current and smoothed force, opened timer, surfaces and the
  submarine frames. Test: `crates/abyssal-sim/tests/gap_particles.rs`.
- §3–§10 client side (`crates/abyssal/src/view/particles/gaps.rs`): exits, base position
  and clamps (lower bound wins), density `(1 − n/N)²` with the NaN case, regimes and
  timer per gap id, heavy horizontal (opened boost, bubble shift reused by later
  splashes), heavy vertical (direction block with the growing timer, `max` that keeps
  NaN), dripping, spatter, removal of hull-less heavy splashes and spatters, the order
  of random draws of §14. Gaps emit in the shuffled order they ran in.

Assumption (spec question): `hull-water.md` §7.2 does not say that a horizontal
room-to-room run changes the flow target, but §2.1 here ("target surface", hull 1 or
hull 2) and the §13.4 example (`P` clamped into B, the destination) need it. Abyssal
sets the flow target to the destination hull after the source-has-water check of §7.2
step 3, where `lower` is written. Nothing else in the simulation reads the flow target.

f32 note on §13.4: with rate 10/s the timer after six ticks equals the interval
exactly (`6 × 1/60 = 0.1` in f32), so the first group comes on the 7th tick; later
groups follow every 6 ticks.

Tests: `cargo test -p abyssal --bin abyssal particles` (§13.1 first group on the second
run, §13.2 12 then 6 groups and bubble x steps, §13.3 17 groups and the direction-block
burst, §13.4 position and spacing, exits for linked rooms, density with a half-full
pool, idle reset).

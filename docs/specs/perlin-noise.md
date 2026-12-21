# Perlin noise: direct noise and the cached noise map (shared behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. One place for the two noise
functions the original uses everywhere (camera shake, menus, lights, deformations,
animation, level object clustering): the **direct noise** `Pn(x, y, z)` and the **cached
noise map** `M(x, y)`. Other specs point here; `camera.md` §3.4, `character-rendering.md`
§6.9 and `level-objects.md` §4.3 describe their own use and refer to this file for the
exact arithmetic.

Written in our own words; no code copied. The permutation table is Ken Perlin's published
reference table (public), not game data. "Derived" = follows from reading the reference
source; values marked "model" come from an independent model of this spec and are
UNVERIFIED until the probe (`random.md` §9.4) confirms them.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources

- `S/ProcGen/PerlinNoise.cs` (direct noise, octave sum, cached map; the file credits a
  third-party author under CC BY 4.0 — Abyssal's implementation follows Ken Perlin's 2002
  reference algorithm and this spec, not that file)
- Users checked for the level question (§4): `S/Map/Levels/Level.cs`,
  `S/Map/Levels/CaveGenerator.cs`, `S/Map/Levels/LevelData.cs`,
  `S/Map/Levels/LevelGenerationParams.cs`, `S/ProcGen/Voronoi.cs` (no use),
  `S/Map/Levels/LevelObjects/LevelObjectManager.cs` (use), and every other caller found by
  searching the reference for the class name (client visuals, animation, hulls, turrets,
  holdables, the end mission).

## 1. Direct noise `Pn(x, y, z)`

Inputs and all arithmetic in **double**. Result nominally in [0, 1].

1. **Cell and fraction, truncation toward zero** (not floor): for each axis, `k` = the
   coordinate converted to a 32-bit int by truncation toward zero; cell index = `k AND 255`
   (two's complement, so −1 → 255, −3 → 253); fraction = coordinate − `k` (exact in double;
   **negative** for negative non-integer coordinates, in (−1, 0]). For non-negative inputs
   this equals floor. Coordinates outside the int range are not reached by any caller.
2. Fade per axis: `f(t) = t³·(t·(6t − 15) + 10)` evaluated in that grouping, applied to the
   fraction **as is** (for a negative fraction the fade is not in [0, 1]: f(−0.5) = −2.375,
   f(−1) = −31).
3. Hash with the 512-entry doubled reference permutation `p[i] = perm[i mod 256]`:
   a = p[xi] + yi, aa = p[a] + zi, ab = p[a + 1] + zi, b = p[xi + 1] + yi, ba = p[b] + zi,
   bb = p[b + 1] + zi.
4. Gradient `g(h, x, y, z)` with h = hash AND 15: u = x if h < 8 else y; v = y if h < 4,
   x if h is 12 or 14, else z; result = (u if bit 0 clear else −u) + (v if bit 1 clear
   else −v).
5. Interpolation `L(a, b, t) = a + t·(b − a)`, in this order: x1 = L(g(p[aa], X, Y, Z),
   g(p[ba], X−1, Y, Z), u); x2 = L(g(p[ab], X, Y−1, Z), g(p[bb], X−1, Y−1, Z), u);
   y1 = L(x1, x2, v); then the same with p[aa+1], p[ba+1], p[ab+1], p[bb+1] and Z − 1 for
   y2; r = L(y1, y2, w) (X, Y, Z the fractions; u, v, w their fades).
6. Result = (r + 1) ÷ 2.

**Negative coordinates give values far outside [0, 1]** (step 2 extrapolates): a model
sample of 200 000 points with x ∈ [−30, 30], y ∈ [−60, 15] ranged from about −3272 to
+2406, 29 % negative. This is the original's behaviour and must be reproduced.

## 2. Octave sum (used only to build the map)

`O(x, y, z, frequency, octaves, persistence)`: total = 0, amplitude = 3; for each octave in
order: total += `Pn(x·frequency, y·frequency, z·frequency)` × amplitude; amplitude ×=
persistence; frequency ×= 2. All double. Note the summed values are the **0…1-mapped**
`Pn`, not the raw −1…1 noise.

## 3. Cached noise map `M(x, y)`

### 3.1 Construction (once per process)

1. 256 × 256 single-precision values. For cell (i, j), i = x index, j = y index:
   value = (single) `O(i ÷ 256.0, j ÷ 256.0, 0.5, 10, 4, 0.5)` (divisions in double; so
   octaves have frequencies 10, 20, 40, 80, amplitudes 3, 1.5, 0.75, 0.375, z = 0.5 ×
   frequency). Each value is rounded to single precision **before** normalization.
2. min and max over all 65 536 single values (single comparisons).
3. Each value v becomes (v − min) ÷ (max − min), computed in **single** precision.

The row layout is free (the original stores x + 256·y); the lookup below addresses (x, y).

### 3.2 Lookup `M(x, y)` (single precision)

1. x = |x| mod 1 (single remainder); same for y.
2. Fold: X = 2x·256 if x < 0.5, else 256 − 2(x − 0.5)·256 (products left to right:
   x·2·256, (x − 0.5)·2·256); X = min(X, 255). Same for Y.
3. Corners: x0 = trunc(X), x1 = ceil(X) (X ≥ 0, so trunc = floor); same for y.
4. tx = X mod 1, ty = Y mod 1; `l(a, b, t) = a + (b − a)·t` in single;
   result = l(l(c(x0, y0), c(x1, y0), tx), l(c(x0, y1), c(x1, y1), tx), ty).

A NaN input reaches an out-of-range index in the original (exception); callers never pass
one. Abyssal may keep a guard.

## 4. Level generation and noise

Searched every caller: **the level geometry does not use noise.** Level data, parameter
choice, tunnels, Voronoi sites and graph, caves, abyss, sea floor (§6 of
`level-generation.md`: mountains and subdivision draws, no noise), cell rounding, ice
spires and walls use only the random streams. Inside the generation pipeline the only user
is the **level object stage** (`level-generation.md` stage 21, `level-objects.md` §4.3):
the spawn-position clustering value from `Pn` at the edge's point 1 ÷ 10 000 and ÷ 20 000
(level y is negative on the sea floor and abyss walls, so the truncation rule and the
out-of-range values of §1 matter there), and `M` at the prefab's clustering group. Both
feed a synced weighted pick, so both must be bit-exact for seed parity. Every other user
is visual or runtime (client effects, animation, hull water waves, turrets, holdables),
specified in its own spec.

## 5. Implementation status (Abyssal)

Implemented (2026-12-21) in `crates/abyssal-core/src/perlin.rs`; all of §1–§3 hold. The
changes from the earlier floor-based version:

1. `noise`: the integer part is the coordinate truncated toward zero, cell index = that
   integer (as i64) `& 255`, fraction = coordinate − integer part (§1.1). Fade, gradients
   and interpolation order were already as in §1. Inputs ≥ 0 are unaffected, so the
   camera, menu and light users keep their results.
2. `NoiseMap::build`: per cell, the octave sum of §2 (0…1-mapped noise, double, octave
   order from 0) is rounded to `f32`; min and max are taken over the `f32` values and the
   normalization `(v − min) / (max − min)` is done in `f32` (§3.1). The earlier version
   summed the raw −1…1 noise and normalized in double: mathematically the same map, but
   about 69 % of the cells differed by 1–3 units in the last place.
3. `sample` already matched §3.2. Abyssal's guard: a non-finite input returns 0.5 (checked
   before the fold, since a single-precision `min` would turn NaN into the last cell).
4. Tests (`perlin.rs`): every vector of §6 bit-exact (both columns of the `Pn` table, the
   four map cells), the truncation and wrap of the cell index (−1 → 255, −3 → 253,
   −256.5 → 0), fade extrapolation (f(−0.5), f(−1)), zero on positive and negative lattice
   points, period 256 for both signs, values outside 0–1 for negative inputs, the
   single-precision construction of every cell, exact cell hits, mirror and clamp of the
   lookup, bilinear interpolation, and the non-finite guard.

Remaining: replace the model vectors by probe values (§6) and mark the ledger entry
`parity` then.

## 6. Test vectors (model, UNVERIFIED until the probe)

`Pn` (double):

| (x, y, z) | Pn (truncation, original) | floor variant (current Rust) |
|---|---|---|
| (3.14, 42.0, 7.0) | 0.5684599793920001 | same |
| (0.3, 0.7, 0.5) | 0.4130989136 | same |
| (−0.25, 0.3, 0.5) | 0.847354423828125 | 0.5943068994140625 |
| (−1.75, −2.5, 0.5) | 46.43959045410156 | 0.4385986328125 |
| (−0.0123, −3.0456, 0.5) | 0.37218365684224164 | 0.37203839480877976 |
| (−12.5, 4.25, 0.5) | 2.20068359375 | 0.591552734375 |

Map cells after normalization (single): (0, 0) = 0.4918348789215088, (1, 0) =
0.5189511179924011, (1, 1) = 0.5640246868133545, cell index 12 345 in x + 256·y layout
(x = 57, y = 48) = 0.5535476207733154.

Probe (`random.md` §9.4): call the shipped noise functions by reflection for a grid of
negative and positive inputs and dump the whole cached table (65 536 floats as bit
patterns) as a fixture written by our tool.

## 7. Ledger notes (applied)

- `Barotrauma/BarotraumaShared/SharedSource/ProcGen/PerlinNoise.cs` — append: "Truncation
  rule, out-of-range values for negative inputs, octave sum of the 0–1 noise, single
  precision table and normalization; not used by level geometry. (spec:
  docs/specs/perlin-noise.md)"

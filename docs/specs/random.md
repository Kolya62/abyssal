# Random number generators and seeds (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79, .NET 8 runtime (the game's
target framework). This must be **bit-exact**: level, outpost and map generation, mission
and event selection and several networked values depend on producing the same sequences
as the original. Describes the game's Mersenne-Twister generator, the `Rand` helper and
its streams, how integer seeds are derived from strings, the seeded .NET `System.Random`
algorithm that a few per-entity generators use, and where each generator is (re)seeded.

Written in our own words; no code copied. Constants and formulas are reproduced because
behaviour depends on them. "Derived" = follows from reading the reference source (and, for
§5, the MIT-licensed .NET runtime source); nothing here has been checked against the
running game yet (§9 says how). Usage lists (which subsystem draws from which stream) are
in `game-loop.md` §8 and are not repeated here.

Related: `game-loop.md` §8 (streams and their users), `xml-reading.md` §4.8 (MD5-based
identifier hash, a different hash used for prefab ids), `submarine-format.md` (hidden
container conversion), `docs/ARCHITECTURE.md` §8.3 (deterministic generation).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`,
`H/` = `DLC/Home & Harbor/SharedSource/`.

## Sources

- `S/Utils/MTRandom.cs` (the Mersenne-Twister generator)
- `S/Utils/Rand.cs` (streams, `GetRNG`, `SetSyncedSeed`, `SetLocalRandom`, `Range`,
  `Int`, `Value`, `Vector`, `Color`, thread check)
- `L/Extensions/RngExtensions.cs` (float and double `Range` on any generator)
- `S/Extensions/IEnumerableExtensions.cs` (`Randomize`, `Shuffle`, `GetRandom*`,
  `GetRandomByWeight`)
- `S/Utils/ToolBox.cs` (`StringToInt`, `IdentifierToInt`, `RandomSeed`,
  `SelectWeightedRandom`, `GetRandomLine`)
- `L/Utils/ToolBoxCore.cs` (MD5 string hash, only to contrast with §4)
- `Libraries/XNATypes/MathHelper.cs` (`TwoPi`, `Lerp`; MIT, Mono.Xna)
- Reseed points: `V/Networking/GameServer.cs` (`StartGame`),
  `C/Networking/GameClient.cs` (`StartGame`), `S/Map/Map/Map.cs` (constructors,
  `LoadState`), `C/Map/Map/Map.cs` (editor), `S/Map/Levels/Level.cs` (`Generate`,
  `ResetRandomSeed`, `RandomHash`, equality check values),
  `S/Map/Levels/LevelData.cs` (constructors, `CreateRandom`),
  `S/Map/Levels/LevelGenerationParams.cs` (`GetRandom`),
  `S/Map/Levels/LevelObjects/LevelObjectManager.cs` (`PlaceNestObjects`),
  `S/Map/Outposts/OutpostGenerator.cs` (`SpawnNPCs`), `S/GameSession/AutoItemPlacer.cs`
  (`SpawnItems`), `C/Screens/MainMenuScreen/MainMenuScreen.cs` (`QuickStart`)
- Dedicated generators: `S/Events/EventManager.cs` (`StartRound`),
  `S/Events/EventActions/MissionAction.cs`, `S/Events/Missions/Mission.cs`,
  `S/Events/Missions/AutomaticMission.cs`, `S/Events/Missions/SalvageMission.cs`,
  `S/Events/Missions/SubmarineEncounterMission.cs`, `S/GameSession/GameSession.cs`,
  `S/GameSession/GameModes/CampaignMode.cs`, `S/Characters/Character.cs`,
  `S/Characters/NPCPersonalityTrait.cs`, `S/Characters/AI/EnemyAIController.cs`,
  `S/Items/Components/Projectile.cs` (spread pool), `S/StatusEffects/StatusEffect.cs`
  (initial interval), `S/Items/Item.cs` (body density), `S/Map/MapEntity.cs` (hidden
  containers), `S/CircuitBox/CircuitBoxCursor.cs`, `C/Items/Components/Growable.cs`,
  `C/Screens/NetLobbyScreen.cs`, `V/Screens/NetLobbyScreen.cs`,
  `S/Map/Map/LocationType.cs`, `S/Map/Map/Location.cs`, `H/Economy/ResourceManager.cs`,
  `H/Events/EnableDescendantsSpreadingAction.cs`
- Build: `Barotrauma/BarotraumaClient/LinuxClient.csproj`,
  `Barotrauma/BarotraumaServer/LinuxServer.csproj` (`net8.0`, no overflow checking, so
  all integer arithmetic wraps)
- .NET 8 runtime (MIT, `dotnet/runtime` tag `v8.0.0`):
  `src/libraries/System.Private.CoreLib/src/System/Random.cs`,
  `Random.Net5CompatImpl.cs`, `Random.Xoshiro256StarStarImpl.cs`;
  `src/libraries/System.Linq/src/System/Linq/Sum.cs` (float sums, §3.5)

## 1. Overview

| Generator | Algorithm | Seeded with | Deterministic |
|---|---|---|---|
| `Rand` unsynced stream | .NET `Random`; unseeded = xoshiro256** (§5.1) | process randomness; `SetLocalRandom(n)` makes it §5 | no (except after `SetLocalRandom`) |
| `Rand` server-and-client stream | game Mersenne Twister (§2) | §6 | yes, after each reseed |
| `Rand` client-only stream [client] | game Mersenne Twister (§2) | same seed as server-and-client, at the same time | yes, after each reseed |
| Dedicated `MTRandom` instances | game Mersenne Twister (§2) | string hashes, entity ids, constants (§6.2) | yes |
| Per-entity `System.Random` instances | .NET seeded legacy generator (§5) | entity ids, string hashes (§6.3) | yes |

All integer arithmetic below is 32-bit and **wraps** on overflow unless stated otherwise
(the game is built without overflow checks). "int" = signed 32-bit, "uint" = unsigned
32-bit, "double" = IEEE binary64, "float" = IEEE binary32.

## 2. The game's Mersenne Twister (`MTRandom`)

### 2.1 State and seeding

- State: 624 words of 32 bits plus an index. Parameters are the standard MT19937 ones:
  N = 624, M = 397, matrix constant `0x9908B0DF`, upper mask `0x80000000`, lower mask
  `0x7FFFFFFF`.
- **Seeding from an int** `s`: the 32-bit seed value is `|s|` (absolute value), then the
  state is filled exactly like standard `init_genrand`: word 0 = seed; word i (1..623) =
  `1812433253 × (w[i-1] XOR (w[i-1] >> 30)) + i`, reduced mod 2^32. The product is
  computed in 64 bits and truncated, which gives the same result as the standard
  32-bit wrapping form.
- Consequences of the absolute value:
  - `s` and `-s` produce the **same** sequence.
  - `s = int.MinValue` (−2147483648): taking the absolute value throws an overflow
    exception in .NET, so constructing the generator (and therefore `SetSyncedSeed`)
    **fails**. A string whose hash (§4) is exactly −2^31 crashes the code path that seeds
    from it (probability 2^-32 per string). Abyssal must not panic: report an error at
    the same point (and abort that generation step), matching the original's failure.
    Derived; UNVERIFIED how each caller reacts to the exception.
- **Unseeded constructor**: seeds with the process tick count (milliseconds since boot,
  reinterpreted as uint, no absolute value). Used only for the initial stream instances
  before any reseed and as a fallback in `MissionAction` (§6.2). Not reproducible; Abyssal
  may use any seed there.
- No other seed types exist (no array seeding, no `init_by_array`). The only seed
  inputs are ints.
- The index starts "past the end", so the very first draw regenerates the whole state
  block. An implementation may regenerate eagerly at seeding or lazily at the first
  draw: outputs are identical.

### 2.2 State regeneration

Identical to standard MT19937 (`genrand_int32`'s block refill): for k = 0..623,
`y = (w[k] AND upper) OR (w[(k+1) mod 624] AND lower)`;
`w[k] = w[(k+397) mod 624] XOR (y >> 1) XOR (matrix constant if y is odd, else 0)`,
using the already-updated words for indices that were rewritten earlier in the same pass
(exactly as the reference algorithm). The original's loop is split into three parts and
indexed differently, but the result is the same word for word (checked by hand against
the standard algorithm).

### 2.3 Tempering (raw output)

Identical to standard MT19937. Take the next state word `y`, then:
`y ^= y >> 11`; `y ^= (y << 7) AND 0x9D2C5680`; `y ^= (y << 15) AND 0xEFC60000`;
`y ^= y >> 18`. Call this one **raw draw** `u` (uint). So the raw uint stream of the game
generator for seed `|s|` equals the standard `genrand_int32` stream after
`init_genrand(|s|)`.

### 2.4 Output mapping

Every public result is built from raw draws as follows. "Masked draw" = `u AND
0x7FFFFFFF` (keeps the **low** 31 bits, drops the top bit).

| Member | Raw draws | Result |
|---|---|---|
| inclusive 31-bit int (`NextInt32`) | 1 | masked draw, range [0, 2^31 − 1] inclusive |
| `Next()` | 1, rarely 2 | masked draw; if it equals `0x7FFFFFFF`, return a second masked draw instead, **without** checking it again (so 2^31 − 1 is still possible, probability 2^-62) |
| `NextDouble()` | 1 | masked draw × 2^-31 (as double; exact). Range [0, 1 − 2^-31] |
| `Next(max)` | 1 | `NextDouble() × max` computed in double, then converted to int by truncation toward zero |
| `Next(min, max)` | 1 | `range = max − min` (int, wrapping), then `min + Next(range)` (int, wrapping) |

Edge cases (all derived):

- `Next(max)` with `max = 0` returns 0 but **still consumes a draw**. With `max < 0` it
  returns values in (max, 0] (truncation toward zero), no exception. Example: `Next(-100)`
  gives −83 for an underlying double of 0.83…
- `Next(min, max)` never throws. `max = min` → `min` (one draw consumed). `max < min` →
  results in (max, min], i.e. counted downward from `min`: `Next(5, 2)` yields 5, 4 or 3.
  If `max − min` overflows (e.g. `Next(int.MinValue, int.MaxValue)`: range wraps to −1),
  the wrapped range is used as is (that example always returns `int.MinValue`).
- `Next(max)` with `max = int.MaxValue`: largest result 2^31 − 2.
- `Next()` is used directly with a modulo (`Next() % count`) for location names, name
  formats, location types and biomes; `count` must be positive there, and the modulo is
  of a non-negative int.
- Because `NextDouble` has only 31 bits of resolution, `Next(max)` for large `max` cannot
  produce every value; reproduce the formula, not a "better" one.

### 2.5 Members the generator does not provide

The generator derives from .NET `Random` but overrides only `Next()`, `Next(int)`,
`Next(int, int)`, `NextDouble()` and both `NextBytes` overloads (which throw "not
implemented"). Everything else falls back to the .NET base class, which for a derived
type keeps a **separate** legacy generator (§5) seeded from the process-wide shared
random source, so:

- `NextSingle()` and the protected `Sample()` on an `MTRandom` return
  **non-reproducible** values and do **not** advance the Mersenne-Twister state
  (`NextSingle` goes through `Sample`, which is not overridden).
- `NextInt64(...)` builds its 64 bits from three calls of the overridden `Next(max)`
  (§5.4 describes the construction), so it does draw from the Mersenne Twister and is
  reproducible; it is unused.
- `NextBytes` throws.
- The reference source never calls any of these on an `MTRandom` (searched). Abyssal's
  generator must not offer them, or must mark them as non-parity.

### 2.6 Comparison with standard MT19937

| Aspect | Standard (Matsumoto–Nishimura reference) | Game generator |
|---|---|---|
| State, refill, tempering | MT19937 | identical |
| `init_genrand(s)` | seed used as uint | identical, but seed = `|s|` of an int; `int.MinValue` throws |
| `init_by_array` | available | not present |
| Default seed when unseeded | 5489 | tick count |
| `genrand_int32` | raw draw | identical (internal only) |
| `genrand_int31` | `u >> 1` (top 31 bits) | **differs**: game uses `u AND 0x7FFFFFFF` (low 31 bits) |
| `genrand_real1/2/3` | `u × 1/(2^32−1)`, `u × 2^-32`, `(u+0.5) × 2^-32` | **differs**: `NextDouble` = `(u AND 0x7FFFFFFF) × 2^-31` |
| `genrand_res53` | two draws, 53-bit | **not used**: the game's doubles have 31-bit resolution, one draw |

Equivalently, `NextDouble` = `((u << 1) mod 2^32) × 2^-32`: the top bit is thrown away,
the low bit is kept.

## 3. The `Rand` helper

### 3.1 Streams

- **Unsynced**: one process-wide .NET `Random`. Created unseeded, which in .NET 8 means
  the xoshiro256** implementation with a random seed (§5.1). `SetLocalRandom(seed)`
  replaces it with a new **seeded** .NET `Random`, i.e. the legacy algorithm of §5.
  Only the client's fixed-seed quick start (`QuickStart` with `fixedSeed`, a developer
  feature) calls it, with seed 1.
- **Server-and-client**: one `MTRandom`. Initially unseeded (§2.1).
- **Client-only** [client builds only]: a second `MTRandom`. The server build has no such
  stream.
- `SetSyncedSeed(seed)` replaces the server-and-client generator with a new `MTRandom(seed)`
  and, on clients, also replaces the client-only generator with another, independent
  `MTRandom(seed)`. Right after a reseed both client streams therefore produce the same
  sequence; they then drift apart as each is drawn from separately.
- Replacement creates **new instances**: code that obtained a generator through
  `GetRNG` before a reseed and keeps using that reference continues the old sequence.
  Abyssal must model "a stream" as a replaceable generator, and a captured handle as a
  handle to the old generator.
- `GetRNG(sync)` returns the current generator of the stream (after the thread check).

### 3.2 Thread check

While the client loads a campaign it records the loading thread id; until it clears it
again, any server-and-client access from another thread is reported (debug builds throw,
release builds log an error with a stack trace). The draw itself still happens. Only the
server-and-client stream is checked. Abyssal: synced draws happen only on the simulation
thread (AGENTS.md §4), so this check has no counterpart beyond a debug assertion.


Abyssal (ADR 0021): synced draws happen only on the thread that owns the game session
(the live simulation, or a round-build job that holds the session while it builds);
the streams move with the session, so the draw order does not depend on thread timing.
### 3.3 Scalar helpers

`sync` defaults to Unsynced in every helper. `G` = the stream's current generator.
For the MT streams, "1 draw" means one raw draw of §2 (except `Next()` as noted there);
for .NET generators, one call of the generator's sample function.

| Helper | Draws | Formula and bounds |
|---|---|---|
| `Range(float a, float b)` | 1 | `(float)(G.NextDouble() × ((double)b − (double)a) + (double)a)`: all arithmetic in **double**, one rounding to float at the end. Nominally [a, b), but the final rounding can return exactly `b` (see below) |
| `Range(double a, double b)` | 1 | `G.NextDouble() × (b − a) + a` in double |
| `Range(int a, int b)` | 1 | `G.Next(b − a) + a` (int, wrapping). On MT streams: `(int)(NextDouble() × (b − a)) + a`; [a, b) for a < b; `b ≤ a` follows §2.4 (no exception). On the unsynced .NET stream a negative `b − a` throws (argument out of range) |
| `Int(max)` | 1 | `G.Next(max)`; MT: §2.4; .NET: throws for negative `max` |
| `Value()` | 1 | `Range(0f, 1f)` = `(float)NextDouble()` |
| `Vector(float length)` | 1 | angle = `Range(0f, TwoPi)` with `TwoPi` the float constant `(float)(2π)` = 6.2831855f (bits `0x40C90FDB`); result = (cos(angle), sin(angle)) × length, using **single-precision** cosine and sine of the float angle |
| `Vector(double length)` | 1 | angle = `Range(0.0, τ)` in double (τ = 2π as double); result = (cos(angle) × length, sin(angle) × length) in double |
| `Color(randomAlpha)` | 3 or 4 | `Value()` for red, green, blue, then alpha if requested, drawn in that order (left-to-right argument evaluation) |

Float rounding at the top end: `(float)d` rounds to nearest-even. For the MT streams the
largest double is 1 − 2^-31, and every `NextDouble` result ≥ 1 − 2^-25 (raw masked value
≥ 2^31 − 64, i.e. 64 of the 2^31 values) rounds to **1.0f**. So `Value()` and
`Range(0f, 1f)` return exactly 1.0 with probability 2^-25, and `Range(a, b)` can return
`b`. Reproduce the double computation and single rounding; do not compute in float.

### 3.4 Collection helpers

- **`Randomize(source, sync)`**: draws one `Value(sync)` per element, in source order,
  all before sorting, and returns the elements stably sorted by that float key ascending
  (ties keep source order).
- **`Shuffle(list, sync or generator)`**: Fisher–Yates from the end: for n from
  `count − 1` down to 1, `k = G.Next(n + 1)`, swap elements `k` and `n` (also when equal).
  `count − 1` draws; none for 0 or 1 elements. Note this is not .NET's own
  `Random.Shuffle` (which goes forward with `Next(i, n)`); only the game's version is used.
- **`GetRandom(list, sync)`** (indexable lists): empty → no draw, returns nothing;
  otherwise index = `Range(0, count, sync)` (1 draw).
- **`GetRandom(list, generator)`**: empty → no draw; otherwise index =
  `generator.Next(0, count)` (1 draw). On an MT generator that equals `Next(count)`; on a
  seeded .NET generator it is §5.4's `Next(min, max)` small-range path, also
  `(int)(Sample() × count)`.
- **`GetRandom` with a predicate**: filters first (keeping order), then as above on the
  filtered array.
- **`GetRandom` on prefab collections** (any enumerable of prefabs with a numeric id):
  first sorts the prefabs stably by their 32-bit numeric id (`xml-reading.md` §4.8)
  ascending, then as above. This makes the pick independent of dictionary order, but it
  **depends on the numeric ids**, including their load-order collision fix.
- **`GetRandomUnsynced`**: as `GetRandom` on the unsynced stream, without sorting.
- **`SelectWeightedRandom` / `GetRandomByWeight`**: §3.5.
- **`GetRandomLine(file, sync = server-and-client)`**: index = `Range(0, lineCount,
  sync)`; no draw when the file is empty or unreadable.
- **`RandomSeed(length)`**: a string of `length` characters, each picked with
  `Int(62)` on the **unsynced** stream from `A–Z`, `a–z`, `0–9` in that order.

### 3.5 Weighted selection

Inputs: a list of objects and a list of float weights (or a weight function).

1. If the objects are prefabs with numeric ids, sort them stably by id ascending first;
   then evaluate the weight function once per object in that order.
2. No objects → return nothing, **no draw**. Object and weight counts differ → log an
   error, return the first object, no draw.
3. `total` = sum of all weights, accumulated **in double** in list order and rounded to
   float once at the end (that is how .NET 8 sums floats).
4. `r = (float)(G.NextDouble() × total)` (multiplication in double; 1 draw).
5. Walk the list in order. Remember the last object with a weight > 0 seen so far. If
   `r ≤ weight[i]` (float comparison) return object i; else `r = r − weight[i]` in
   **float**.
6. If the walk ends without a pick (rounding), return the last object with a positive
   weight seen (nothing if none).

Consequences: zero-weight objects can be returned when `r` is exactly 0 and they come
first (`0 ≤ 0`); negative weights are not rejected and just shift the walk.

## 4. Seeds from strings

### 4.1 `StringToInt` (the only string-to-seed hash)

The game never uses .NET's `string.GetHashCode` for seeds (it is randomised per process in
.NET Core). Every string seed goes through one deterministic function, a variant of the
old 32-bit .NET Framework string hash (two interleaved djb2-style accumulators):

1. Treat the string as its sequence of **UTF-16 code units** (characters outside the
   BMP contribute two units, their surrogates). Each unit is used as its unsigned 16-bit
   value.
2. `h1 = h2 = (5381 << 16) + 5381` = 352 654 597.
3. For i = 0, 2, 4, … while i < length:
   `h1 = (h1 × 33) XOR unit[i]` (written as `(h1 << 5) + h1`, wrapping int);
   if i is the last index, stop; otherwise `h2 = (h2 × 33) XOR unit[i + 1]`.
4. Result = `h1 + h2 × 1566083941` (wrapping int).

All operations are on signed 32-bit ints with wrapping; shifts are on the 32-bit pattern.
The empty string yields `h1 + h2 × 1566083941` with both at their start value
(757 602 046, §9.3). Null strings are never hashed by the callers in §6 (they would throw).

### 4.2 Derived forms

- **`IdentifierToInt(id)`**: `StringToInt` of the identifier's text converted with
  invariant lowercase. The game runs in globalization-invariant mode; for ASCII this is
  plain A–Z → a–z. Non-ASCII case mapping in .NET 8 invariant mode: UNVERIFIED (believed
  to be full Unicode simple case mapping since .NET 8; check with the probe, §9.4).
  Identifiers in practice are ASCII.
- **Seed strings built by concatenation**: several callers hash a string built from
  parts (§6.2). Integers are formatted in invariant culture (decimal digits, leading
  `-` for negatives, no grouping). Floats inside such strings (Home & Harbor resource
  seeds: map position X and Y) use .NET Core 3.0+ shortest round-trip formatting with `.`
  as decimal separator. UNVERIFIED for special values; check with the probe.
- **Integer adjustments** after hashing (ruin index, XOR with event history, sums of
  hashes, `+ 0x4321`) wrap as 32-bit ints.

### 4.3 Other hashes (not seeds)

The MD5-based 32-bit hash in `L/Utils/ToolBoxCore.cs` (`xml-reading.md` §4.8) gives prefab
numeric ids. It matters for randomness only indirectly, as the sort key of §3.4/§3.5.

## 5. Seeded .NET `System.Random` (.NET 8)

From the MIT-licensed .NET 8 runtime (tag `v8.0.0`), described in our own words.

### 5.1 Which implementation a `Random` uses

- `new Random()` on the base class: xoshiro256** with a random seed. Only the unsynced
  stream uses this; its values never need to be reproduced.
- `new Random(seed)` on the base class: the **legacy seeded generator** ("Net5 compat
  seed" implementation) below. Used by `SetLocalRandom` and the per-entity generators
  (§6.3).
- A derived class (such as `MTRandom`) gets a compatibility wrapper that routes calls to
  the derived overrides and, for the members not overridden, to a hidden legacy generator
  seeded from the process-wide shared random source (§2.5).

### 5.2 Legacy generator: seeding

A modified Knuth subtractive generator. State: an int array `a[0..55]` (index 0 unused),
and two indices `inext`, `inextp`. All arithmetic is wrapping 32-bit int (it matters:
for seeds with |seed| > 161 803 398 the first state entry is negative and a later
subtraction can wrap). `MAX` = 2 147 483 647 (`int.MaxValue`).

1. `sub` = `MAX` if seed = `int.MinValue`, else |seed|. (So seed −2^31 behaves like
   2^31 − 1 and does not throw; `s` and `−s` are the same.)
2. `mj = 161803398 − sub`; `a[55] = mj`; `mk = 1`; `ii = 0`.
3. For i = 1..54: `ii = (ii + 21) mod 55` (as "add 21, subtract 55 if ≥ 55");
   `a[ii] = mk`; `mk = mj − mk`, and if `mk < 0` add `MAX`; then `mj = a[ii]`.
4. Four passes (k = 1..4), each for i = 1..55: `n = i + 30`, minus 55 if n ≥ 55;
   `a[i] = a[i] − a[1 + n]`, and if the result is < 0 add `MAX`.
5. `inext = 0`, `inextp = 21`.

### 5.3 Legacy generator: one internal sample

1. Advance both indices by one, each wrapping from 56 to 1.
2. `r = a[inext] − a[inextp]` (wrapping); if `r = MAX` then `r = MAX − 1`; if `r < 0`
   then `r = r + MAX`.
3. Store `a[inext] = r`; return `r`, in [0, MAX − 1].

### 5.4 Legacy generator: public results

`Sample()` = internal sample × (1.0 / MAX) in double: range [0, 1), never 1.

| Member | Samples | Result |
|---|---|---|
| `Next()` | 1 | the internal sample itself, [0, 2^31 − 2] |
| `Next(max)` | 1 | `(int)(Sample() × max)` (truncation); `max < 0` throws |
| `Next(min, max)` | 1 or 2 | `min > max` throws. `range = (long)max − min` (64-bit, no wrap). If `range ≤ MAX`: `(int)(Sample() × range) + min`. Otherwise the **large-range path**: take sample `x`; take a second sample `y`; if `y` is even, negate `x`; `d = (x + (MAX − 1)) / (2 × MAX − 1)` in double (denominator 4 294 967 293); result = `(int)((long)(d × range) + min)` |
| `NextDouble()` | 1 | `Sample()` |
| `NextSingle()` | 1+ | `(float)Sample()`, repeated while the rounded float equals 1.0f (rejection); each try consumes one sample |
| `NextInt64(...)` | 3 per 64-bit block | not used by the game; builds 64 bits from `Next(2^22)`, `Next(2^22)`, `Next(2^20)` (bits 0–21, 22–43, 44–63) and rejects out-of-range values. Abyssal need not implement it |
| `NextBytes` | 1 per byte | low byte of each internal sample; not used by the game with seeded instances |

Note that `Next(0, n)` and `Next(n)` are the same formula for n ≥ 0, so the game's
`GetRandom(list, generator)` with a .NET generator equals `Next(count)`.

Test values (§9.2) agree with widely quoted outputs of `new Random(0).Next()` =
1 559 595 546, `new Random(1).Next()` = 534 011 718, `new Random(42).Next()` =
1 434 747 710 and `new Random(0).NextDouble()` = 0.7262432699679598; still UNVERIFIED
here until the probe prints them.

## 6. Where generators are seeded

### 6.1 Reseeds of the synced streams (`SetSyncedSeed`)

`SH(x)` = `StringToInt(x)` (§4.1). Each reseed replaces both MT streams on clients
(§3.1). Usage of the streams between these points: `game-loop.md` §8.1–8.2.

| Where | Seed | Notes |
|---|---|---|
| Server, start of a round (`GameServer.StartGame`) | current local time's millisecond field (0–999) | sent to clients in the start message |
| Client, start of a round (`GameClient.StartGame`) | the round seed from the server's start message | |
| New campaign map (`Map` from a seed) | `SH(map seed)` | before map generation |
| Campaign map loaded from a save | `SH(map seed)` (attribute `seed`, default `"a"`) | before reading the map |
| Map state load, saves older than 1.0 without factions | `SH(map seed)` | before assigning factions |
| Map editor "Generate" button [client, debug UI] | `SH(map seed)` | |
| `LevelData.CreateRandom(seed)` | `SH(seed)` | if `seed` is empty it first becomes the decimal text of `Range(0, int.MaxValue, server-and-client)`, drawn **before** the reseed |
| `LevelGenerationParams.GetRandom(seed, …)` | `SH(seed)` | picks the generation parameters |
| Level generation, every `ResetRandomSeed` | `SH(level seed)` (cached per seed string) | at: start of `Generate`; start of every `GenerateSeaFloorPositions`, `GenerateCaves` (each call), `GenerateVoronoiSites` (each call, including retries), `GenerateAbyssGeometry`; before the main path cells; after creating holes; before ice spires; start of `CreateOutposts`, `CreateWrecks`, `CreateBeaconStation`; before placing level objects; start of `GenerateItems` |
| Level generation, ruins | `SH(level seed) + i` (wrapping) for ruin index i | before generating each ruin |
| `LevelObjectManager.PlaceNestObjects` | `SH(level seed)` | |
| `OutpostGenerator.SpawnNPCs` | `SH(loaded level seed)` if a level is loaded; then `SH(character name)` before spawning each selected NPC | |
| `AutoItemPlacer.SpawnItems`, outpost level, start outpost supplies not yet spawned | `SH(start outpost submarine name)` | the name is the start location's display name in the active language (`initial-supplies.md` §4 step 5) |
| Client quick start with fixed seed (developer) | 1 (and `SetLocalRandom(1)`) | |

Level generation also draws one synced **equality check value** per stage
(`Int(int.MaxValue)` on the server-and-client stream, i.e. `(int)(NextDouble() ×
2147483647)`) at defined stages; the server sends them to clients, which compare them to
detect desynchronised generation. These draws are part of the stream and must be
reproduced; they are also the best parity oracle (§9.5).

### 6.2 Dedicated `MTRandom` instances

| User | Seed |
|---|---|
| Event manager, round start | `SH(level seed)` XOR `IdentifierToInt(e)` for every identifier `e` in the level's event history, in order |
| `MissionAction` (with a parent event) | parent event's seed + `SH(event prefab identifier)` + number of actions in the event (wrapping); without a parent event: unseeded (§2.1) |
| `Mission` location loading (`LoadRandom`) | `SH(seed)` |
| `Mission` (instance, line ~491) | `SH(text)`, where the text is the loaded level's seed if a level is loaded, otherwise `"0"` followed by the mission identifier (operator precedence in the original: the prefix applies only to the fallback) |
| `Mission` with level data, `SubmarineEncounterMission`, `CampaignMode` (several), `GameSession.CreateDummyLocations` | `SH(level data seed)` |
| `GameSession.StartRound` (dummy locations), `GameSession.CreateDummyLocations(seed)` | `SH(level seed)` / `SH(seed)` |
| `AutomaticMission` | `SH(level seed text + decimal text of the campaign's total passed levels)` |
| `SalvageMission` | `SH(text)`: the first location's level seed if it has level data; otherwise the first location's name identifier followed by the second location's level seed (empty text if the second location has no level data). Because of operator precedence in the original, the second location's name identifier is never used |
| Map biome assignment for old saves | `SH(map seed)` |
| Character construction | `SH(character seed string)` |
| `NPCPersonalityTrait.GetRandom` | `SH(seed)` (traits sorted by numeric id, weighted pick §3.5) |
| `EnemyAIController` AI element choice | `SH(seed)` |
| Net lobby background (client) and the server's matching dummy call | `SH(level seed)` |
| Hidden container conversion during sub loading | `SH(submarine name)` (`submarine-format.md`) |
| Projectile spread pool (static, once per process) | 0: 256 floats, each `(float)NextDouble() − 0.5f` (subtraction in float) |
| Status effect randomised initial interval | the entity id (16-bit, non-negative): timer = `(float)(NextDouble() × interval)` |
| Home & Harbor resources | `SH(location name identifier + "X,Y")` with the map position's float coordinates (§4.2) |
| Home & Harbor descendant spreading | `SH(map seed, or "" if none) + 0x4321` (wrapping) |

### 6.3 Seeded `System.Random` instances (§5)

| User | Seed |
|---|---|
| Item body density, when `mindensity < maxdensity` | the item's entity id: density = `Lerp(min, max, (float)NextDouble())`, with `Lerp(a, b, t) = a + (b − a) × t` in float |
| Circuit box cursor colour | `SH(name)`: hue = `NextSingle() × 360` (float) |
| Growable vine editor [client, debug tool] | the seed typed into the tool (two identical instances) |
| Unsynced stream after `SetLocalRandom(n)` | n |

## 7. Floating-point rules

- Keep the precision of each step: double where the original uses `NextDouble`
  arithmetic, float where it casts or uses float operands. Each `(float)` cast is one
  round-to-nearest-even.
- .NET 8 on x64 and arm64 performs float operations in true single precision and does
  not fuse multiply-add on its own; Rust's default (no contraction) matches.
- `Vector(float)` uses single-precision sine and cosine (`MathF`), which call the
  platform C runtime's `sinf`/`cosf`. Results can differ between platforms in the last
  bit; the original server and clients would disagree in the same way. Abyssal should
  use a correctly rounded or glibc-equal implementation and record the choice.
  UNVERIFIED whether any synced generation step feeds `Vector` results into something
  discrete (a comparison or a cast) where a last-bit difference changes the outcome.
- Double-to-int conversion truncates toward zero; every conversion in this spec is in
  range.

## 8. What Abyssal must reproduce exactly vs. may change

- **Exactly**: the MT generator (§2) including `Next()`'s retry, the low-31-bit mapping
  and the absolute-value seeding; every helper's draw count and formula (§3);
  `StringToInt` (§4); the legacy seeded .NET generator (§5) for the users in §6.3; all
  reseed points and seeds (§6); float/double rounding (§7).
- **May change**: the unsynced stream's algorithm and seed; the unseeded MT seed;
  the thread check (§3.2) as long as synced draws stay on the simulation thread.
- **Unsynced draw order**: specs still state the order of unsynced draws inside a system
  (e.g. submarine depth damage and ice particles, `physics.md` §6.8.5, §6.8.7) and which
  draws exist only in the client build (there they are skipped on a dedicated server).
  Keep that order and the draw count: the values are not a parity target (the original's
  unsynced stream is randomly seeded, §3.1), but Abyssal's seeded tests and the result
  distributions (e.g. a timer redrawn before or after a pass) depend on it.
- **Must not**: offer `NextSingle` on MT generators as if it were reproducible (§2.5); "fix"
  `Next(min, max)` for `max < min`; replace the 31-bit doubles with 53-bit ones.

## 9. Test plan

### 9.1 MT vectors

Standard MT19937 values (published; `std::mt19937` and the reference implementation):

- `init_genrand(5489)`: first raw draws 3499211612, 581869302, 3890346734, 3586334585,
  545404204; the 10 000th raw draw is 4123659995 (the value the C++ standard requires).
- `init_genrand(1)`: first raw draw 1791095845.
- `init_genrand(0)`: first raw draw 2357136044.

Game-generator values derived from those by the rules of §2.4 (computed with a throwaway
model of this spec; UNVERIFIED against the game):

- `MTRandom(0)`: raw 2357136044, 2546248239, 3071714933, 3626093760, 2588848963 →
  `Next()` 209652396, 398764591, 924231285, 1478610112, 441365315 →
  `NextDouble()` 0.09762700460851192, 0.18568923277780414, 0.43037872994318604,
  0.6885314881801605, 0.20552674075588584.
- Projectile spread pool (seed 0), first five floats: −0.40237298607826233,
  −0.31431078910827637, −0.0696212649345398, 0.1885315179824829, −0.294473260641098.
- `MTRandom(5489)` `NextDouble()`: 0.6294473838061094, 0.2709540082141757,
  0.8115838682278991.
- `MTRandom(1)` `Next(100)` ×10: 83, 99, 44, 86, 0, 25, 60, 99, 29, 47.
  Same seed `Next(-100)` ×5: −83, −99, −44, −86, 0. Same seed `Next(5, 2)` ×5: 3, 3, 4,
  3, 5.
- `MTRandom(42)` `Next(10, 20)` ×10: 17, 15, 19, 13, 14, 15, 11, 11, 13, 18.
- `MTRandom(123)` `Range(0f, 1f)` ×5: 0.39293837547302246, 0.4259106516838074,
  0.5722786784172058, 0.8569418787956238, 0.4537028968334198.
- `MTRandom(-1)` equals `MTRandom(1)`; `MTRandom(int.MinValue)` is an error.
- Unit tests for edge cases: a state forced so that the masked draw is `0x7FFFFFFF` →
  `Next()` consumes two draws; `NextDouble` near the top → `Value()` returns 1.0f;
  `Next(0)` consumes a draw.

### 9.2 .NET legacy generator vectors

Computed with a model of §5 (UNVERIFIED until the probe confirms; the first values of
seeds 0, 1 and 42 match widely quoted outputs):

- `Random(0).Next()` ×5: 1559595546, 1755192844, 1649316166, 1198642031, 442452829.
- `Random(1).Next()` ×5: 534011718, 237820880, 1002897798, 1657007234, 1412011072
  (`Random(-1)` identical).
- `Random(42).Next()` ×5: 1434747710, 302596119, 269548474, 1122627734, 361709742.
- `Random(int.MaxValue)` and `Random(int.MinValue)` ×5: 1559595546, 1755192844,
  1649316172, 1198642031, 442452829 (differs from seed 0 in the third value).
- `Random(12345).Next()` ×5: 143337951, 150666398, 1663795458, 1097663221, 1712597933.
- `Random(200000000).Next()` ×5 (exercises the negative `a[55]` and wrapping):
  1211330785, 720131416, 1854436260, 1450088889, 341714073.
- `Random(0).NextDouble()` ×3: 0.7262432699679598, 0.8173253595909687,
  0.7680226893946634.
- `Random(1).Next(100)` ×10: 24, 11, 46, 77, 65, 43, 35, 94, 10, 64.
- `Random(1).Next(10, 20)` ×10: 12, 11, 14, 17, 16, 14, 13, 19, 11, 16.
- `Random(1).Next(int.MinValue, int.MaxValue)` ×5 (large-range path, two samples each):
  −534011720, −1002897800, 1412011071, 760389091, 217468052.
- `Random(1).NextSingle()` ×3: 0.2486685812473297, 0.11074397712945938,
  0.4670106768608093.
- First `(float)NextDouble()` for item ids 1, 2, 100, 1000: 0.2486685812473297,
  0.7710939049720764, 0.968774676322937, 0.15155746042728424.

### 9.3 `StringToInt` vectors

Computed with a model of §4.1 (UNVERIFIED until the probe confirms):

| Input | Result |
|---|---|
| `""` | 757602046 |
| `"a"` | −842352707 |
| `"0"` | −842352754 |
| `"ab"` | 938310215 |
| `"abc"` | −320589142 |
| `"Hello"` | 60463434 |
| `"12345"` | −7409503 |
| `"AbCd1234"` | −876969026 |
| `"testseed"` | −391484675 |
| `"1537834231"` | −1190856661 |
| `"Ölmeyen"` (non-ASCII, one UTF-16 unit each) | −1131632650 |

Add a case with a non-BMP character (surrogate pair) once the probe can confirm it.

### 9.4 Probe (needs a .NET 8 runtime; none is installed on the development machine yet)

`tools/parity-probe` (planned, `ARCHITECTURE.md`) or a tiny standalone C# program:

1. Load the shipped `Barotrauma.dll` (or, for §5, use plain .NET 8) and print: the MT
   sequences of §9.1 through the game's `MTRandom` (reflection, no source copied);
   `Rand.Range`/`Int`/`Value` after `SetSyncedSeed(n)`; `ToolBox.StringToInt` and
   `IdentifierToInt` for the inputs of §9.3 plus non-ASCII and surrogate cases;
   `new Random(seed)` outputs of §9.2.
2. Store the output as JSON fixtures written by our tool (numbers only, no game data);
   Abyssal's tests compare against them (`crates/abyssal-parity`, `#[ignore]`).

### 9.5 Generation oracles (need the install)

- **Level equality check values**: generate levels for a set of seeds with the original
  (dedicated server with logging, or the probe) and record the per-stage values (§6.1);
  Abyssal's level generator must produce the same values. Any mismatch localises the
  first diverging stage.
- **Spread pool and status-effect intervals**: compare §6.2 values for a few entity ids.
- **Item density**: compare the body density of items with `mindensity`/`maxdensity`
  for a few entity ids.

## Open questions / UNVERIFIED

- All test vectors in §9.1 (game mapping), §9.2 and §9.3 come from a model of this spec,
  not from running the original. The standard MT19937 values are published. Confirm with
  the probe (§9.4); no .NET runtime is installed locally.
- `int.MinValue` seeds for `MTRandom` throw; how each caller handles the exception is not
  traced (§2.1).
- Invariant-mode lowercase of non-ASCII identifiers in .NET 8 (§4.2).
- Float formatting inside Home & Harbor seed strings (§4.2).
- Single-precision trig in `Vector(float)` on synced streams (§7): find whether any
  generation step depends on last-bit results.
- Whether the shipped 1.15.40.0 build differs from reference commit 0ff1b79 in
  `MTRandom`, `Rand`, `StringToInt` or any reseed point: compare via the probe and the
  equality check values.

## 10. Implementation status (Abyssal)

`crates/abyssal-core/src/random.rs`: `MtRandom` (§2, incl. the `|seed|` rule and the
`int.MinValue` error), `NetRandom` (§5, legacy seeded generator incl. the large-range
path and `NextSingle`), `string_to_int` / `identifier_to_int` (§4), the `Rand`
formulas `range_f32`, `range_i32`, `value`, `vector`, `shuffle`, `weighted_index`
(§3.3–§3.5) and `SyncedStreams` (§3.1). All vectors of §9.1–§9.3 pass as unit tests
(the game-mapping ones are still model values until the probe confirms them).
Not yet: `Randomize`, prefab-sorted `GetRandom`, `RandomSeed`, the reseed call
sites (§6, they come with the systems that use them), the .NET 8 probe.

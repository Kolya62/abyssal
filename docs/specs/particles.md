# Particles: prefabs, emitters, pool, update and drawing (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the client-only
particle system: the `Particles` content type (particle prefabs), particle emitters (as
data and as the emit algorithm), the fixed-size particle pool with its limit and priority
rules, the per-tick particle update (motion, gravity, drag, water vs air, size, colour,
animation, lifetime, collision with hulls and gaps), interpolation and the draw passes.
Who spawns particles is out of scope except as a hook list (§9); the particles that water
flowing through gaps emits are in `gap-particles.md`.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§15 says how).

Related: `game-loop.md` (§2 step 6 particle update, step 13 map entities),
`world-rendering.md` (§1 conventions and blend states, §1.4 interpolation, §3.2 pass order,
§4.5 light map), `hull-water.md` (§1 hidden coordinates, §2.5 surface, §4.3 hull lookups,
§4.1 gap state), `settings.md` (`particlelimit`), `random.md` (§3.1 unsynced stream, §3.3
helpers), `content-packages.md` (§5.2 overrides), `map-entity-prefabs.md` (§1.2 element
dispatch), `xml-reading.md` (§4 value parsing), `gui-layout.md` (§9.1 sprite element),
`gap-particles.md`, `wall-damage.md` (§6.7, §12 particle hooks).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `L/` = `Libraries/`.

## Sources

- `C/Particles/ParticlePrefab.cs` (prefab properties and defaults, legacy attributes,
  child elements, derived values, end-position estimate)
- `C/Particles/Particle.cs` (state, initialisation, update, collision, interpolation, draw)
- `C/Particles/ParticleManager.cs` (pool, limit, priority replacement, creation culling,
  removal, draw filter, blend and draw-order enums)
- `C/Particles/ParticleEmitter.cs` (emitter properties, emit algorithm, emitter prefab)
- `S/ContentManagement/ContentFile/ParticlesFile.cs` (content type, plural names, hash)
- `S/Screens/GameScreen.cs` (where the update runs)
- `C/Screens/GameScreen.cs` (transform update and the particle draw calls of the frame)
- `C/Map/Levels/LevelRenderer.cs` (background-order particles in the level background)
- `C/Map/Lights/LightManager.cs` (additive particles in the light map)
- `C/GameMain.cs`, `S/Screens/Screen.cs` (pool creation, clearing)
- `S/Map/Hull.cs` (`FindHull`, `Surface`, `ConnectedGaps`), `S/Map/Gap.cs` (`Open`,
  `IsHorizontal`, rects), `S/Map/MapEntity.cs` (`Rect`, `WorldRect`, `Position`)
- `S/Sprite/Sprite.cs`, `C/Sprite/Sprite.cs`, `S/Sprite/SpriteSheet.cs`,
  `C/Sprite/SpriteSheet.cs` (sprite attributes, sheet frames, draw call)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (property defaults,
  then attributes applied in document order)
- `S/Map/Entity.cs`, `S/Map/MapEntity.cs`, `S/Map/Hull.cs` `Remove` (what a removed hull
  keeps), `S/Map/Gap.cs` `UpdateHulls`/`FindHulls` (re-link after a hull removal)
- `S/Timing.cs` (interpolation), `L/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs`
  (`SmoothStep`, `ExpandRect`, `VectorToAngle`, `IsValid`)
- `L/XNATypes/Color.cs` (MIT; colour lerp, colour × float, byte conversion)
- Install data: `Content/Particles/ParticlePrefabs.xml` (152 prefabs; values quoted in §2.7
  are numbers only), `Content/ContentPackages/Vanilla.xml` (`<Particles>` entry)

## 1. Units, coordinates, arithmetic

- Positions, sizes of rects and velocities are **display units** (px at zoom 1) and px/s.
  **World Y points up** (`world-rendering.md` §1.1).
- A particle position is in **world** coordinates when the particle has no current hull
  ("outside"), and in the submarine's **hidden ("local")** coordinates when its current
  hull belongs to a submarine (world = local + submarine `Position`, `hull-water.md` §1).
  A current hull without a submarine keeps world coordinates.
- Angles in prefabs and emitters are **degrees** in data and radians at run time.
  Rotation of a drawn particle is in **screen** space (Y down, positive = clockwise on
  screen).
- `VelocityChange*` attributes are in **sim units/s²** (m/s²) and are multiplied by 100 at
  load (display units/s²). Every other quantity is used as given.
- Arithmetic is 32-bit float. Colours are 4 bytes; byte conversions truncate and clamp to
  0..255 (`xml-reading.md` §4.5, `L/XNATypes/Color.cs`).
- dt: the particle update always receives the world tick step, 1/60 s (§6, §11).

### 1.1 Constants

| Name | Value | Where | Meaning |
|---|---|---|---|
| Creation culling margin | 500 px | ParticleManager | view rect grown by this on every side (§4.4) |
| Minimum accepted limit | 4 | ParticleManager | smaller limit values are ignored (§4.1) |
| Sim → display | × 100 | ParticlePrefab | applied to `VelocityChange`, `VelocityChangeWater` |
| Drag factor | 0.01 | Particle | `drag = speed² × coefficient × 0.01 × dt` (§6.5) |
| Drag minimum speed | 0.01 px/s | Particle | below this no drag |
| Collision period | 0.5 s − min((|vx|+|vy|) × 0.01, 0.45) | Particle | low-quality collision schedule (§6.12) |
| Gap pass threshold | open > 0.9 | Particle | a gap lets particles through only above this (§7.2) |
| Default sprite origin | (0.5, 0.5) | Sprite / SpriteSheet | relative |
| Default sprite depth | 0.001 | Sprite | unused by particle batches (§8.5) |

All are "Matches original behaviour" constants.

## 2. Content: the `Particles` file type

### 2.1 Files and element dispatch

- Content type `Particles` (`<Particles file="…"/>` in a package). Vanilla:
  `Content/Particles/ParticlePrefabs.xml`. Required by a core package; **not synced in
  multiplayer**; contributes a **blank** content hash (`content-packages.md` §2.1 table,
  `content-hash.md`). A dedicated server loads the file as an inert "other" file.
- Element dispatch is the generic prefab-file rule (`map-entity-prefabs.md` §1.2,
  `content-packages.md` §5.2: `<Override>`, `<Clear>`, duplicates). Plural container names
  for this type: `prefabs` and `particles` (case-insensitive). **Every other element name
  is a particle prefab**, and the element name is the prefab **identifier**
  (case-insensitive, e.g. `<watersplash …>` → `watersplash`).
- Lookups by name (`CreateParticle("watersplash", …)`) use the active prefab of that
  identifier after overrides.

### 2.2 Particle prefab attributes

Attribute names are matched case-insensitively; values parse as in `xml-reading.md` §4
(vectors `x,y`; colours §4.5; enums by name ignoring case). Unknown attributes are ignored.
"Vanilla" = how many of the 152 vanilla prefabs set the attribute (all set most of them
explicitly).

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `lifetime` | float | 5.0 | seconds alive (upper bound when `lifetimemin` > 0) |
| `lifetimemin` | float | 0.0 | if > 0, lifetime is random in [`lifetimemin`, `lifetime`) (§5) |
| `startdelaymin`, `startdelaymax` | float | 0, 0 | random delay before the particle moves and shows (§6.1) |
| `angularvelocitymin`, `angularvelocitymax` | float (deg/s) | 0, 0 | random spin |
| `startrotationmin`, `startrotationmax` | float (deg) | 0, 0 | random offset added to the spawn rotation |
| `rotatetodirection` | bool | false | rotation follows the velocity (§6.3) |
| `drag` | float | 0 | quadratic drag in air (§6.5) |
| `waterdrag` | float | 0 | quadratic drag in water |
| `velocitychange` | vector (m/s²) | 0,0 | acceleration in air (gravity etc.) |
| `velocitychangewater` | vector (m/s²) | = `velocitychange` | acceleration in water; **if the attribute is absent** it copies `velocitychange` |
| `canentersubs` | bool | true | if false the particle never gets a current hull (always outside) |
| `collisionradius` | float | 0 | collider half-extent factor; see §2.3 |
| `invariantcollisionsize` | bool | false | collider not scaled by size |
| `usecollision` | bool | false | collide with hull walls (§7) |
| `deleteoncollision` | bool | false | delete instead of bouncing |
| `friction` | float | 0.5 | tangential velocity kept = 1 − friction at a bounce |
| `restitution` | float | 0.5 | normal velocity kept at a bounce |
| `startsizemin`, `startsizemax` | vector | 1,1 / 1,1 | size scale range (one random factor for both axes, §5) |
| `sizechangemin`, `sizechangemax` | vector (/s) | 0,0 / 0,0 | growth per second range (one random factor) |
| `growtime` | float (s) | 0 | draw size eases in from 0 over this time (§8.2) |
| `startcolor` | colour | 1,1,1,1 | colour at birth |
| `middlecolor` | colour | 1,1,1,1 | colour at half life when `usemiddlecolor` |
| `endcolor` | colour | 1,1,1,1 | colour at death |
| `usemiddlecolor` | bool | false | start → middle → end (§6.7) |
| `drawtarget` | `Air` \| `Water` \| `Both` | `Air` | which draw passes may show it (§8.4); flags enum (`Air`=1, `Water`=2, `Both`=3) |
| `draworder` | `Default` \| `Foreground` \| `Background` | `Default` | prefab draw order, **used only by emitters** (§3.3, §5) |
| `drawontop` | bool (legacy) | false | if true, prefab draw order becomes `Foreground` (wins over `draworder`) |
| `drawalways` | bool | false | skip creation culling; may replace non-"always" particles at the limit |
| `blendstate` | `AlphaBlend` \| `Additive` | `AlphaBlend` | blend of its draw passes (§8.3) |
| `priority` | int | 0 | replacement priority at the limit (§4.3) |
| `animduration` | float (s) | 1.0 | duration of one cycle of a sprite-sheet animation |
| `loopanim` | bool | true | loop the animation or hold the last frame |

Shorthand attributes, applied **after** the table above (so they win when both exist):

| Shorthand | Effect |
|---|---|
| `angularvelocity` | min = max = value |
| `startsize` | min = max = value |
| `sizechange` | min = max = value |
| `startrotation` | min = max = value |

Attributes seen in vanilla that the original does **not** read (ignore them; do not
report): `startalpha` (3 prefabs), `colorchange` (5), `premultiplyalpha` on sprites (27),
`position` on sub-emitters (3).

### 2.3 Derived values at load

- Angles converted to radians: angular velocity min/max, start rotation min/max.
- Velocity changes × 100 (§1).
- If `usecollision` and `collisionradius` ≤ 0: radius = half the **source rect width of
  the first sprite** (for a sprite sheet that is the whole sheet rect, not one frame);
  with no sprites, 1.
- Warning (no error) if `blendstate` is `Additive` and the prefab draw order is
  `Background`: such particles are never drawn (§8.4).
- End-position estimate used only by creation culling (§4.4):
  `end = start + v × lifetime + ½ × velocitychange_display × lifetime²` (air acceleration,
  nominal `lifetime`, no drag, no multipliers).

### 2.4 Sprite children

Child elements, matched case-insensitively, in document order:

| Element | Kind |
|---|---|
| `sprite` | plain sprite |
| `spritesheet`, `animatedsprite` | sprite sheet (animated) |
| `particleemitter`, `emitter`, `subemitter` | sub-emitter (§2.5) |

Plain sprite attributes: `gui-layout.md` §9.1 (`texture`, `sourcerect`, `sheetindex`,
`sheetelementsize`, `size`, `origin` default 0.5,0.5 relative to the source rect,
`depth` default 0.001, `compress`, `<override language>`). Sprite sheets add `columns`
(≥ 1, default 1), `rows` (≥ 1, default 1), `emptyframes` (default 0) and use `origin`
relative to **one cell**:

- cell width = (source width ÷ columns) using **integer division**, then as float; same
  for height; frame size = (int) cell size;
- frame `k` (row-major: `k = column + row × columns`) has rect
  `((int)(srcX + column × cellW), (int)(srcY + row × cellH), cellW, cellH)`;
- frame count = rows × columns − `emptyframes`;
- origin (px) = relative origin × cell size.

A particle picks **one** of its prefab's sprites at random at birth (§5).

### 2.5 Sub-emitters

Each sub-emitter child is an emitter prefab (§3.1). Every particle of this prefab owns one
running emitter per sub-emitter element and emits from its own position each update (§6.10).
The emitter's `particle` attribute names the emitted prefab.

### 2.6 Validation and errors

- A prefab with no sprite children: error logged ("has no sprites"); the prefab is still
  registered but never spawns (creation returns nothing). Abyssal: report the error the
  same way (it is not a package-refusing error in the original), keep the prefab.
- Creating a particle by an unknown name: error logged on **every** call, nothing created.
  Abyssal may rate-limit the message (log difference only).
- An emitter whose particle prefab is unknown: warning on every emitted particle; nothing
  created.
- Removing a prefab (content unload) removes its live particles from the pool.

### 2.7 Vanilla data (numbers only)

152 prefabs. `drawtarget`: Both 81, Water 39, Air 32. `blendstate`: AlphaBlend 88,
Additive 64. `drawontop` true 51; `draworder` Foreground 6, Background 3. `drawalways` true
2. `priority`: 0 ×119, 1 ×15, 5 ×10, 10 ×4, 30 ×2, −1 ×2. `usecollision` true 60
(`deleteoncollision` true 20). Sprites: 291 plain, 80 sheets; 3 sub-emitters.

The four prefabs gaps use (full use in `gap-particles.md`):

| | `watersplash` | `waterdrop` | `waterspatter` | `bubbles` |
|---|---|---|---|---|
| lifetime | 1.25 | 5 | 1.0 | 3 |
| start delay | 0 | 0 | 0–0.2 | 0 |
| start size | 0.15–0.3 | 0.4×0.2 | 0.8–1.0 | 0.6–1 |
| size change /s | 0.9–1.2 | −0.02 | 0 | 0.1–0.3 |
| grow time | 0.05 | 0.1 | 0.1 | 0.1 |
| start rotation (deg) | 0–360 | 0 | −20–20 | 0–360 |
| rotate to direction | no | yes | no | no |
| velocity change air / water (m/s²) | (0,−9.8) / (0,−9.8) | (0,−9.8) / (0,−5) | 0 / 0 | (0,0.1) / (0,0.1) |
| drag air / water | 0 / 0 | 0 / 0.3 | 0 / 0 | 0 / 0 |
| collision | yes, r 30, bounce (friction 0.01, restitution 0.2) | yes, r 10, delete | no | yes, r 25, delete |
| colour start → end | 255,255,255,255 → 255,255,255,0 | 255,255,255,125 → …,0 | 255,255,255,200 constant | 255,255,255,200 → …,0 |
| draw target / blend | Air / AlphaBlend | Air / AlphaBlend | Air / AlphaBlend | Water / AlphaBlend |
| draw order in data | `drawontop` false | false | `drawontop` **true** | false |
| priority | 0 | 0 | 0 | −1 |
| sprites | 3 plain 128×128 cells of the particle atlas | 8 plain 32×32 | 3 sheets 1024×1024, 4 columns × 8 rows (cell 256×128), origin (0.1, 0.5) | 1 plain 103×119 |
| animation | — | — | 1.0 s, loop | — |

Colours in data are given as 0–255 components, so they parse as bytes
(`xml-reading.md` §4.5).

## 3. Particle emitters

### 3.1 Emitter prefab attributes

An emitter prefab is built from an XML element (item effects, status effects, level
objects, particle sub-emitters, …): `particle` (identifier of the particle prefab, default
empty) plus these properties (case-insensitive, unknown attributes ignored):

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `id` | identifier | empty | lets status effects target a specific emitter (hook) |
| `anglemin`, `anglemax` | float (deg) | 0, 0 | emission angle range, added to the caller's angle; each is clamped to ±360 before the radian conversion (the stored degree value is not clamped) |
| `angle` | float | — | shorthand: min = max |
| `distancemin`, `distancemax` | float (px) | 0, 0 | spawn offset along the emission direction |
| `distance` | float | — | shorthand |
| `velocitymin`, `velocitymax` | float (px/s) | 0, 0 | emission speed range |
| `velocity` | float | — | shorthand |
| `scalemin`, `scalemax` | float | 1, 1 | random size multiplier |
| `scalemultiplier` | vector | 1,1 | per-axis size multiplier |
| `emitinterval` | float (s) | 0 | burst interval; 0 = a burst every emit call |
| `particleamount` | int | 0 | particles per burst |
| `particlespersecond` | float | 0 | continuous rate (accumulator) |
| `emitacrossrayinterval` | float (px) | 0 | for hitscan rays: one particle every this many px along the ray |
| `initialdelay` | float (s) | 0 | the emitter does nothing until this much emit-call time has passed |
| `highqualitycollisiondetection` | bool | false | emitted particles test collision every update (§6.12) |
| `copyentityangle`, `copyentitydir`, `copytargetangle` | bool | false, true, false | used by status-effect callers (hook) |
| `copyparentparticlescale` | bool | false | sub-emitters: size multiplier = max(parent size x, y) |
| `colormultiplier` | colour | 1,1,1,1 | applied to emitted particles when ≠ white and the caller gives none |
| `lifetimemultiplier` | float | 1 | passed to particle init (§5) |
| `usetracerpoints` | bool | false | hitscan tracer mode (size x = ray length, centred) |
| `draworder` | enum | `Default` | emitter draw order |
| `drawontop` | bool (legacy) | false | if true, draw order = `Foreground` |

Shorthands (`angle`, `distance`, `velocity`) are ordinary serialisable properties.
Deserialisation first sets **every** property to its default (all three shorthands
default to 0, which writes 0 into min and max — the same as their own defaults), then
applies the element's attributes **in document order**, each through its property. So
when both a shorthand and a min/max attribute are present, the **later attribute in the
element wins** for the value it writes (`angle="30" anglemax="50"` → min 30, max 50;
`anglemax="50" angle="30"` → min 30, max 30). The same document-order rule holds for all
emitter and prefab properties; the particle prefab's own shorthands (§2.2) are different:
they are applied after deserialisation and always win. No vanilla emitter mixes them.

### 3.2 Emit call (`Emit(dt, position, hull guess, angle, particle rotation, velocity
multiplier, size multiplier, amount multiplier, colour multiplier, override prefab,
mirror, tracer points, base velocity)`)

1. If this client is in mid-round sync: nothing.
2. Initial delay: while the accumulated time < `initialdelay`, add dt and stop.
3. `emitTimer += dt × amountMultiplier`; `burstTimer −= dt`.
4. Ray mode: if `emitacrossrayinterval` > 0 and tracer points are given and the ray
   length² > 0.001: one particle (step 7) every `interval` px from the ray start
   (`z = 0, interval, 2·interval, … < length`), tracer points not passed on.
5. Rate mode: if `particlespersecond` > 0: interval = 1 / rate; **while** `emitTimer` >
   interval: one particle, `emitTimer −= interval`.
6. Burst mode: if `burstTimer` > 0 stop. Else `burstTimer = emitinterval`, and emit
   particles for `i = 0, 1, …` while `i < particleamount × amountMultiplier` (float
   compare: 2.5 → 3 particles).
7. One particle:
   - prefab = override ?? the named prefab (missing → warning, stop);
   - if `velocitymax × velocityMultiplier` or `distancemax` is not nearly 0 (`NearlyEqual`,
     ε = 0.0001, `level-resources.md` §1): `angle += rand(angleMinRad, angleMaxRad)`
     (negated when mirrored); `dir = (cos angle, sin angle)` (**world, Y up**);
     `v = dir × rand(velocitymin, velocitymax) × velocityMultiplier`;
     `position += dir × rand(distancemin, distancemax)`; else `v = 0`, no draws;
   - `v += base velocity`;
   - create (§4.3) with rotation = particle rotation, the hull guess, draw order =
     the particle prefab's draw order if not `Default`, else the emitter's draw order
     (= emitter `draworder` if not `Default`, else the particle prefab's), lifetime
     multiplier, tracer points only if `usetracerpoints`;
   - if created: `size ×= rand(scalemin, scalemax) × sizeMultiplier`, then
     `size ×= scalemultiplier` (per axis); high-quality collision flag from the emitter;
     colour multiplier = the caller's if given, else the emitter's if ≠ white.
     The collider radius is **not** refreshed by this size change (§6.6).

Each emitter instance keeps its own `emitTimer`, `burstTimer` (both start at 0) and
initial-delay accumulator.

### 3.3 Direct creation vs emitters

Code that creates particles by name directly (gaps, walls, explosions, …) passes draw
order `Default`. The particle's draw order is the **argument**, not the prefab's, so the
prefab's `drawontop` / `draworder` has **no effect** on directly created particles; only
emitters forward it (§3.2 step 7). Example: `waterspatter` has `drawontop="True"` but gap
spatters are drawn with `Default` order (derived).

## 4. The particle pool

### 4.1 Capacity and the limit

- One pool per client, created at start-up with the camera of the game screen; the
  particle editor temporarily swaps the camera.
- Capacity = `particlelimit` (`settings.md`, default 1500, menu 100–1500). It is re-read
  at the start of **every** particle update (§6).
- Changing the limit to `n`: ignored if `n` equals the current limit or `n < 4`. Else a
  new slot array of size `n` gets the first `min(old, n)` slots; live count becomes
  `min(count, n)`; the creation-order list drops particles no longer in the array. So
  shrinking keeps the particles in the **lowest slots**, not the newest.
- The limit starts at 0 and is set from the settings when the pool is created; a stored
  value < 4 (only possible by editing the settings file: the loader does not clamp it,
  the slider is 100–1500) leaves it at 0 with **no slot array**: no particle can ever be
  created, and the first pool clear (§4.5, e.g. the first screen change) dereferences the
  missing array and throws in the original (derived). Abyssal: no particles, no crash,
  and a warning that the setting is below 4 (resolves the `settings.md` UNVERIFIED note).

### 4.2 Slots

Slots `0 … count−1` are live. Slot objects are reused: creation initialises the object in
slot `count` (allocating it the first time). Removal of slot `i`: take it out of the
creation-order list, `count −= 1`, **swap** slots `i` and `count` (the removed object
moves to the first free slot, the last live one moves to `i`). State that initialisation
does not reset survives in a reused object (§5 last bullet).

A **creation-order list** holds live particles newest first (new ones are inserted at the
front). It decides draw order (§8.5).

### 4.3 Creation: limit and priority

`create(prefab, position (world), velocity, rotation, hull guess, draw order, collision
ignore time, lifetime multiplier, tracer points)`:

1. No prefab or no sprites → nothing.
2. If `count ≥ limit`:
   - if the prefab's priority is **exactly 0** and it is not `drawalways` → nothing
     (even if lower-priority particles exist);
   - else scan slots `0 … count−1` in order for the first particle whose prefab priority is
     **lower** than the new one's, or which is not `drawalways` while the new one is;
     remove it (§4.2) and stop scanning;
   - if still `count ≥ limit` → nothing.
   Consequences: priority-0 particles never displace anything; priority < 0 particles
   (vanilla `bubbles`) never displace anything either (they scan for lower priorities and
   find none unless a prefab has an even lower one).
3. Creation culling (§4.4); culled → nothing.
4. Initialise the slot object (§5), `count += 1`, insert at the front of the
   creation-order list, return it.

Callers may keep the returned particle and change its size or remove it at once
(`gap-particles.md` does both).

### 4.4 Creation culling

Unless the prefab is `drawalways`:

- `end` = the end-position estimate (§2.3) from the **world** spawn position and velocity;
  with tracer points, the box also includes both tracer points;
- box = `[min(start, end), max(start, end)]` per axis;
- view = the camera's current world view rect (`X` left, `Y` **top**, width, height)
  grown by 500 px on every side: left `X − 500`, top `Y + 500`, width `W + 1000`,
  height `H + 1000`;
- culled if `box.minX > right` or `box.maxX < left` or `box.minY > top` or
  `box.maxY < top − height`.

There is no culling after creation: a particle lives until it is deleted (§6.9) wherever
it goes; the GPU clips what is off screen. Draw-time culling is not done.

### 4.5 Clearing

All particles are cleared (count 0, list emptied, slot objects dropped) when another
screen is selected and when the game session's static references are cleaned up (end of
a round / leaving a session).

## 5. Particle state and initialisation

State per particle: prefab, sprite index, position, previous position, draw position,
velocity, rotation, previous rotation, draw rotation, angular velocity, size, size change,
collider radius (x, y), colour, "changes colour", "uses middle colour", lifetime left,
total lifetime, start delay, air and water accelerations (display units), acceleration
multiplier (1), colour multiplier (vector, 1,1,1,1), current hull, the hull's gap list,
sub-emitters, animation time and frame, collision timer, collision ignore timer,
high-quality collision flag, parent entity (none), change-hull and collision callbacks
(none), draw order.

Initialisation, in this order (each "rand" is one draw from the **unsynced** stream,
`random.md` §3.3):

1. Sprite index = `Int(sprite count)`.
2. Animation time and frame = 0.
3. Current hull = if `canentersubs`: the hull lookup `FindHull(world position, guess)`
   (`hull-water.md` §4.3, last paragraph: guess first, world rect, inclusive); else none.
4. Size = `startsizemin + (startsizemax − startsizemin) × rand(0, 1)` (**one** factor for
   both axes).
5. Tracer points given: size x = distance between them; spawn position = their midpoint.
6. Collider radius refresh (if `usecollision`): `collisionradius` in both axes, × size
   per axis unless `invariantcollisionsize`.
7. Size change = `sizechangemin + (sizechangemax − sizechangemin) × rand(0, 1)`;
   "changes size" = not nearly (0, 0).
8. If the current hull has a submarine: position −= submarine `Position` (to local).
9. Position = previous = draw position = spawn position. Velocity = the given velocity,
   or (0, 0) if any component is NaN or infinite.
10. Rotation = spawn rotation + `rand(startRotMinRad, startRotMaxRad)`; previous = draw
    rotation = rotation.
11. Angular velocity = `rand(angVelMinRad, angVelMaxRad)`.
12. Lifetime: if `lifetimemin` ≤ 0: lifetime left = total = `lifetime × multiplier`.
    Else total = `rand(lifetimemin, lifetime) × multiplier` and lifetime left =
    **total × multiplier** (the multiplier is applied twice to the remaining time; with
    the default multiplier 1 there is no difference; derived quirk, reproduce).
13. Start delay = `rand(startdelaymin, startdelaymax)`.
14. Colour = start colour; "uses middle colour" from the prefab; "changes colour" =
    start ≠ end (byte compare). Colour multiplier = (1, 1, 1, 1).
15. Accelerations from the prefab; acceleration multiplier = 1; high-quality collision =
    false; callbacks cleared; parent entity cleared.
16. Sub-emitters: a fresh emitter per prefab sub-emitter element.
17. If `usecollision`: gap list = the current hull's connected-gap list (shared, not a
    copy), or empty.
18. If `rotatetodirection`: rotation = `atan2(−vy, vx)` (screen-space angle of the
    velocity) and previous rotation = the **spawn rotation argument** (draw rotation keeps
    the value of step 10). Derived: the first interpolated frames rotate from the spawn
    rotation.
19. Draw order = the argument (§3.3). Collision ignore timer = the argument.

Not reset by initialisation (pool reuse): the collision timer (§6.12), and, for prefabs
without collision, the collider radius and gap list (unused then). A brand-new slot
object starts with collision timer 0.

## 6. Update (once per world tick, dt = 1/60 s)

Runs in tick step 6 (`game-loop.md` §2), client only, after the game session update and
before the level, characters and map entities. The limit is re-read first (§4.1). Then
for `i = 0 … count−1` (count re-read each iteration): update particle `i`; if it says
delete, or its update throws, remove slot `i` (§4.2) and **continue with `i + 1`**, so the
particle swapped into slot `i` is **not updated this tick** (derived quirk; reproduce: it
ages one tick less).

Per particle:

### 6.1 Start delay

If start delay > 0: subtract dt and return (no movement, no ageing, not drawn: §8.2).

### 6.2 Motion

previous position = position; previous rotation = rotation. If no parent entity:
`position += velocity × dt` (per component). With a parent entity: if it is removed,
delete; else position = the parent's **world** position (hook for effects that attach
particles; the coordinate frame is not converted even when the particle is in a sub).

**Abyssal (client visual, user decision 2026-12-21)**: a particle may also carry an
**attachment** to a moving frame (used only for turret launch particles,
`turrets.md` §13). It does not change this update: the particle moves as above in the
frame it was emitted in, and its sub-emitters' particles inherit the attachment. Only
the drawing (§8.1) maps it: after interpolation, its position relative to the frame's
origin at emission is turned by the frame's rotation since emission and placed at the
frame's current origin; the draw rotation gets the same turn. Creation culling (§4.4),
the draw filter (§8.4) and collision (§7) are unchanged.

### 6.3 Rotation

- `rotatetodirection`: only if the air acceleration is non-zero or the angular velocity is
  non-zero: relative velocity = velocity − (current hull's submarine velocity × 100, if
  any); rotation = `atan2(−rel.y, rel.x)`. Otherwise the rotation stays.
- else: rotation += angular velocity × dt.

### 6.4 Water or air

"In water" = no current hull, **or** (the current hull has a submarine **and**
position.y < the hull's simulated **surface** (`hull-water.md` §2.5), both local). A
current hull without a submarine always counts as air.

In water: `velocity += waterAccel × multiplier × dt`; if `waterdrag` > 0, drag with it.
In air: `velocity += airAccel × multiplier × dt`; if `drag` > 0, drag with it.

### 6.5 Drag

`speed = |velocity|`; if speed < 0.01 nothing. Else `d = speed² × coefficient × 0.01 × dt`;
if `d > speed` velocity = 0, else velocity = direction × (speed − d).

### 6.6 Size

If "changes size": `size += sizeChange × dt` (per axis), then collider refresh (§5 step 6).

### 6.7 Colour

`t = lifetime left / total` (before this tick's ageing).
- Middle colour: if lifetime left > total × 0.5: `colour = lerp(middle, start, (t − 0.5) × 2)`;
  else `colour = lerp(end, middle, t × 2)`.
- Else, if "changes colour": `colour = lerp(end, start, t)`.

Colour lerp: amount clamped to [0, 1]; per byte channel `(int)(a + (b − a) × amount)`
(truncation).

### 6.8 Animation

If the chosen sprite is a sheet: animation time += dt; with `n` = frame count:
- loop: frame = `floor(time / animduration × n) mod n`;
- no loop: frame = `min(floor(time / animduration × n), n − 1)`.

### 6.9 Ageing and deletion

lifetime left −= dt. Delete if lifetime left ≤ 0, or colour alpha byte = 0, or size x ≤ 0,
or size y ≤ 0. (So a prefab ending at alpha 0 is usually deleted a little before its
lifetime: the alpha byte truncates to 0 once `t × A_start < 1`.)

### 6.10 Sub-emitters

Each sub-emitter emits (§3.2) with this dt, position = the particle's position **as
stored** (local when in a sub; the emitter treats it as world — derived quirk, only
visible on sub-emitting particles inside a moving sub), hull guess = current hull,
particle rotation = rotation, size multiplier = max(size x, size y) if the emitter copies
parent scale, else 1.

### 6.11 Collision ignore timer

If > 0: subtract dt; if it reaches ≤ 0 and there is no current hull, look one up with the
**local-coordinate** variant of `FindHull` using the particle's (world) position (derived
quirk: the frame mismatch means this only finds the right hull for a submarine whose
hidden and world frames coincide; the position is not converted either). Then return
(no collision this tick).

### 6.12 Collision schedule

If the prefab has no collision: return. If the high-quality flag is set: collide every
update (§7). Else: collision timer −= dt; when ≤ 0: timer =
`0.5 − min((|vx| + |vy|) × 0.01, 0.45)` and collide (§7).

## 7. Collision with hulls and gaps

There are no physics bodies: collision is against **hull rectangles** only (walls and
level geometry are not tested; particles outside ignore level walls).

### 7.1 Inside a hull (current hull set; local coordinates)

Hull rect `(X, Y, W, H)`, bottom `Y − H`, centre `cx = X + W/2`, `cy = Y − H/2` (int
divisions). `r` = collider radius.

1. **Vertical walls first** (floor/ceiling):
   - moving down (vy < 0) and `y − r.y < bottom` → normal (0, +1);
   - else moving up (vy > 0) and `y + r.y > top` → normal (0, −1).
   If a normal was found: look for a passable gap (§7.2, vertical gaps). If none and the
   prefab deletes on collision: run the collision callback, delete, stop. Else resolve
   (§7.3).
2. **Horizontal walls** (left/right), with the possibly changed velocity:
   - vx < 0 and `x − r.x < X` → normal (+1, 0); else vx > 0 and `x + r.x > X + W` →
     normal (−1, 0).
   Same gap search (horizontal gaps), delete or resolve.

### 7.2 Passable gaps

Scan the hull's connected-gap list in order; a gap qualifies if `open > 0.9` and:

- vertical case: the gap is not horizontal; `gap.X ≤ x ≤ gap.X + gap.W`; with
  `dir = sign(gap.Y − cy)` (gap top vs hull centre): `sign(vy) = dir` and
  `sign(y − cy) = dir`;
- horizontal case: the gap is horizontal; `gap.Y ≥ y` and
  `gap.worldY − gap.H ≤ y` (**world** top of the gap mixed with the local position:
  derived quirk; with a submarine away from the world origin this test usually fails or
  passes by accident; reproduce); with `dir = sign(gapCentreX − hullCentreX)` (int
  centres): `sign(vx) = dir` and `sign(x − hullCentreX) = dir`.

Breach gaps (open ≤ 0.75) never let particles through; open doors and hatches do.

### 7.3 Resolution

- **No gap found** (wall bounce), with the current hull:
  - horizontal normal: x = max(x, X + r.x) for +X, or min(x, X + W − r.x) for −X;
    `vx = sign(nx) × |vx| × restitution`; `vy ×= 1 − friction`;
  - vertical normal: y = max(y, bottom + r.y) for +Y, or min(y, top − r.y) for −Y;
    `vx ×= 1 − friction`; `vy = sign(ny) × |vy| × restitution`;
  - run the collision callback.
- **Gap found**: new hull = `FindHull(position, guess = current, local)`; if it differs:
  current hull = new hull, gap list = its connected gaps (or empty), run the change-hull
  callback. If the result is **no hull** the particle keeps its **local** position but
  is now treated as **world** (no conversion; derived quirk: it jumps by the submarine
  offset, usually out of view). While still inside the current rect, nothing changes and
  the particle keeps moving into the gap.

### 7.4 Outside (no current hull; world coordinates)

`FindHull(position, world)`; if a hull contains the point: delete if the prefab deletes on
collision; else push out using the hull's **local** rect against the world position
(derived quirk, reproduce): with centre `c` (int halves),
- if y < c.y: y = bottom − r.y; vx ×= 1 − friction; vy = −vy × restitution; else if
  y > c.y: y = top + r.y, same velocity change;
- then if x < c.x: x = X − r.x; vx = −vx × restitution; vy ×= 1 − friction; else if
  x > c.x: x = X + W + r.x, same;
- collision callback; finally `velocity ×= restitution` (a second time).
The particle does not enter the hull.

## 8. Interpolation and drawing

### 8.1 Transforms (every frame)

Before drawing, after submarine transforms: for every live particle
`draw position = prev + (pos − prev) × α` and `draw rotation = prevRot + (rot − prevRot) × α`
(plain linear, no shortest-angle wrap; `α` = accumulator fraction, `world-rendering.md`
§1.4).

### 8.2 Draw parameters

A particle with start delay > 0 is not drawn. Otherwise:

- **size**: `drawSize = size`; if `growtime > 0` and age = total − lifetime left <
  `growtime`: `drawSize ×= s(age / growtime)` with `s(t) = t² (3 − 2t)` (no clamp; a
  negative age, possible only with a lifetime multiplier > 1 and `lifetimemin` > 0, gives
  `s > 0` for t < 0: derived quirk). A new particle drawn before its first update has
  age 0 → invisible when `growtime > 0`.
- **colour**: `c = bytes(colour/255 × colourMultiplier)` (truncate per channel), then the
  **alpha byte only** is multiplied by `c.a/255` and truncated: vertex colour =
  `(c.r, c.g, c.b, (int)(c.a × c.a / 255))`. RGB is **not** scaled (the bundled colour
  type's `colour × float` operator scales alpha only, unlike the `Multiply` extension
  of `world-rendering.md` §1.2). Derived: visible alpha falls off
  quadratically with the stored alpha.
- **position**: `drawPos = draw position` (+ the current hull's submarine **draw**
  position if any), submitted at `(x, −y)` plus the sprite's offset (0 for particles).
- sheet frame: the current frame, clamped to the sheet's rect list; rotation = draw
  rotation (+ the sprite's own rotation, 0 for particles); origin = sprite origin (px);
  scale = `drawSize` per axis (of the source/cell size); no flip.

### 8.3 Blend

| Prefab blend | Batch blend (`world-rendering.md` §1.2) | Result per pixel (texel `T`, vertex colour `C`, `a' = C.a`) |
|---|---|---|
| `AlphaBlend` | NonPremultiplied | `out = T.rgb·C.rgb·(T.a·a') + dst·(1 − T.a·a')` |
| `Additive` | Additive | `out = dst + T.rgb·C.rgb·(T.a·a')` |

(The prefab name "AlphaBlend" does **not** mean XNA's premultiplied AlphaBlend state.)

### 8.4 Draw filter and passes

A draw call selects particles by: blend state equal; draw target has the call's flag
(`Water` call → targets Water/Both; `Air` call → Air/Both); `inSub` filter: when given,
skip a particle whose draw order is not `Foreground` and whose "outside" (no current
hull) equals `inSub` — i.e. `inSub = true` draws particles in hulls (plus Foreground),
`inSub = false` draws particles outside (plus Foreground), absent draws all; `background`
filter: when given, draw only particles whose draw order is (true) / is not (false)
`Background`.

Calls in a game-screen frame (step numbers of `world-rendering.md` §3.2 / §4.5):

| Where | Blend | Target flag | inSub | Background | Batch |
|---|---|---|---|---|---|
| Level background (with a level; inside §3.2 step 5 background) | AlphaBlend | Water | outside (+Fg) | only Background | NonPremultiplied, after background objects and water particles, before level walls |
| §3.2 step 5, "behind subs" | AlphaBlend | Water | outside (+Fg) | not Background | NonPremultiplied |
| §3.2 step 5, "behind subs" | Additive | Water | outside (+Fg) | not Background | Additive |
| §3.2 step 7, into `water` | AlphaBlend | Water | in hulls (+Fg) | not Background | NonPremultiplied |
| §3.2 step 8, into `scene` | AlphaBlend | Air | all | not Background | NonPremultiplied |
| §3.2 step 8, into `scene` | Additive | Air | all | not Background | Additive |
| §3.2 step 12, into `final` | Additive | Water | in hulls (+Fg) | not Background | Additive, before electrical discharges |
| §4.5 step 3, light map (first additive group) | Additive | Water | all | not Background | after background lights, before light-map item components |
| §4.5 step 3, light map (last additive group) | Additive | Air | all | not Background | after light volumes, before the halo |

Consequences (derived):
- `Air` particles exist only in `scene` after the water copy, so they are visible only
  where the air pass shows `scene`: hull regions above the water surface. Under water and
  outside they are hidden.
- `Water` particles in hulls go into `water` and are visible (distorted) where water is
  drawn; outside ones are drawn behind submarines and reach `water` through the copy.
- `Foreground` (emitter-forwarded) water particles pass both the "behind subs" and the
  "in hulls" filters and are drawn **twice**.
- `Background` particles are drawn only by the level background (alpha, water target,
  outside); with no level, or additive, they are never drawn.
- Additive particles are drawn into the scene **and** into the light map, so they also
  light their surroundings; additive in-hull water particles are drawn after water/air
  composition, so they show over both water and air in the hull.
- No depth buffer exists (`world-rendering.md` §1.3): depth states and sprite depth have
  no effect.

The particle editor draws all four combinations itself; not needed for gameplay parity.

### 8.5 Order within a pass

Deferred batches keep submission order; particles are submitted in creation-order-list
order, **newest first**, so **older particles are drawn on top** of newer ones.

## 9. Hooks: who creates particles (out of scope here)

Direct creation (draw order Default): gaps (`gap-particles.md`), wall damage and breach
bursts (`wall-damage.md` §6.7 step 4, §12), structure attack dust (`dustcloud`), fires,
explosions, ragdoll/limb effects, characters and health, ballast flora, destructible
level walls, level objects, submarine body impacts, engines, pumps, repair tools,
sprayers, ranged weapons, projectiles, turrets, electrical dischargers, connection
panels. Emitters: status effects, items, level objects, particle sub-emitters. Each
belongs to its subsystem's spec. Particles themselves never spawn decals; decals are
separate (`DecalPrefabs.xml`, own spec). The hull water surface creates **no** particles
in 1.15.40.0 (the surface-mist code is disabled).

### 9.1 Hits, bleeding, severing, implosion

Sources: `C/Characters/Health/CharacterHealth.cs`, `C/Characters/Limb.cs` (`AddDamageProjSpecific`),
`C/Characters/Animation/Ragdoll.cs` (`SeverLimbJointProjSpecific`), `C/Characters/Character.cs`
(`ImplodeFX`). Emitters are children of the species element: `<damageemitter>`, `<bloodemitter>`,
`<gibemitter>`. An emitter fits when its particle is not drawn only in air while the limb is in water,
nor only in water while it is not.

- **Hit** on a limb (not of an invisible character): damage D = the hit's vitality damage without
  bleeding, B = its bleeding. The matching damage modifiers multiply each by their damage or bleed
  multiplier and may name another particle.
  - Damage emitters once with amount min(D ÷ 5, 1) × factor; D < 1 gives none.
  - Blood emitters once with amount min(B ÷ 5, 1) × factor and size max(min(B ÷ 5, 1), 0.1).
  - The same for hits that only show, as when a monster eats a body.
- **Bleeding**: each wound counts down strength ÷ 10 per second; then one drop at the wounded limb
  (the last limb with that limb health that is not severed or hidden, those that can be severed alive
  first; else the main limb). Severity s = min(strength ÷ max × `bleedparticlemultiplier`, 1). Particle
  `bleedparticleair` (`blooddrop`) or `bleedparticlewater` (`waterblood`); size = the scale range of the
  first fitting blood emitter at s, × 2 in air; velocity: in water a random vector of length strength
  × 0.1, in air the limb's. Next drop after lerp(2, 0.5, s).
- **Severing** (unless its effects are disabled): the gib emitters at both limbs of the joint, amount
  limb mass ÷ body mass within 0.1–1.
- **Implosion**: ten times `waterblood` (size 2), `bubbles` and `gib` (speed 200–700); 30 `heavygib`
  (50–500), within 50 px of the body. The bubbles lack the submarine's offset, so inside a submarine
  they appear elsewhere: Abyssal makes them outside only.

### 9.2 Splashes and drops

Sources: `C/Characters/Animation/Ragdoll.cs` (`SplashProjSpecific`, limb update), `C/Items/Item.cs`
(`Splash`).

- **Limb** that crosses the surface of its hull (`ragdoll.md`), v in m/s, s = |v_y|: ⌈clamp(s, 1, 5)⌉
  `watersplash` at the surface, velocity (0, 20 s) + a random vector of length 10 s, size clamp(0.1 s,
  1, 2); one `bubbles` with v × 0.001, and, falling, a second with v × 10.
- **Item** that falls into water faster than 1 m/s; m = mass within 0.5–20: ⌈clamp(s, 1, 10)⌉
  `watersplash`, velocity (0, s m) + a random vector of length 10 s, size clamp(0.1 s m, 1, 4); one
  `bubbles` with v × m; the water column under it gets a wave of v_y × m within ±5.
- **Wet limbs** dry in 10 s and lose `waterdrop`s meanwhile: wetness × mass × 5 per second (× 50 while
  wetter than 0.9), at a random point within the limb's radius, with the limb's velocity.

## 10. Randomness

All particle draws use the **unsynced** stream (`random.md` §3.1): sprite index, size
factor, size-change factor, start rotation, angular velocity, lifetime (only with
`lifetimemin` > 0), start delay (§5); emitter angle, speed, distance (only when moving),
scale (only if created) (§3.2). The pool and draw order never draw. Particles never
affect the simulation: they are purely visual and client-only (the dedicated server has
no particle system).

## 11. Placement in the frame and threading (Abyssal, non-normative)

- Update: once per world tick at tick step 6 (dt = 1/60 s, independent of frame rate);
  particles created during the tick (gaps in step 13) are first updated in the **next**
  tick, and are drawn at their spawn position in the frames between.
- Transforms (§8.1) every frame; drawing as §8.4.
- The particle update reads simulation state (hull rects, simulated surfaces, gap open
  amounts and orientation, connected-gap lists, submarine velocity) and is written by
  simulation systems (gap emission). Abyssal's split between the simulation thread and the
  renderer (`docs/ARCHITECTURE.md`, ADR 0011/0013) must keep this tick ordering. Where
  the pool lives (a client-only ECS resource updated in the tick vs. a GPU compute pass
  fed by spawn requests in the `RenderSnapshot`) is an implementation decision for an ADR;
  any choice must reproduce §4–§8 including the quirks (they decide which particles
  exist and where).

## 12. Edge cases

1. Limit < 4 at start-up: no particles ever (§4.1). Gap emission then sees `0/0` (NaN)
   in its density multiplier and emits nothing (`gap-particles.md` §5).
2. Unknown prefab name: error, nothing (§2.6). Prefab without sprites: nothing.
3. NaN/infinite spawn velocity → zero velocity.
4. Lifetime 0 → deleted on the first update.
5. A particle whose current hull is removed (undocking removes the docking hulls; the
   editor) keeps the reference (no re-lookup, no deletion). Removal only flags the hull
   and takes it out of the hull list and entity grids: its rect and submarine stay, its
   simulated surface freezes (removed hulls are no longer updated), and the re-link of
   all gaps that follows (unless the submarine is loading or unloading) unregisters every
   gap from it, so its connected-gap list — the same list object the particle holds —
   becomes **empty**. Result: the particle keeps moving in the removed hull's frame,
   uses the frozen surface for water/air, bounces off the removed rect's walls with no
   gap to pass, and is drawn with the submarine's draw position. Abyssal keeps a snapshot
   of rect, surface and submarine for such particles (derived).
6. Pool reuse: the collision timer of a reused slot object carries over (§5).
7. Additive + Background prefab: warning; never drawn.
8. `startsize` shorthand and `startsizemin` both present: the shorthand wins.

## 13. Worked examples

1. **Drag**: speed 300 px/s, `waterdrag` 0.3, in water: d = 300² × 0.3 × 0.01 / 60 =
   4.5 → speed 295.5 after one tick.
2. **Gravity**: `velocitychange` (0, −9.8) → (0, −980) px/s²; after one tick vy −= 16.333.
   Culling estimate for `watersplash` (lifetime 1.25): Δy = ½ × (−980) × 1.5625 = −765.6 px.
3. **Colour**: `watersplash` (255,255,255,255 → …,0). On the update where lifetime left =
   half the total: alpha = (int)(0 + 255 × 0.5) = 127; drawn alpha byte =
   (int)(127 × 127 / 255) = 63. `waterspatter` (constant alpha 200): drawn 156.
4. **Grow**: `watersplash` growtime 0.05; after one update age = 1/60: t = 0.333,
   s = 0.111 × 2.333 = 0.259 of the size.
5. **Animation**: `waterspatter`, 32 frames, 1.0 s, loop: after 10 updates (not counting
   the start delay) time = 0.1667 → frame floor(5.33) = 5.
6. **Collision schedule**: speed (300, 0) → period 0.5 − min(3, 0.45) = 0.05 s (about
   every third tick); a bubble rising at 10 px/s → 0.4 s.
7. **Culling**: view rect X 0, Y 1000, W 1920, H 1080 → grown: left −500, right 2420, top
   1500, bottom −580. A `watersplash` at world (3000, 500) with v (−300, 0): end (2625,
   −265.6); box min x 2625 > 2420 → not created.
8. **Limit**: 1500 live particles, all `bubbles` (priority −1). A new `watersplash`
   (priority 0) is **not** created; a new priority-5 particle removes the bubble in slot
   0 and is created in slot 1499.

## 14. What Abyssal must reproduce exactly vs. may change

- **Exactly**: prefab parsing and defaults (§2), emitter algorithm (§3), pool limit,
  priority replacement and slot/swap behaviour (§4), creation culling (§4.4),
  initialisation order and formulas (§5), update order and formulas incl. the skipped
  update after a removal (§6), collision rules and their coordinate quirks (§7), draw
  filter, pass assignment, colour/alpha formula and order (§8). These decide which
  particles are visible and where.
- **May change**: the unsynced stream's algorithm (`random.md` §8); how the pool is
  stored, as long as slot order, swap-removal and creation order behave the same;
  CPU vs GPU execution; error message rate limiting; the particle editor.

## 15. UNVERIFIED

1. Alpha-only `colour × float` (§8.2) is read from the bundled `L/XNATypes/Color.cs`; the
   shipped client uses that library (the bundled MonoGame references it, no other colour
   type exists in `L/MonoGame.Framework`). Verify by a screenshot of a `waterspatter`
   (alpha 200) over a known background: expected blend weight 156/255 × texel alpha.
2. Visual effect of the coordinate quirks (§6.10, §6.11, §7.2, §7.3, §7.4) on a moving
   sub. Verify by watching splashes passing through an open door in a moving sub, and
   explosion shrapnel outside hitting a sub.

## 16. Test plan

Hand-written fixtures only (no vanilla XML in the repo).

1. **Parsing**: a fixture prefab file with plural root `particles`, an `<Override>`, a
   prefab using every attribute, one using only defaults, shorthands (`startsize`,
   `sizechange`, `angularvelocity`, `startrotation`), `drawontop`, missing
   `velocitychangewater`, a sprite sheet with `emptyframes`, a prefab without sprites
   (error, kept, never spawns). Check every field and derived value (radians, ×100,
   default collision radius from the first sprite width).
2. **Emitter**: shorthand vs min/max in both attribute orders (§3.1), rate mode accumulator (10/s, dt 1/60 → particle counts per tick), burst
   mode with `emitinterval`, fractional `particleamount × multiplier`, initial delay,
   draw-order forwarding, scale and colour multipliers, no draws when velocity and
   distance are 0. Use a seeded test stream.
3. **Pool**: limit 4: fill, priority-0 rejection, higher-priority replacement of the
   lowest slot, `drawalways` rules, limit shrink keeps low slots, swap-removal and the
   skipped update (assert the moved particle's lifetime is one tick longer).
4. **Culling**: the §13.7 numbers; tracer box; `drawalways` bypass.
5. **Update**: gravity, drag (§13.1), water/air switch at a hull surface (fixture hull
   with water), size, colour with and without middle colour, alpha truncation deletion,
   animation loop/hold, rotate-to-direction with sub velocity.
6. **Collision**: removed current hull (§12.5: frozen surface, empty gap list, still
   bounces); fixture hull 200×100 with a horizontal gap (open 1 and 0.75) and a
   vertical gap; bounce resolution numbers, delete-on-collision, passing an open gap into
   a second hull (change-hull), outside particle hitting a hull.
7. **Draw filter**: a table test of the nine calls in §8.4 against particles with every
   combination of target, blend, order and hull/no hull.
8. **Parity (ignored, needs the install)**: load vanilla `ParticlePrefabs.xml`, compare
   parsed values with a dump; screenshot test of a fixed set of particles (seeded) at a
   fixed camera against the original (§15.1).

## 17. Findings for other specs (not applied)

- `world-rendering.md` §1.2 correctly says `Color.Multiply(f)` (an extension method)
  scales all four channels. The **operator** `colour × float` of the bundled colour type
  is different: it scales **alpha only** (RGB unchanged). Other draw code written with
  `colour * f` (rather than `Multiply`) should be checked against this.
- `world-rendering.md` §3.2 step 5: the "behind subs" particle draws also include
  `Foreground` in-hull particles; background-order particles are drawn in the level
  background (§8.4 here).
- `settings.md` (`particlelimit` row): a stored value < 4 leaves the pool without slots;
  the original then throws on the first pool clear (§4.1 here). The UNVERIFIED note there
  can be replaced by this.
- `hull-water.md` §5.3: particles read the smoothed flow force for both orientations
  (heavy/drip thresholds); `gap-particles.md` §6.

## Ledger notes (to apply)

- `Barotrauma/BarotraumaClient/ClientSource/Particles/ParticlePrefab.cs`: "Particle
  prefab: attributes and defaults, shorthands applied last, drawontop → Foreground,
  velocitychangewater copies velocitychange when absent, ×100 accelerations, default
  collision radius = first sprite width/2, sprite/sheet/sub-emitter children, end-position
  estimate for culling. (spec: docs/specs/particles.md §2)"
- `Barotrauma/BarotraumaClient/ClientSource/Particles/Particle.cs`: "Particle init (draw
  order of unsynced randoms, local coords in subs, lifetime multiplier quirk), per-tick
  update (accel, quadratic drag ×0.01, water = below hull surface, size, colour lerp,
  sheet frames, deletion), collision against hull rects and gaps open > 0.9 with
  coordinate quirks, linear interpolation, draw (grow smoothstep, alpha² colour).
  (spec: docs/specs/particles.md §5–§8)"
- `Barotrauma/BarotraumaClient/ClientSource/Particles/ParticleManager.cs`: "Pool sized by
  particlelimit (≥4, re-read each update), priority-0 never replaces, swap removal with
  skipped update, creation culling (view + 500 px, end estimate), draw filter by blend,
  target, inSub, background; creation-order list newest first. (spec:
  docs/specs/particles.md §4, §6, §8.4–§8.5)"
- `Barotrauma/BarotraumaClient/ClientSource/Particles/ParticleEmitter.cs`: "Emitter
  properties and defaults, emit algorithm (initial delay, rate accumulator, bursts,
  ray mode), world Y-up emission angle, draw-order forwarding, scale/colour multipliers.
  (spec: docs/specs/particles.md §3)"
- `Barotrauma/BarotraumaShared/SharedSource/ContentManagement/ContentFile/ParticlesFile.cs`:
  "Particles type: plural names prefabs/particles, element name = identifier, not synced,
  blank hash, inert on server. (spec: docs/specs/particles.md §2.1)"
- `Barotrauma/BarotraumaClient/ClientSource/Screens/GameScreen.cs`: "Particle transform
  update before drawing and the seven game-screen particle draw calls. (spec:
  docs/specs/particles.md §8.1, §8.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Screens/GameScreen.cs`: "Particle update at
  tick step 6 on clients. (spec: docs/specs/particles.md §6, §11)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/LevelRenderer.cs`: "Background-order
  alpha water particles drawn in the level background. (spec: docs/specs/particles.md §8.4)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Lights/LightManager.cs`: "Additive water
  and air particles drawn into the light map. (spec: docs/specs/particles.md §8.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Sprite/SpriteSheet.cs`: "Sheet frames: integer
  cell division, row-major rects, emptyframes, origin relative to a cell. (spec:
  docs/specs/particles.md §2.4)"
- `Libraries/XNATypes/Color.cs` (MIT): "Colour lerp truncation with clamped amount; colour
  × float scales alpha only; float → byte truncation. (spec: docs/specs/particles.md
  §6.7, §8.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Serialization/SerializableProperty/SerializableProperty.cs`:
  "Deserialisation: all defaults first, then attributes in document order (later
  attribute wins between a shorthand and its min/max). (spec: docs/specs/particles.md §3.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Hull.cs`: "Removed hull keeps rect and
  submarine, surface freezes, connected-gap list emptied by the gap re-link; particles
  holding it keep using it. (spec: docs/specs/particles.md §12.5)"

## Implementation status (Abyssal)

Implemented (ADR 0014: CPU simulation on the client thread, instanced drawing):

- §2 `crates/abyssal-content/src/prefabs/particles.rs`: `Particles` files with the
  generic prefab rules (plural roots `prefabs`/`particles`, `<Override>`, `<Clear>`,
  duplicate errors), every attribute and default of §2.2, shorthands applied last,
  `drawontop` → `Foreground`, `velocitychangewater` copied when absent, ×100
  accelerations, radians, default collision radius (whole-texture sprites are fixed up
  by the client from the texture size), plain sprites, sheets (`columns`, `rows`,
  `emptyframes`, frames row-major with integer cells), sub-emitters; prefabs without
  sprites are reported and kept. §3.1 emitter prefabs with document-order shorthands.
  The vanilla file loads with the §2.7 counts (ignored test `particles_install`).
- §3.2–§8 `crates/abyssal/src/view/particles/`: pool with limit (re-read every update,
  < 4 ignored, shrink keeps the low slots), priority replacement, swap removal with the
  skipped update, creation culling, initialisation in the order of §5 (one seeded
  `MtRandom` as the unsynced stream), update §6.1–§6.12, collision §7 with the
  coordinate quirks (positions in the original's hidden frame: Abyssal's sub-local
  coordinates plus the submarine's hidden position; the original's `Position` is
  world − hidden), emitters §3.2 (ray, rate, burst modes, initial delay, draw-order
  forwarding, scale and colour multipliers), sub-emitters §6.10, interpolation §8.1,
  draw parameters §8.2 (grow smoothstep, alpha² vertex colour), the eight level-less
  calls of §8.4 in creation-list order (newest first).
- Renderer (`abyssal-render` `WorldFrame::particles`): behind-subs alpha/additive into
  `background` before the back structures are composited, alpha water particles in
  hulls into the water copy, air particles into the scene after the copy, additive
  in-hull water particles into `final` after the front entities, and the two light-map
  groups (after the background lights; after the light volumes).
- `play --sub`: the update runs before every simulation tick, gap emission after it.
- §6.2 Abyssal attachment (`view/particles/attach.rs`): `Spawn`/`EmitCall::attach`,
  origin stored in the particle's frame, inherited by sub-emitted particles, mapped in
  `ParticleSystem::placed` (used by the draw lists); frame poses set by their owner
  (turrets: `view/weapons.rs`) and forgotten when no live particle uses them.

The level-background call is `draw.rs` `CALLS[8]` (2026-12-22).

§9.1 and §9.2: `view/body_particles.rs` (2026-12-22), from `HealthEvent::LimbHit`, `Imploded`,
`CharacterEvent::{Severed, Splash}`, `ItemContact::Splash` and `Simulation::bleeding_wounds`. The check
for prostheses when severing is left out.

Not yet: sources of §9 whose spec says so, `copyentity*` caller flags, parent entities,
the collision and hull-change callbacks (no callers), clearing on screen change (the
view is the only screen), §12.5 removed hulls (hulls are never removed yet; the client
indexes hulls by list position and would need the snapshot of rect, surface and
submarine described there), particle-count debug HUD.

Tests: `cargo test -p abyssal-content particles`, `cargo test -p abyssal --bin abyssal
particles` (§13.1–§13.8, pool, swap-removal skip, collision, emitters, sub-emitters,
draw filter table).

# Level objects and level triggers (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the decorative and
interactive objects scattered over a generated level (plants, rocks, vents, currents, spore
clouds, crystal shards, nests…): their prefab data, their placement by seed (generation stage
21 of `level-generation.md` §3.2, plus cave objects and mission nest objects), the **level
triggers** they carry (currents, damage zones, force fields, status effects, chained
triggers), their runtime update, damage, network state, and what the client does with them
(swing, scale pulse, lights, particles, sounds, sprite deformation, parallax drawing order).

Written in our own words from the reference source and the install's data; no code, comments
or code-only identifiers copied. XML element and attribute names and content identifiers are
data-format facts. "Derived" = follows from reading the source; nothing here has been compared
with the running game yet (§12).

Related: `level-generation.md` (stage order §3.2, conventions §1, cells and edges §10.3–§10.4,
positions of interest §25, start/end and "close to start" §25, sea floor wall §22),
`level-ruins-wrecks.md` (ruins, wrecks, beacon stations — the other half of the level
contents), `random.md` (streams §3.1, helpers §3.3–§3.5), `misc-item-components.md` §3 (the
trigger **component** on items, which shares the triggerer tests and effect/attack helpers
with level triggers; reused, not repeated), `conditionals.md` (§1 `<Conditional>` lists),
`status-effects.md`, `attacks-and-explosions.md` (§5.1 damage to a damageable, §6.4 level
objects), `physics.md` (§2 categories, §3.1–§3.2 body shapes from XML, §6.2 contact events,
§6.6 capped force helper), `sonar-level-content.md` (LV-7–LV-9 and §3.3–§3.5: what the sonar
reads), `particles.md` (§3 emitters), `world-audio.md` (§5 round sounds), `world-rendering.md`
(§3.2 pass order, §3.4 level background, §4.1 light parameters), `character-rendering.md`
(§6 deformable sprites and their deformations, §6.9 noise map), `camera.md` (§3.4 shake and
the direct noise function), `content-packages.md` (§5.2 overrides and `<Clear>`).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `L/` =
`Libraries/BarotraumaLibs/BarotraumaCore/`, `X/` = `Libraries/XNATypes/` (MIT).

## Sources

- `S/Map/Levels/LevelObjects/LevelObjectPrefab.cs`, `C/Map/Levels/LevelObjects/LevelObjectPrefab.cs`
  (attributes, child elements, trigger-indexed lights/emitters/sounds, override properties,
  commonness lookup; the client `Save` is editor-only)
- `S/Map/Levels/LevelObjects/LevelObjectManager.cs`, `C/Map/Levels/LevelObjects/LevelObjectManager.cs`
  (placement, spawn positions, nest objects, grid, update, network event, visible lists,
  drawing)
- `S/Map/Levels/LevelObjects/LevelObject.cs`, `C/Map/Levels/LevelObjects/LevelObject.cs`
  (construction, damage, client update, sounds, deformation push, network read)
- `S/Map/Levels/LevelObjects/LevelTrigger.cs`, `C/Map/Levels/LevelObjects/LevelTrigger.cs`
- `S/ContentManagement/ContentFile/LevelObjectPrefabsFile.cs` (root names; generic prefab file
  rules)
- `S/Map/Levels/Level.cs` (stage 21 call, `Update`, `IsCloseToStart/End`, `GetAllCells`,
  `Remove`), `C/Map/Levels/LevelRenderer.cs` (draw calls, water flow sum), `C/Map/Levels/Level.cs`
  (texture reload only)
- `S/ProcGen/PerlinNoise.cs` (direct noise and the cached noise map used by clustering)
- `S/ProcGen/VoronoiElements.cs` (edge centre, normal, flags)
- `S/Events/Missions/NestMission.cs` (the only caller of nest placement; call site only)
- `S/Map/Submarine.cs` (`AttemptBallastFloraInfection`, entry checks only)
- `S/Map/Explosion.cs` (level object damage call site only)
- `S/Physics/PhysicsBody.cs` (force/impulse helpers, used as in `physics.md` §6.6)
- `C/Particles/ParticleEmitter.cs` (`CalculateParticleBounds`), `C/Particles/ParticlePrefab.cs`
  (end position and end size)
- `C/SpriteDeformations/PositionalDeformation.cs` (the push used by level triggers)
- `S/Networking/NetConfig.cs` (`LevelObjectUpdateInterval`, `MaxPhysicsBodyVelocity`)
- `S/Items/Components/Machines/Sonar.cs` (constant only), `C/Items/Components/Machines/Sonar.cs`
  (object query call site)
- `L/Utils/MathUtils.cs` (`Alignment` flags, `VectorToAngle`, `NearlyEqual`),
  `X/Color.cs` (`Lerp` clamps), `L/Extensions/ColorExtensions.cs` (`Multiply`)
- Install data (read only, numbers and names only): `Content/ContentPackages/Vanilla.xml`
  (14 `LevelObjectPrefabs` files), all files under `Content/Map/Biomes/**/*Object*.xml`
  (99 prefabs), `Content/Map/Biomes/CaveGenerationParameters.xml` (cave identifiers)

---

## 1. Scope and conventions

- Coordinates, rectangles, arithmetic, random notation (`R`, `Rf`, `I`, `V`, `Pick`, `WPick`,
  `Reset`), list-order rules and "nearly equal" are those of `level-generation.md` §1.
  Level world space is display units, **Y up**.
- All placement draws are on the **synced** stream; the trigger timers and the client
  presentation draw from the **unsynced** stream (marked).
- "Authority" = single player or server. "[client]" = only in the client build (also single
  player); "[server]" = only on a multiplayer server.
- A **level object** is not an entity (no entity id). The **object manager** that owns them is
  an entity (id order: `level-generation.md` §26 item 2) and is the target of the network
  events of §7.
- Physics bodies of objects and triggers are static bodies in the level's world (not in any
  submarine).

---

## 2. Data: `LevelObjectPrefabs` files

### 2.1 Files and prefab elements

Content type `LevelObjectPrefabs`. The root element is either the plural container
`levelobjects` (case-insensitive) holding prefab elements, a single prefab element, or the
`Override` / `Clear` forms of `content-packages.md` §5.2 (base definitions, overrides,
duplicate errors and clearing as described there).

- **Every child element is one prefab, whatever its element name** (vanilla uses names such as
  `EdgeChunks`, `exampleplants`, `sonarflora2`). The element name is not data.
- Identifier: the `identifier` attribute; when missing, the element name is used and a warning
  is logged.
- Each prefab gets a 32-bit numeric id from its identifier (`xml-reading.md` §4.8); sorted
  picks use it.
- **No variants**: `variantof`/`inherit` are not supported for level objects (an attribute
  named `variantof` is simply ignored; the vanilla data even carries a comment saying so).

### 2.2 Prefab attributes

Read with the default-then-attribute order of `xml-reading.md` §2 (case-insensitive names).

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `minsize`, `maxsize` | float | 1, 1 | Scale range; scale = `Rf(minsize, maxsize)` (§4.6). |
| `alignment` | `Alignment` flags | Top, Bottom, Left, Right | Which kinds of surface the object may sit on (§2.7). |
| `spawnpos` | spawn position flags | `Wall` | Where it may spawn (§2.7). |
| `maxcount` | int | 10000 | Cap per level (main loop), per cave (cave loop), per level (nest loop) — §4.4–§4.9. |
| `depthrange` | Vector2 | 0, 1 | Depth (z) range; z = `Rf(x, y)`. z ≤ … decides the drawing layer and parallax (§6.5). |
| `fadeoutdepth` | float | 3000 | Depth at which the sprite colour reaches the background tint (§6.5). |
| `clusteringamount` | float | 0 | Exponent of the clustering noise (§4.3); 0 = no clustering. |
| `clusteringgroup` | float | 0 | Where the per-prefab noise term is sampled (§4.3). |
| `randomoffset` | Vector2 | 0, 0 | Range of an offset along the surface normal (§4.6). |
| `alignwithsurface` | bool | false | Rotate to the surface normal (§4.6). |
| `allowatstart`, `allowatend` | bool | true | Allow within 20 % of the level width of the start/end path (§4.4). |
| `minsurfacewidth` | float | see below | Minimum spawn edge length and the margin kept from the edge ends (§4.6). |
| `randomrotation` | Vector2 (degrees) | 0, 0 | Range added to the rotation; stored in radians (degrees × π/180 in float). |
| `swingamount` | float (degrees) | 0 | Swing amplitude, stored in radians. |
| `swingfrequency` | float | 0 | Swing phase speed (rad/s). |
| `scaleoscillation` | Vector2 | 0, 0 | Relative scale pulse per axis. |
| `scaleoscillationfrequency` | float | 0 | Pulse phase speed (rad/s). |
| `commonness` | float | 1 | Base weight (§2.6). |
| `sonardisruption` | float | 0 | Read by the sonar (`sonar-level-content.md` LV-8). |
| `takelevelwalldamage` | bool | false | Weapons that damage level walls damage the object (§5.7). |
| `hidewhenbroken` | bool | false | Hidden and skipped once health ≤ 0. |
| `health` | float | 100 | Starting health. |
| `spritecolor` | Color | white (1,1,1,1) | Sprite tint (§6.5). |

`minsurfacewidth` default: when the attribute is **absent**, after loading: if the prefab has
sprites, `first sprite width × maxsize × 0.8`; then, if it has a deformable sprite, the larger
of that and `deformable sprite width × maxsize × 0.8`; if neither exists it stays 0. (A present
attribute, even `0`, is kept.)

### 2.3 Child elements and the load walk

The prefab's element is walked **twice**, children in document order, element names matched
case-insensitively.

**First walk** (sprites only):
- `sprite`: a sprite (lazy texture loading) appended to the sprite list. If it has a child
  `PhysicsBody` or `Body` (exact case `PhysicsBody`, `Body`, `physicsbody` or `body` are
  accepted), that element is remembered as this sprite's body element.
- `deformablesprite`: becomes the deformable sprite (a later one replaces an earlier one).

**Second walk**:
- `overridecommonness`: `leveltype` (identifier, default empty) → `commonness` (float, default
  1). The first entry for a level type wins; later duplicates are ignored.
- `leveltrigger` or `trigger`: appends an empty slot to the override-properties list, appends
  the element to the trigger element list, then **walks the trigger element with both walks
  again** (recursively), with "current trigger index" = this trigger's index. Consequences
  (reproduce):
  - `sprite` / `deformablesprite` children inside a trigger are added to / replace **the
    prefab's own** sprite list / deformable sprite (they are not trigger-specific);
  - nested triggers are appended after their parent (parents always precede children);
  - `childobject`, `overridecommonness` inside triggers count like top-level ones.
- Identifiers keep their spaces: vanilla has a prefab whose identifier ends in one, so the child
  objects that name it without the space do not exist in the original either (confirmed: with the
  space trimmed, the ids of a recorded round shift).
- `childobject`: `names` (string list, comma-separated, entries trimmed; default empty),
  `mincount` (int, default 1), `maxcount` (int, default 1; stored as max(maxcount, mincount)).
- `overrideproperties`: a complete secondary prefab built from this element (same attribute
  table, same walks; its identifier is `<prefab identifier>-<n>` with n counting override
  elements of this prefab from 0). It is stored in the override slot of the **most recently
  appended trigger** (§2.5). If it has neither sprites nor a deformable sprite it shares the
  owner's sprite list and deformable sprite **as they are at that moment** of the walk.
  An `overrideproperties` element before any trigger has no slot (index −1): the original
  throws during loading (error, package refused per `content-packages.md` §6); Abyssal reports
  it the same way.
- `body` or `physicsbody`: the prefab's body element; "body trigger index" = the current
  trigger index (−1 at the top level). A later one replaces an earlier one.

**Client walk** ([client] presentation data; same element tree, recursing into
`leveltrigger`/`trigger` with that trigger's index, −1 at the top level):
- `lightsource`: light parameters (`world-rendering.md` §4.1) + trigger index.
- `particleemitter`: an emitter prefab (`particles.md` §3.1) + trigger index + `position`
  (Vector2, default 0,0; object-local, display units).
- `sound`: a round sound element (`world-audio.md` §5.1) + `position` (Vector2, default 0,0) +
  trigger index.
- `deformablesprite`: every child element that names a known deformation type becomes a
  deformation parameter set (`character-rendering.md` §6.3); unknown ones are dropped.
- Not walked: `overrideproperties` content (an override's own lights/emitters/sounds are never
  used), `sprite`.

Other child elements are ignored.

### 2.4 Trigger-indexed presentation

Every light, emitter and sound carries the index of the trigger element it was declared in
(−1 = declared outside any trigger). On an object (§6.1) index −1 means "always on"; any other
index binds it to that trigger: it runs only while the trigger is triggered (§5.3).

### 2.5 Override properties

The override list has exactly one slot per trigger (in trigger order); a slot is empty unless
the trigger element contains an `overrideproperties` child. While trigger i is triggered, the
object's **active prefab** is the override in slot i (§5.1). The active prefab is consulted for:
sprite list (when it has sprites), deformable sprite, swing and scale-pulse parameters,
deformations' host checks, sonar disruption (through LV-8). Everything else (placement data,
health, damage, colour, fade depth, triggers, lights, sounds, emitters) always comes from the
base prefab.

### 2.6 Commonness lookup

- **Level** (main loop, §4.4): the override for the level's generation parameter identifier,
  else (only if the parameter set has an old identifier) the override for that old identifier,
  else the override for the biome identifier, else `commonness`. Identifiers compare
  case-insensitively.
- **Cave** (cave loop §4.5, nest loop §4.9): the override for the cave parameter identifier;
  when there is none: 0 in the cave loop ("cave-specific override required"), `commonness` in
  the nest loop.

### 2.7 Enumerations

**Spawn position flags** (`spawnpos`; .NET flag-enum parsing: names case-sensitive,
comma-separated, white space around commas allowed, numeric values accepted):
`None` 0, `MainPathWall` 1, `SidePathWall` 2, `CaveWall` 4, `NestWall` 8, `RuinWall` 16,
`SeaFloor` 32, `MainPath` 64, `LevelStart` 128, `LevelEnd` 256, `OutpostWall` 512;
`Wall` = MainPathWall | SidePathWall | CaveWall (7).

**Alignment flags** (`L/Utils/MathUtils.cs`): `CenterX` 1, `Left` 2, `Right` 4, `CenterY` 8,
`Top` 16, `Bottom` 32; named combinations `TopLeft`, `TopCenter`, `TopRight`, `CenterLeft`,
`Center`, `CenterRight`, `BottomLeft`, `BottomCenter`, `BottomRight`; `Any` = all six (63).
Default for prefabs = Top | Bottom | Left | Right (54).

"Prefab flags contain T" below is the flag test "(prefab value AND T) = T"; note that for the
composite `Wall` value this requires **all three** of its bits (§4.2).

### 2.8 Vanilla survey (1.15.40.0, numbers only)

14 files, 99 prefabs. `spawnpos` values: `Wall, RuinWall` 31; `MainPathWall,SidePathWall` 14;
`Wall` 12; `Wall, RuinWall, OutpostWall` 13; `MainPathWall,SidePathWall,OutpostWall` 9;
`SeaFloor` 5; `MainPath` 4; `Wall,OutpostWall` 4; `None` 3 (the sonar flora branches, used only
as child objects); `CaveWall` 2; `NestWall` 1; one with `LevelStart, LevelEnd`. Alignment
`TopLeft, BottomRight` (= Top|Bottom|Left|Right) on 80, `Bottom` 12, `Top` 5. Clustering is
used by 16 prefabs (amount 3–6). Child objects: 29 entries (bushes, sonar flora branches with
three allowed names, roots, claws). Triggers: 31 top-level, nested triggers in vents;
force modes `Acceleration` 13 and `LimitVelocity` 8; `triggeredby` values `Submarine`,
`Human`, `Character`, `Submarine, Character`, `Character, Submarine, OtherTrigger`;
`networksyncing` on 10; `staytriggereddelay` 5/120/10 000 000; `triggeronce` on 7 (crystal
and ice shards, mushroom bulbs); `sensor="false"` on 3 (crystal/ice shards: solid to humans);
`globalforcedecreaseinterval` 60/80 on the four main-path water currents;
`forcefluctuationstrength` up to **2.0** (main-path currents; see §5.3 quirk);
`infectidentifier` `ballastflora` on 2; `triggerothersdistance` 2000 with tags `sonarflora`.
Bodies (`body`/`physicsbody`): none in vanilla. Sounds: 30 (ranges 500–20 000).

---

## 3. Level triggers: data

### 3.1 Element

A `<trigger>` or `<leveltrigger>` element inside a prefab (any depth). Attributes (case-
insensitive names):

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `position` | Vector2 | 0,0 | Offset from the object, × object scale, rotated with the object (§4.7). |
| `radius`, `width`, `height` | float | — | If **any** of the three is present, the trigger has a body (§3.3); otherwise it has none (it can still be triggered by other triggers or randomly). |
| `sensor` | bool | true | false → a solid body. |
| `triggeredby` | flags or species/group | `Character` | §3.4. |
| `force` | float or `x,y` | 0 | A value containing a comma is read as a Vector2, otherwise as a float x with y = 0. Rotated with the trigger (§4.7). In sim units per the force mode. |
| `forcemode` | `Force`, `Acceleration`, `Impulse`, `LimitVelocity` | `Force` | Case-sensitive enum parse; an invalid value logs an error and leaves `Force`. |
| `forcefalloff` | bool | true | Scale by the distance factor (§5.4). |
| `forcevelocitylimit` | float (display units/s) | float max | Stored ÷ 100 (sim). |
| `forcefluctuationinterval` | float (s) | 0.01 | |
| `forcefluctuationstrength` | float | 0 | Stored as max(value, 0); **not** capped at 1. |
| `globalforcedecreaseinterval` | float (s) | 0 | §5.3. |
| `staytriggereddelay` | float (s) | 0 | §5.3. |
| `randomtriggerinterval` | float (s) | 0 | §5.3. |
| `randomtriggerprobability` | float | 0 | §5.3. |
| `triggeronce` | bool | false | §5.3. |
| `networksyncing` | bool | false | Server sends fluctuation / stay timer; clients do not compute them (§5.3, §7). |
| `camerashake` | float | 0 | Shake applied while the controlled character or its sub is a triggerer (§5.4). |
| `infectidentifier` | identifier | empty | Ballast flora infection of submarine triggerers (§5.4). |
| `infectionchance` | float | 0.05 | |
| `triggerothersdistance` | float | 0 | Range in which this trigger, when it starts, triggers others (§5.5). |
| `tags` | string list | empty | Lower-cased invariantly; used by other triggers' tag filters. |
| `allowedothertriggertags` | string list | empty | Read only when `triggeredby` contains `OtherTrigger`; lower-cased. |
| `comparison` / conditionals | — | — | `<Conditional>` children and the combination operator, loaded as in `conditionals.md` §1. |

Children: `statuseffect` (a status effect, `status-effects.md`), `attack` or `damage` (an
attack, `attacks-and-explosions.md`). Unless `triggeronce`, every affliction strength of each
attack is multiplied by the fixed step 1/60 at load (same rule as `misc-item-components.md`
§3.1), so per-tick application totals the stated strength per second. Other children belong to
the prefab walk (§2.3) and are not trigger data.

At construction two **unsynced** draws are made, in this order: fluctuation timer =
`Rf(0, forcefluctuationinterval)`, random-trigger timer = `Rf(0, randomtriggerinterval)`.
The current fluctuation starts at 1, the stay timer at 0.

### 3.2 Derived force vector

Force vector F = the unrotated force rotated by the **negated body rotation**: with body
rotation β, c = cos(−β), s = sin(−β) (single precision from double), F = (c·fx + s·fy,
−s·fx + c·fy). A trigger without a body has rotation 0, so F = the unrotated force. Since the
body rotation is the negated object rotation (§4.7), F is the force rotated by −θ for object
rotation θ (the same turn as the trigger offset).

### 3.3 Body

When present: a game physics body built from the element exactly like an item `<Body>`
(`physics.md` §3.1–§3.2: shape from radius/width/height × object scale, density and friction
attributes), then: collision category **Level**; collides with the categories of §3.4; sensor
per `sensor`; **static**; placed at the trigger position (sim units) with rotation = −object
rotation. The body's user data is the **level object** (so projectile hits on a solid trigger
body reach the object, `attacks-and-explosions.md` §6.4).

**Collider radius** (display units) = 100 × max(body radius, body width ÷ 2, body height ÷ 2)
(sim units, after scaling). Used by the distance factor (§5.4), the sonar (LV-8/LV-9) and the
water flow (§5.6).

### 3.4 `triggeredby`

Parsed as the flag set `Human` 1, `Creature` 2, `Character` 3, `Submarine` 4, `Item` 8,
`OtherTrigger` 16 (.NET flag-enum parsing as in §2.7). If that fails: if any character prefab
matches the text as species name or group (case-insensitive identifier), the trigger reacts to
`Character` (both humans and creatures) restricted to that species/group; otherwise an error
is logged and the set is empty (the trigger reacts to nothing).

Body collision mask from the set: characters if `Human` or `Creature`; items **and
projectiles** if `Item`; walls (submarine bodies) if `Submarine`; nothing else. (This mask
replaces the initial mask of characters, items, projectiles and walls.)

---

## 4. Placement (generation stage 21)

Called after the `TopAndBottom` check value, right after a **Reset** (`level-generation.md`
§23 step 5), with amount = the parameter set's `LevelObjectAmount` (default 1000). Followed by
`Check(PlaceLevelObjects)`. Inputs: the level after stages 1–20 (final cells and grid, sea floor
wall, ruins, outposts, wrecks and beacon station already placed, positions of interest, start
and end positions after the swap/override of §23 steps 1–2).

### 4.1 Object grid

A 2-D array of buckets, `W ÷ 2000` columns × `(H − BottomPos) ÷ 2000` rows (integer
division; `BottomPos` is the level's bottom, ≤ 0). Bucket (i, j) covers x ∈ [2000 i,
2000(i+1)) and y − BottomPos ∈ [2000 j, 2000(j+1)). Buckets start empty (no list).

### 4.2 Spawn positions

A spawn position has: a source edge (two float points P1, P2), a normal, a list of spawn
position types, an alignment, a length, and a noise value (§4.3). Construction rule:

- normal := (0, 1) if the given normal nearly equals zero (vector near-equality of
  `level-generation.md` §1), else the given normal normalized;
- if the type list contains `MainPath`, `LevelStart` or `LevelEnd`: length := **1000**,
  normal := **zero**, alignment := `Any`;
- otherwise alignment := the given alignment, length := |P1 − P2| (float).

The available list is built in this order:

1. **Level wall edges**: the cells of "all cells" (`level-generation.md` §10.4: buckets x
   outer, y inner), each cell's edges in order. Skip an edge unless it is solid, not outside
   the level, and **not** next to a cave. Normal = the edge normal relative to that cell
   (§10.3). Alignment from the raw normal n: n.y < −0.5 → `Bottom`; else n.y > 0.5 → `Top`;
   else n.x < −0.5 → `Left`; else n.x > 0.5 → `Right`; else none (0). Types: `Wall` (the
   composite 7), plus `MainPathWall` if the edge is next to the main path, plus
   `SidePathWall` if next to a side path. An edge shared by two solid cells (rare) yields one
   position per cell.
2. **Sea floor**: the cells of the sea floor wall (`level-generation.md` §22) with the same
   edge rule (only the top edges are solid), types [`SeaFloor`].
3. **Ruin and outpost walls**: every wall structure in the structure list (creation order)
   that has a body and is not hidden, belonging to a ruin's submarine (type `RuinWall`) or
   else to a submarine of type Outpost (type `OutpostWall`); structures of other subs
   (player sub, wrecks, beacon) are skipped. With R = the structure's world rectangle
   (Y = top) and c its world centre:
   - horizontal structure: test "a hull contains c + (0, 64)" (above) and "c − (0, 64)"
     (below) — any submarine's hull, world coordinates, edges inclusive. Both → skip. Edge
     (R.x0, c.y) → (R.x1, c.y). If a hull is below: normal (0, 1), alignment **`Bottom`**;
     else normal (0, −1), alignment **`Top`**.
   - vertical structure: hulls at c ± (64, 0). Both → skip. Edge (c.x, R.top) →
     (c.x, R.top − R.height). If a hull is to the left: normal (1, 0), alignment `Left`;
     else normal (−1, 0), alignment `Right`.
   (Quirk: these alignments name the side the hull is on, the opposite of the level-cell
   convention where `Top` means the outward normal points up. Reproduce.)
4. **Main and side path points**: every position of interest (list order) of type main path or
   side path: edge p → p + (1, 0), normal (0, 1), types [`MainPath`] (both kinds), alignment
   `Top` (overridden to `Any` by the rule above).
5. **Level start**: edge (start − (1, 0)) → (start + (1, 0)), normal (0, −1), [`LevelStart`].
6. **Level end**: the same at the end position, [`LevelEnd`].

### 4.3 Spawn weight (clustering)

Each spawn position computes once, from P1 (float):
noise value N = (float)( Pn(P1.x ÷ 10000, P1.y ÷ 10000, 0.5) + Pn(P1.x ÷ 20000,
P1.y ÷ 20000, 0.5) ), the divisions in **float**, widened to double, the sum in double and
rounded to float once. Pn is the direct noise of `perlin-noise.md` §1 (truncation toward
zero; level y is negative on sea floor and abyss walls, where Pn is far outside [0, 1] and
can be negative).

Weight of position s for prefab p:
- clustering amount ≤ 0: weight = length;
- else: g = M(c, c × 0.3) with c = the prefab's clustering group (float product), M = the
  cached noise map (`character-rendering.md` §6.9, sampled exactly as described there);
  t = (N + g) float remainder 1 (sign of the dividend: t is negative when N + g < 0, which
  happens for negative coordinates, §1 of `perlin-noise.md`);
  weight = length × (float)(t ^ amount) (power in double; a negative t with a non-integer
  amount gives NaN, which the weighted pick then handles as `random.md` §3.5 describes —
  reproduce, do not clamp).

The map M must reproduce the original's table **bit for bit** (`perlin-noise.md` §3),
because these weights feed a weighted pick.

### 4.4 Main loop

1. Available prefabs := all active level object prefabs sorted by numeric id ascending.
2. Two caches start empty: per prefab, its suitable spawn positions and their weights.
3. Repeat `amount` times:
   1. **Prefab pick**: if the sum of the level commonness (§2.6) over the available prefabs
      (accumulated in double, rounded to float once) is ≤ 0 → nothing this iteration (no
      draw), continue. Else `WPick(available, commonness)` (`random.md` §3.5, 1 draw; the list
      is already in id order).
   2. If the prefab has no cache entry yet: allow-at-start and allow-at-end from the prefab; in
      a **PvP** game both become (allow-at-start AND allow-at-end). Suitable = the available
      spawn positions (list order) such that: any of the position's types is contained in
      the prefab's `spawnpos` flags (§2.7 test), length ≥ `minsurfacewidth`, (allow at start
      or the edge centre is not close to the start, `level-generation.md` §25, distance
      W × 0.2 in float, centre truncated to integers), the same for the end, and (alignment
      is `Any` or the prefab alignment contains the position's alignment — an alignment of 0
      always passes). Weights = §4.3, in that order. Both are cached for the rest of the loop.
   3. **Position pick**: `WPick(suitable, weights)` (no sorting; 1 draw, none if the list is
      empty). If none was picked and the prefab's `spawnpos` is not exactly `None` → continue
      (the iteration is used up).
   4. Place the object (§4.6).
   5. If `maxcount` < `amount` and the number of placed objects **whose prefab is this
      prefab** (any loop, child objects included when they use the same prefab) is ≥
      `maxcount`: remove the prefab from the available list.

Composite flag consequence: a generic wall edge carries the type `Wall` (= all three wall bits)
plus possibly `MainPathWall`/`SidePathWall`. A prefab with `MainPathWall,SidePathWall` (no
`CaveWall`) therefore never matches the `Wall` entry and can only use edges next to the main or
a side path; a prefab with `Wall` matches every listed wall edge.

### 4.5 Cave loop

After the main loop, for each cave in the level's cave list (abyss caves included):

1. Available := prefabs whose `spawnpos` contains `CaveWall` (so every `Wall` prefab), sorted
   by numeric id. The caches are cleared.
2. Cave wall cells: for every cell of every tunnel of the cave (tunnel order, cell order,
   repeats included), every edge next to a cave: append its cell 1 if that is Solid, then its
   cell 2 if Solid. Remove duplicates keeping the first occurrence.
3. Spawn positions: those cells with the edge rule of §4.2 item 1 except that an edge is used
   only if it **is** next to a cave; types [`CaveWall`, `CaveWall`] (the second entry is a
   harmless duplicate).
4. Repeat the cave parameter set's `LevelObjectAmount` times (`level-generation.md` §2.5,
   default 50):
   1. prefab pick as §4.4 step 3.1 with the **cave** commonness (cave-specific override
      required, §2.6);
   2. suitable positions (cached per prefab for this cave): length ≥ `minsurfacewidth` and the
      alignment test — **no spawn-type test and no start/end test**;
   3. position pick and "none" rule as §4.4;
   4. place the object with parent cave = this cave (§4.6);
   5. MaxCount rule (quirk: compares with the **main** amount): if the main `amount` >
      `maxcount` and the total number of placed objects > `maxcount`: count the objects of
      this prefab whose parent cave is this cave, stopping at `maxcount`; if the count reached
      `maxcount`, remove the prefab from this cave's available list.

### 4.6 Placing one object

Inputs: prefab, spawn position s (or none), optional parent cave. Draw order (all synced):

1. Rotation r := 0; if `alignwithsurface` and s exists and |s.normal|² > 0.001:
   r := atan2(s.normal.x, s.normal.y) (single precision `atan2(y = normal.x, x = normal.y)`).
   r += `Rf(rotmin, rotmax)` (radians; **always drawn**).
2. Position:
   - no s: (`Rf(0, W)`, `Rf(0, H)`) — x drawn first;
   - else: edge direction e = (P1 − P2) ÷ length (vector divided by the float length, as one
     reciprocal multiply, `level-generation.md` §1); position = P2 + e ×
     `Rf(minsurfacewidth ÷ 2, length − minsurfacewidth ÷ 2)`.
     (For main path / start / end positions the length is the nominal 1000 while |P1 − P2| is
     1 or 2, so the object lands within 1–2 px of the point.)
3. Offset: only if `randomoffset.x` or `.y` is not nearly 0: direction = s.normal if
   |s.normal|² > 0.001, else `Rand.Vector(1)` (1 draw, `random.md` §3.3); position +=
   direction × `Rf(offset.x, offset.y)`. With no s the original dereferences the missing
   position and throws (generation fails); Abyssal reports an error and skips the offset
   (the original never gets past this point, so there is no parity to keep).
4. Depth z := `Rf(depthmin, depthmax)`, then scale := `Rf(minsize, maxsize)` (argument
   evaluation order: z before scale).
5. Create the object (§4.7) with (prefab, (position, z), scale, r), register it (§4.8), set its
   parent cave.
6. **Child objects**, for each `childobject` entry in order:
   1. count := `R(mincount, maxcount + 1)`;
   2. count times: candidates = the active level object prefabs whose identifier **text**
      equals one of the entry's names (ordinal, case-sensitive comparison of the stored
      identifier text); n = number of candidates. If n = 0: **no draw**, nothing. Else index
      := `R(0, n)` and the child prefab = the candidate at that index in collection order.
      **Collection order**: the original enumerates its prefab dictionary unsorted, whose
      order is the per-process string hash (not stable, may differ between server and client;
      vanilla sonar flora has three candidate branches). Abyssal: numeric-id order
      (`level-generation.md` §1 convention). The draw count is the same either way.
   3. child position = parent position + e × `Rf(−0.5, 0.5)` × `minsurfacewidth` (the
      parent's e, = (1, 0) when there was no spawn position; product order: e × draw first,
      then × width);
   4. child z := `Rf(child depthmin, depthmax)`, child scale := `Rf(child minsize, maxsize)`,
      child rotation := parent r + `Rf(child rotmin, child rotmax)`, drawn in that order;
   5. create, register, set the same parent cave. Child objects do not get their own children.

### 4.7 Creating an object

Given prefab P, position (x, y, z), scale k, rotation θ:

1. Active prefab := P; health := P's `health`.
2. **Sprite index**: if P has sprites, `I(sprite count)` (synced, 1 draw); else −1.
3. Body: if the chosen sprite has its own body element, that body; else P's body element if
   any; else none. A body is created at (x, y) (sim units) × scale k like an item body, then
   transformed to rotation −θ without contact processing, made **static**, category **Level**,
   colliding with walls and characters (plus projectiles when `takelevelwalldamage`); user
   data = the object.
4. **Triggers**, one per trigger element in list order: offset = `position` × k; if θ ≠ 0,
   rotated by −θ: with c = cos θ, s = sin θ (single precision from double),
   offset' = (c·ox + s·oy, −s·ox + c·oy). The trigger is built (§3) at (x, y) + offset' with
   body rotation −θ and scale k (its two unsynced timer draws happen here). Its body's user
   data is the object. If the element's parent element is another trigger element, the
   trigger's **parent trigger** is that earlier trigger.
5. If the sprite index is −1: for each override in slot order, the first one with sprites gives
   index := `I(its sprite count)` (synced, 1 draw); stop there.
6. "Needs update" := it has triggers, or P's body trigger index > −1 (objects that only take
   damage but have no triggers are not updated, §9).
7. [client] presentation setup (§6.1) — no synced draws.

The **current sprite**: of the active prefab if it has sprites, else of P; none if the index is
−1 or that list is empty; else entry (index mod count).

### 4.8 Registering an object

1. Each trigger gets the manager's "object triggered" hook (§5.5).
2. **Bounds** for the grid: sprite = the current sprite, else the deformable sprite's sprite,
   else none.
   - With a sprite of size (w, h): half = (w, h) × k ÷ 2; corners (−hx, −hy), (−hx, hy),
     (hx, hy), (hx, −hy); pivot = origin × k − half with its x negated; pivot and corners are
     rotated by −θ (double cos/sin of the float angle, results rounded to float) and the
     corners moved by (x, y) + pivot.
   - Without a sprite the four corners stay at the **world origin** (0, 0) (quirk: not at the
     object position). Such an object's box therefore stretches from about the origin to
     its trigger bodies / particle bounds, so it is inserted into every bucket between
     column 0 / the row of y = 0 and its own bucket (vanilla: the sprite-less current and
     spore objects). It then shows up in queries (§5.8) and in visible lists (§6.4, so its
     emitters and sounds are updated) whenever the camera or query point is anywhere in
     that span. Reproduce.
   - minX = min corner x − z, maxX = max corner x + z, minY = min corner y − z − BottomPos,
     maxY = max corner y + z − BottomPos (z widens the box by the depth).
   - Each trigger body's fixtures: the fixture AABB (sim → × 100) widens the box (y minus
     BottomPos).
   - [client] each particle emitter: its particle bounds (below) widen the box.
3. Append to the object list; to the update list if it needs updates.
4. **Depth jitter**: z += ((minX + minY) float remainder 100) × 0.00001 (float).
5. Bucket range: x from floor(minX ÷ 2000) to floor(maxX ÷ 2000); y likewise. If the x range
   is entirely left of 0 or starts at/after the column count, stop (not in the grid); same for
   y. Clamp the ranges into the grid. In every covered bucket insert the object **before the
   first entry whose z is ≥ the new z** (ascending z; equal z: the newer one goes first).

[client] **Particle bounds** of one emitter at the object position p: start from the integer
point (trunc p.x, trunc p.y) as both corners; if the emitter's particle prefab exists: for
angle a from the emitter's min angle to max angle in float steps of 0.1 rad (inclusive while ≤
max): velocity = (cos a, sin a) × max velocity; end = p + velocity × lifetime + 0.5 ×
(velocity change, display) × lifetime²; end size = max start size + 0.5 × max size change ×
lifetime²; sprite extent = the largest of (frame or sprite width × end size x, height × end
size y) over the prefab's sprites; grow the corners to include end ± (max distance + extent ÷
2) (each bound truncated to int). The result is a rectangle (x0, y0, x1 − x0, y1 − y0).
Consequence: client and server grids can differ (§9).

### 4.9 Nest objects (mission hook)

Called by a nest mission (missions spec) with (level, cave, nest position q, radius ρ, amount):

1. **Reseed** the synced streams with `SH(level seed)` (`random.md` §6.1).
2. Available := prefabs whose `spawnpos` contains `NestWall`, sorted by numeric id; fresh
   caches.
3. Wall cells: as §4.5 step 2 but only edges next to a cave whose segment (points truncated to
   integers) is within ρ of q (squared integer-point distance ≤ ρ², `level-generation.md`
   §5.4); spawn positions as §4.5 step 3 (`CaveWall` types).
4. `amount` times: prefab pick with the cave commonness **falling back to `commonness`**
   (§2.6); suitable = length and alignment tests; position pick; "none" rule; place the object
   **without** parent cave (§4.6); then if the number of placed objects of this prefab (whole
   level) ≥ `maxcount`, remove it from the available list (no "maxcount < amount" guard).

The objects join the same lists and grid; their draws continue the reseeded stream.

### 4.10 Draw summary (stage 21, synced)

Per main-loop iteration: prefab `WPick` (unless total ≤ 0) → position `WPick` (unless no
candidates) → [placement: rotation `Rf` → position `Rf` or two `Rf` → (offset: maybe
`Vector` + `Rf`) → z `Rf` → scale `Rf` → sprite `I` (if sprites) → override sprite `I`
(rare) → per child entry: count `R`, per child: (`R` if candidates) → `Rf` → z `Rf` → scale
`Rf` → rotation `Rf` → sprite `I`…]. Then the same per cave. Nothing else draws from the synced
stream in this stage; trigger timers and client setup are unsynced.

---

## 5. Runtime

### 5.1 Manager update (once per tick, level step of `game-loop.md` §2.2)

1. Global force-decrease timer += dt; above 1 000 000 it resets to 0.
2. For each object in the update list, in order:
   1. [server] network timer −= dt; if the object needs syncing (§7) and the timer ≤ 0: queue
      the object event, clear the "needs syncing" flags, timer := 0.5 s.
   2. If `hidewhenbroken` and health ≤ 0 → next object.
   3. Active prefab := base prefab; for each trigger i in order: update it (§5.3); then if it
      is triggered (§5.3) and override slot i is filled, active prefab := that override (the
      last triggered one wins).
   4. If the object has a body and the body trigger index ≥ 0: body enabled := that trigger is
      triggered.
3. [client] presentation update (§6.2).

### 5.2 Contacts

- **Begin** (physics contact callback, `physics.md` §6.2): the other body's owner = an entity
  as user data, a limb's character (severed limbs → none), or a submarine body's submarine;
  none → the contact is **disabled** (returns "no collision"). The owner must pass the
  level-trigger acceptance test: the shared test of `misc-item-components.md` §3.3 (species/
  group filter, human/creature flag, item flag, submarine flag, `<Conditional>`s on entities
  that have properties) with one difference: instead of a same-submarine check, characters and
  items must be **outside** (no current hull). Failing → contact disabled. Passing → if the
  entity is not yet a triggerer: if the trigger is not currently triggered, fire the "object
  triggered" hook (§5.5) **before** adding; remember the entity's world position at entry;
  add it. The contact stays enabled (matters for solid triggers).
- **End**: as `misc-item-components.md` §3.3 (disabled/removed characters leave at once;
  otherwise the entity leaves unless another fixture pair of the trigger and that entity still
  touches); leaving forgets the entry position.

### 5.3 Trigger update

"Triggered" := (triggerers non-empty **or** stay timer > 0) **and** (no parent trigger or the
parent is triggered).

1. If it has a parent trigger that is not triggered → stop (nothing updates: no timers, no
   effects).
2. **Authority part** — skipped on a multiplayer client when `networksyncing` (clients then use
   the server's values, §7); runs everywhere otherwise:
   1. If `globalforcedecreaseinterval` I > 0 and (manager timer mod 2I) < I: if the current
      fluctuation > 0 mark "needs syncing"; fluctuation := 0. (So the force is off during the
      first I seconds of every 2I period, starting with the round.)
   2. Else if `forcefluctuationstrength` > 0 and (force mode ≠ `LimitVelocity` or there are
      triggerers): fluctuation timer += dt; when > interval: mark "needs syncing", fluctuation
      := `Rf(1 − strength, 1)` (**unsynced**), timer := 0.
      Quirks: with no fluctuation and a global decrease, the fluctuation stays 0 forever after
      the first decrease (no vanilla trigger has that combination); with strength > 1 the
      fluctuation can be **negative** (vanilla main-path currents, strength 2.0: the force
      reverses about half the time on the authority).
   3. If `randomtriggerprobability` > 0: random timer += dt; when > `randomtriggerinterval`: if
      `V()` (**unsynced**) < probability → mark "needs syncing", stay timer :=
      `staytriggereddelay`; random timer := 0.
3. Drop triggerers that are removed or no longer touch the body (as `misc-item-components.md`
   §3.4 step 2; only when the trigger has a body).
4. If `staytriggereddelay` > 0: stay timer −= dt when there are no triggerers, else := delay.
5. `triggeronce` and already fired → stop.
6. If it has a body: if fluctuation ≤ 0 and it has no status effects and no attacks → disable
   the body and stop; else enable it.
7. For each triggerer (insertion order), skipping removed ones:
   - status effects: the shared helper of `misc-item-components.md` §3.4 step 6, with **no
     target item** (an effect targeting `This` only sets the position to the trigger position;
     it is not run on anything) and the trigger's world position;
   - a damageable triggerer (character, item, structure): each attack applied with no attacker
     at the trigger position with dt, no sound (`attacks-and-explosions.md` §5.1);
   - a submarine triggerer: for each attack with structure damage(dt) > 0, ranged structure
     damage at the trigger position with the attack's damage range, that damage, level wall
     damage 0 and the attack's particle flag (`wall-damage.md` §4.4) — characters inside are
     not hit; then if `infectidentifier` is set: ballast flora infection attempt (§5.4);
   - forces, only if |F|² > 0.01 (F of §3.2): a character → its collider and every non-severed
     limb (§5.4); a submarine → its body; items get no force;
   - if the triggerer is the controlled character or its submarine: camera shake := max(shake,
     `camerashake`) ([client]; `camera.md` §3.4).
8. `triggeronce` and there are triggerers: disable the body, mark fired. (Effects were applied
   once in step 7. The stay timer keeps the trigger "triggered" — vanilla uses a delay of
   10 000 000 s, so the active override stays.)

### 5.4 Forces, distance factor, infection

For one body B:
1. Distance factor f := 1; if `forcefalloff`: f := 1 − 100 × (|B − T| − extent(B) ÷ 2) ÷ collider
   radius (positions and extent in sim units, extent per `physics.md` shapes — capsule h/2 + r,
   circle r, rectangle half-diagonal); f < 0 → no force. Not capped at 1.
2. Current fluctuation nearly 0 → no force.
3. By mode (helpers of `physics.md` §6.6; "cap" = the velocity limit in sim units if it is <
   1000, else the default cap 64):
   - `Force`: capped force F × fluct × f;
   - `Acceleration`: capped force F × mass × fluct × f;
   - `Impulse`: impulse F × fluct × f, with the velocity cap if the limit is < 1000, else the
     uncapped impulse;
   - `LimitVelocity`: m := limit × fluct × f; if |v|² > m²: capped force (cap 64) of
     normalize(−v) × |F| × mass × fluct × f.
   Forces on non-dynamic bodies are ignored by the helper.

**Ballast flora** (authority only): per submarine, a timer; while < 1 s it accumulates dt and
nothing happens; else reset to 0 and with `V()` (unsynced) < chance: among the sub's items
(including connected subs) take the pumps — only those tagged `ballast` if any item has that
tag — pick one uniformly (unsynced); if it is on, powered, flow > 0 and condition > 0, infect it
(`ballast-flora.md` §3.2–§3.3) and [server] send its pump event. A sub flagged immune is skipped.

### 5.5 Chained triggers (`OtherTrigger`)

When trigger A starts (its first triggerer while not triggered, §5.2 — also via this chain) and
A's `triggerothersdistance` > 0: for every **other object** in the object list (not A's own
object) with triggers, every trigger B of it is offered (A, entity):
- B reacts only if its set contains `OtherTrigger` and its `staytriggereddelay` > 0;
- if B has allowed tags, A must have at least one of them;
- |B − A|² ≤ (A's distance)²: B's stay timer := its delay; if B was not triggered before: the
  entity must pass B's acceptance test (§5.2); if not yet a triggerer, B fires its own hook
  (recursively, if B was not triggered) and adds the entity with its position.
Vanilla: sonar flora (tags `sonarflora`, distance 2000) light each other up in chains.

### 5.6 Water flow velocity

Of a trigger: zero if F = 0 or mode `LimitVelocity`; else v = F (× 1000 in `Acceleration`, × 60
— ÷ the fixed step — in `Impulse`), length clamped to the velocity limit × 100 (display), × the
current fluctuation. At a view point p: zero if |v|² < 0.1 or |p − T| > collider radius; else
v × (1 − |p − T| ÷ collider radius). Users: sonar currents (`sonar-level-content.md` §3.4) and
the level renderer: each frame the water particle velocity target = the parameter set's
`WaterParticleVelocity` + Σ over visible objects with triggers of that object's largest flow at
the camera centre (by squared length); the current velocity lerps towards it by dt; it scrolls
the water distortion (`world-rendering.md` §3.4).

### 5.7 Damage and destruction

- Entry points: direct attacks and explosions (`attacks-and-explosions.md` §6.4: a direct hit
  applies max(health, the attack's level wall damage) — any hit destroys it; explosions apply
  level wall damage × (1 − distance ÷ range) to objects found by §5.8 within the range).
- Applying damage d: nothing if health ≤ 0; on a multiplayer client nothing unless it comes
  from the network (§7). "Took damage" |= d not nearly 0; health −= d. When health reaches ≤ 0:
  [client] force a visible-list refresh; disable the object body; for **each trigger**:
  disable its body and run every status effect of type `OnBroken` with the attacker as source,
  the object as target and the object position.
- The original assumes every trigger has a body and that the object has triggers when it is
  destroyed (otherwise it throws). Abyssal skips missing bodies/triggers. Vanilla destructible
  objects all have bodied triggers.
- Nothing restores health. `hidewhenbroken` objects stop updating, drawing and appearing in
  queries; others keep working with their triggers.

### 5.8 Queries

**Objects near p within ρ**: buckets from grid index of (p − (ρ, ρ)) to grid index of
(p + (ρ, ρ)) (index = floor(x ÷ 2000), floor((y − BottomPos) ÷ 2000)); empty when the min
index is beyond the grid or the max index is below 0; clamped; x outer, y inner; every object
in each bucket, skipping hidden-when-broken dead ones; without duplicates, first encounter
order. This is LV-7 of `sonar-level-content.md`.

---

## 6. Client presentation [client]

### 6.1 Per-object setup

- Swing amount := active-prefab swing (radians); scale-pulse vector := its oscillation.
- Two **unsynced** draws: swing phase := `Rf(0, 2π)`, pulse phase := `Rf(0, 2π)` (2π as float).
- One particle emitter per prefab emitter, bound to its trigger (or none).
- One light per light parameter set, at the object position, marked **background light**
  ("draw behind subs" semantics of `world-rendering.md` §4.5), bound to its trigger.
- One round sound per sound element, bound to its trigger.
- Deformations: for each top-level `deformablesprite` element of the base prefab, each
  recognised deformation child → a deformation instance sharing the prefab's parameter set j
  (j counts them in order). (Deformable sprites declared inside triggers are not set up here.)
- Visible on sonar and sonar radius: `sonar-level-content.md` LV-8.
- "Can be visible" := a current sprite, or a deformable sprite, or emitters, or any override
  with sprites or a deformable sprite (or, in debug drawing, triggers).

### 6.2 Per-frame update

Runs once per level update, **only for the objects in the three visible lists** (§6.4, as last
computed while drawing). With A = the active prefab:

1. Rotation shown ρ := θ. If A's swing frequency > 0: swing phase := (phase + dt × freq) mod
   2π; swing amount := lerp(amount, A's swing, dt × 10); if A's swing > 0: ρ += sin(phase) ×
   amount.
2. Scale shown := (k, k). If A's pulse frequency > 0: pulse phase := (phase + dt × freq) mod
   2π; pulse vector := lerp(vector, A's oscillation, dt × 10); scale ×= (1 + sin(phase) ×
   vector.x, 1 + sin(phase) × vector.y).
3. Lights: enabled := bound trigger triggered (unbound lights untouched); rotation := −ρ; sprite
   scale := scale shown; position := object − (object − camera view centre) × z × 0.0001
   (parallax, §6.5).
4. Deformations (if any and A has a deformable sprite): first the positional push (§6.3) for
   each positional deformation, then each deformation's own update (`character-rendering.md`
   §6.6–§6.8), then the combined grid for A's deformable sprite size (not flipped); deformable
   light sprites are deformed with it.
5. Emitters: for each emitter whose trigger is absent or triggered: emit (`particles.md` §3.2)
   at the object-local position transformed by "local to world" (below) with no hull guess and
   angle = −ρ + π if the particle prefab copies the entity angle, else 0.
6. Sounds, for each sound i (skipping failed loads): if its trigger is absent or triggered:
   position q := local to world of its `position`; if the listener is strictly within the
   sound's range (squared 2-D distance): if no channel or the channel stopped, play it
   directly (gain = the round sound's volume, the sound's range as far distance, a random
   pitch from its range, position q, **never muffled**, default category; instance limits as
   `world-audio.md` §4.1); then the channel position := q. Out of range: nothing (a playing
   channel continues). If the trigger is not triggered and the channel plays: fade out and
   dispose (`world-audio.md` §4.9). One-shot plays restarted whenever they end make
   triggered/unbound sounds effectively loop while the listener is in range.

**Local to world** of a local point l: l × k, rotated by −(θ + 0 × swing) — i.e. the **static**
rotation θ only (the swing is not applied) — with single-precision cos/sin, plus (x, y).
Rotation is skipped when θ = 0 and the prefab swing is 0.

The server runs none of this.

### 6.3 Positional deformation push

Only for objects with triggers. Transform M = the deformable sprite's draw transform at the
object (position, origin, ρ, uniform scale k) inverted, then scaled by (1 ÷ sprite width,
1 ÷ sprite height). For every trigger and every triggerer of it: moved = triggerer's world
position − its entry position (§5.2); rotated by ρ; divided per axis by (sprite size × k);
y negated. Push the deformation at the **trigger's** world position (quirk: not the
triggerer's) through M:
- grid index = trunc(transformed × (resolution − 1)) per axis; outside the grid → nothing;
- amount clamped to length `maxdeformation`;
- every grid point: d = |(Δx ÷ (Rx × 0.5), Δy ÷ (Ry × 0.5))| over index differences; target =
  amount × clamp(1 − d × `falloff`, 0, 1); point += clampLength(target − point,
  `reactionspeed`) × dt.
Parameters `falloff` (0), `maxdeformation` (1), `reactionspeed` (10), `recoverspeed` (0.05);
the recovery is `character-rendering.md` §6.8.

### 6.4 Visible lists

Three lists (back, mid, front), at most 600 objects each, rebuilt while drawing (§6.5) when a
refresh is forced (an object was destroyed) or when the camera's covered grid range changed and
the next-refresh time has passed.

Covered grid range from the camera's world view rectangle V (top-left, Y up): x from floor(V.x ÷
2000) to floor(V.right ÷ 2000) + 1, y from floor((V.y − V.height − BottomPos) ÷ 2000) to
floor((V.y − BottomPos) ÷ 2000) + 1; nothing is drawn if the x start ≥ columns, the y start ≥
rows, the x end < 0 or the y end < 0; clamped into the grid.

Rebuild:
1. Clear the lists. Minimum size to draw = lerp(10, 5, min(zoom × 20, 1)).
2. Visit the bucket at the range's middle ((start + end) ÷ 2 per axis, integer) first, then
   every other bucket, x outer, y inner.
3. For each object of a bucket (ascending z): skip if it cannot be visible, or hidden when
   broken and dead. When zoom < 0.05: skip if the current sprite's smaller side × zoom < 5, or
   the active deformable sprite's smaller side × zoom < the minimum size; skip if z >
   lerp(5000, 500, (0.05 − zoom) × 20).
4. List by z: z ≥ 0 → back; z < −1 → front; otherwise (−1 ≤ z < 0) → mid. If that list is full
   → skip. Insert position: scanning the list, stop (no insert) if the object is already in it;
   stop at the first entry with greater z; otherwise after the last entry with z ≤ the
   object's — i.e. sorted ascending, ties after existing ones; never at index ≥ 600.
5. Background creatures (`level-creatures.md` §12, drawing §12.6) are inserted into the
   back list by the same z rule.
6. Reverse all three lists (draw far to near).
7. Remember the range; if zoom < 0.1, next refresh time := now + lerp(1, 0, zoom × 10) s.

### 6.5 Drawing

The frame placement of the three layers relative to the walls, subs, characters, lighting and
LOS, and the ordering consequence of immediately drawn deformable sprites, are in
`level-rendering.md` §4.2–§4.5 and §9 (applied 2026-12-21).

Layers and their place in the frame (`world-rendering.md` §3.2 / §3.4):
- **Back** objects (z ≥ 0): in the level background, after the biome background sprites and
  before the water particles, background particles and the **level walls** — they are behind
  the walls with parallax.
- **Mid** objects (−1 ≤ z < 0): right after the level walls, still in the level background
  target (visible through LOS-hidden areas like the walls).
- **Front** objects (z < −1): in the main scene after characters (end of step 6), so in front
  of walls and characters and subject to lighting and LOS.

Batches: back in a non-premultiplied, linear-wrap, depth-read batch; mid and front in
linear-clamp ones. Whenever an object's "has deformable sprite" differs from the previous drawn
object's, the batch is restarted as non-premultiplied **linear-wrap** depth-read (also in mid
and front). A per-batch depth value starts at 0 and grows by 0.0001 per drawn object.

Per object (current sprite and/or active deformable sprite), with camera view centre c:
- **Parallax position** = (x, y) − ((x, y) − c) × z × 0.0001 (world, Y up; the sprite batch
  uses the Y-flipped form). Objects at z = 3000 move 30 % less than the camera.
- **Colour** = lerp(spritecolor, spritecolor × level `BackgroundTextureColor` (per channel,
  bytes, truncated), clamp(z ÷ `fadeoutdepth`, 0, 1)) per channel truncated to bytes; the
  deformable sprite uses z ÷ 5000 instead of the fade depth. Objects with z ≤ 0 are untinted.
- Sprite: origin, rotation ρ, scale shown, no flip, batch depth.
- Deformable sprite: the object's combined deformation (or reset), drawn at the parallax
  position with depth × 10, rotation ρ, scale shown.

Debug drawing (red dot, trigger bodies, flow arrows) is optional and not specified.

---

## 7. Network

The manager is an entity; it has one event kind (server → client), queued per object by §5.1:

- "Needs syncing" of an object := it took damage or any trigger is marked (§5.3). Clearing it
  clears all trigger marks and the damage flag (only for objects with triggers).
- Payload: the object's index in the object list as a ranged integer in [0, object count]; then,
  only if the object has triggers: if `takelevelwalldamage`, health clamped to [0, prefab
  health] as a ranged float in [0, prefab health] with 8 bits; then for each trigger with
  `networksyncing`, in order: if fluctuation strength > 0, the fluctuation clamped to [0, 1] as
  a ranged float with 8 bits; if `staytriggereddelay` > 0, the stay timer clamped to [0, delay]
  as a ranged float with 16 bits. (Ranged encodings: multiplayer spec.)
- Client: reads the index and applies: damage := old health − received health applied as a
  network damage (§5.7, dt 1); fluctuation and stay timer set.
- Consequences: clients never see negative fluctuations; object positions, sprites and triggers
  are never sent — both sides generate them from the seed, so §4 must match bit for bit.

Done since 2026-12-25 (`level_triggers/net.rs`; when it is told: `net-client-simulation.md`, "The map" §2).

## 8. Saves

Nothing is saved: level objects are regenerated from the level data every round. Damage state
is lost between rounds.

---

## 9. Edge cases and quirks (reproduce unless stated)

1. Spawn-position alignment from structures is inverted relative to cells (§4.2 item 3).
2. `Wall` is a composite flag; the flag test needs all bits (§4.4).
3. Main path / start / end positions use the nominal length 1000 for both the weight and the
   placement range (§4.2, §4.6).
4. Child prefab choice over unsorted collection order in the original (§4.6 step 6).
5. Cave-loop MaxCount compares with the main amount (§4.5).
6. Sprites and deformable sprites declared inside triggers belong to the prefab (§2.3).
7. Override sprites drawn only when the base prefab has no sprites (§4.7 step 5).
8. The z jitter uses the grid box including depth widening (§4.8 step 4).
8a. Sprite-less objects span the grid from the origin to their position (§4.8 step 2).
9. Objects with `takelevelwalldamage` but no triggers: never in the update list, so their health
   is never synced; destroying them throws in the original (no such vanilla object).
10. A spawn-position-less prefab (`spawnpos` None) with a random offset throws in the original.
11. Client and server object grids differ by the particle bounds; client queries (sonar) and
    server queries (explosion damage) may see different sets near bucket borders. Abyssal
    builds the grid like the client build in single player and as a client, and like the
    server build when it is the multiplayer authority.
12. Fluctuation strength > 1 gives negative forces on the authority only (§5.3).
13. Sounds and emitters use the static rotation, lights and sprites the swinging one (§6.2).
14. Presentation updates only for visible objects (off-screen sounds do not start).
15. The positional deformation is pushed at the trigger position (§6.3).
16. A trigger without a body cannot get contacts; only random triggering or other triggers make
    it triggered (vanilla lava vents: random trigger every 10 s with 50 %, stay 5 s, and a
    bodied child trigger that pushes only while the parent is triggered).

## 10. Exact vs free

- **Exact**: every synced draw and its order (§4.10); spawn position list order; weights
  including the noise (bit-exact); prefab sort by numeric id; float/double arithmetic as stated;
  grid sizes and insertion order (z order affects draw order only, but the grid membership
  affects queries); trigger acceptance, timers, force formulas; network payload layout.
- **Free**: storage of lists and grid; the visible-list cap behaviour beyond 600 (keep the
  rule); debug drawing; how presentation state is stored; the texture reload path.
- **Must not**: draw any presentation value from the synced stream; sort spawn positions;
  "fix" the quirks of §9 (except the crash cases, which report and skip).

---

## 11. Test plan

### 11.1 Hand-written fixtures

- Prefab parsing: a minimal file written by us with two prefabs (one with nested trigger,
  `overrideproperties`, child object, light, emitter, sound, body inside a trigger, a sprite
  inside a trigger): attribute defaults, `minsurfacewidth` default rule, trigger list order and
  parent links, override slots, trigger indices of lights/emitters/sounds, sprite list
  including the trigger sprite; an `overrideproperties` before any trigger → load error.
- Enum parsing of `spawnpos`, `alignment`, `triggeredby` (flags, spaces, numeric, species
  fallback with a fixture character prefab, invalid → empty set), `forcemode` invalid → Force.
- Commonness lookup (§2.6) with params identifier, old identifier, biome and cave overrides.
- Spawn positions from a hand-built cell set (square cells, one next to main path, one next to a
  cave), a sea floor quad, two fixture structures with fixture hulls (all four hull
  combinations), POIs, start/end: list order, types, normals, alignments, lengths.
- Noise: direct noise for negative inputs (truncation) vs a hand-computed value; weights with
  clustering; weight 0 when length 0.
- Main loop with a scripted RNG: draw sequence of §4.10 for prefabs with/without sprites,
  offsets with zero normal, children with 0/1/3 candidates; MaxCount removal; the PvP
  start/end rule; cave loop MaxCount quirk; nest loop reseed.
- AddObject: bounds with rotation and pivot, z jitter, bucket clamping and z-sorted insertion
  (ties).
- Trigger update: global decrease phases, fluctuation draws, random trigger, stay timer, parent
  gating, trigger-once (effects once, override stays), body enable/disable rule, chained
  triggers with tags and distance.
- Force modes on a fixture body: each mode, falloff factor > 1 near the centre, limit-velocity
  braking.
- Damage: direct max rule, explosion factor, OnBroken effects, hide-when-broken skip.
- Network event encode/decode round trip with health, fluctuation and stay timer.
- Client: visible-list rebuild order, layer split at z = 0 and −1, list cap, refresh timing;
  parallax and colour formulas; sound start/stop rules; local-to-world uses static rotation.

### 11.2 Seed parity (needs the install)

- With the probe of `level-generation.md` §29.2 (decision pending there): for the oracle seeds,
  record per object (prefab identifier, position bits, z bits, scale bits, rotation bits,
  sprite index, parent cave index) and the `PlaceLevelObjects` check value; Abyssal must match
  object for object. The first mismatch localises the draw.
- Without the probe: the `PlaceLevelObjects` check value equality on an original client joining
  an Abyssal server (`level-generation.md` §29.3).
- Noise map: compare the 256×256 table and a set of direct-noise samples (including negative
  coordinates) with the probe; bit-exact.

### 11.3 In-game checks

- Screenshot comparison of a few seeds in each biome (back/mid/front layering, parallax while
  moving the camera, swing/pulse, lights).
- Currents: drift of a sub in a main-path current over 60 s (global decrease phases), sonar
  current blips.
- Crystal shards: humans collide with them; one hit destroys them; mushroom bulbs pop once.

## 12. UNVERIFIED

1. Whether the shipped build matches reference commit 0ff1b79 in the four level-object files
   and `PerlinNoise.cs`. Check: probe IL comparison or the `PlaceLevelObjects` check value.
2. Whether a disabled trigger body (§5.3 step 6, trigger-once) produces separation callbacks for
   current contacts (Farseer destroys contacts on disable). Expected: yes (`physics.md`); check
   by the probe or by observing that a popped mushroom bulb no longer counts triggerers.
3. Whether the sonar flora branch picks actually differ between two original processes (§4.6).
   Check: two original clients in one server, compare the branch sprites at one sonar flora.
4. The visible effect of negative fluctuation (§5.3) on a server vs its clients. Check: host a
   server with the original, park in a main-path current, compare sub motion on host and
   client.

## 13. Decisions for the user

None. (The probe scope decision of `level-generation.md` §31.2 also covers §11.2.)

## 14. Findings for other specs

1. Settled in `perlin-noise.md`: truncation rule and out-of-range values for negative
   inputs (§1), single-precision table (§3), not used by level geometry (§4), the required
   `perlin.rs` changes (§5). `camera.md` §3.4 and `character-rendering.md` §6.9 point there.
2. `sonar-level-content.md` LV-9: the fluctuation can be negative on the authority when the
   strength exceeds 1 (vanilla main-path currents); clients receive it clamped to [0, 1].
3. `misc-item-components.md` §3: the level trigger differs from the trigger component in the
   acceptance test ("outside a hull" instead of "same submarine"), the `This` effect target (no
   target item), and submarine attacks (structure damage only, no character hits).
4. `level-generation.md` §26 item 10: level objects are not entities; only the manager is.

## 15. Ledger notes to apply

Status 2026-12-21: the client entries (`LevelObjectPrefab.cs`, `LevelObjectManager.cs`,
`LevelObject.cs`, `LevelTrigger.cs` under `C/Map/Levels/LevelObjects/`) and the
`LevelRenderer.cs` note are applied (with `level-rendering.md`); the other entries below are
still to apply.

- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelObjects/LevelObjectPrefab.cs` —
  studying: "Attributes, two-pass child walk incl. trigger recursion, override properties,
  commonness lookup, flag enums. (spec: docs/specs/level-objects.md §2)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/LevelObjects/LevelObjectPrefab.cs` —
  studying: "Trigger-indexed lights, emitters, sounds, deformations; Save is editor-only.
  (spec: docs/specs/level-objects.md §2.3–§2.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelObjects/LevelObjectManager.cs` —
  studying: "Spawn positions, clustering weights, main/cave/nest placement and draw order,
  grid, update, network event. (spec: docs/specs/level-objects.md §4, §5.1, §5.8, §7)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/LevelObjects/LevelObjectManager.cs` —
  studying: "Visible lists, layers, parallax, colour, batches. (spec:
  docs/specs/level-objects.md §6.4–§6.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelObjects/LevelObject.cs` — append:
  "Construction draws, triggers, body, damage and destruction, network write. (spec:
  docs/specs/level-objects.md §4.7, §5.7, §7)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/LevelObjects/LevelObject.cs` —
  studying: "Presentation setup and update, sounds, positional push, network read. (spec:
  docs/specs/level-objects.md §6.1–§6.3, §7)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelObjects/LevelTrigger.cs` — append:
  "Level trigger data, body, contacts, update, force modes, chaining, water flow, network.
  (spec: docs/specs/level-objects.md §3, §5.2–§5.6, §7)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/LevelObjects/LevelTrigger.cs` —
  studying: "Client read of fluctuation and stay timer. (spec: docs/specs/level-objects.md §7)"
- `Barotrauma/BarotraumaShared/SharedSource/ContentManagement/ContentFile/LevelObjectPrefabsFile.cs`
  — studying: "Plural root `levelobjects`, any child is a prefab. (spec:
  docs/specs/level-objects.md §2.1)"
- `Barotrauma/BarotraumaShared/SharedSource/ProcGen/PerlinNoise.cs` — append: "Direct noise
  truncates toward zero; cached map single-precision normalization; used by level object
  clustering. (spec: docs/specs/level-objects.md §4.3, §14.1)"
- `Barotrauma/BarotraumaClient/ClientSource/SpriteDeformations/PositionalDeformation.cs` —
  studying: "Push rule. (spec: docs/specs/level-objects.md §6.3)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/LevelRenderer.cs` — append: "Level object
  layers in the background/foreground passes; water flow sum. (spec:
  docs/specs/level-objects.md §5.6, §6.5)"

## 16. Implementation status (Abyssal)

Data (§2): `crates/abyssal-content/src/level_objects.rs` (attributes in document order,
flag parsing, sprites with their source or PNG texture size, the `minsurfacewidth` default,
both walks with triggers, override slots, child objects, body element, overrides and
`<Clear>`; light/emitter/sound children stay in the trigger elements for later).
Placement (§4.2–§4.7): `crates/abyssal-world/src/level/objects.rs` inside the level pipeline
(stage 21): spawn positions incl. ruin/outpost walls and path points, noise and clustering
weights (`perlin-noise.md` direct noise and map), the main loop with its caches and the
max-count rule, the cave loop with its quirk, placing (rotation, position, offset, depth,
scale), the synced sprite draws and child objects in numeric-id candidate order. Unit tests:
data, flags, spawn positions, the 7-draw placement check value; the install test places
objects on every vanilla level.

Client data (§2.3 client walk): `LevelObjectPrefab::visual` in the same content file.
Presentation (§6, 2026-12-22): `crates/abyssal/src/view/level_objects.rs` — the grid with
bounds and depth jitter (§4.8; client-side only, for the visible lists; the particle and
trigger bounds are a slightly larger box than the original's, which only makes an object a
candidate in more buckets), visible lists, swing, scale pulse, deformations, parallax, depth
colour, runs of deformable sprites, background lights, emitters; sounds in
`view/audio/level_objects.rs`; water flow of the visible objects (§5.6) at fluctuation 1. All
three layers sample with clamping (only the edge texels of a sprite that touches the texture
border could differ).

Triggers (§3, §5; 2026-12-22): `crates/abyssal-sim/src/sim/level_triggers.rs` — bodies, timers,
contacts, chains, status effects, attacks, forces, camera shake, ballast flora infection
(`ballast_flora::infect`), explosion damage with `OnBroken`. As with item triggers, contacts are
read from the last physics step at the start of the level stage instead of in callbacks. The
client follows `Simulation::level_objects`: lights, emitters, sounds (with their fade-out),
override sprites and swings, water flow with the current fluctuation, hiding broken objects.
Tests: `sim::level_triggers`, `abyssal-sim/tests/level_triggers.rs`, `view/level_objects_tests.rs`;
install test `spore_clouds_infect_running_ballast_pumps`.

Positional push (§6.3, 2026-12-22): `LevelObjectView::pushes` (how far each triggerer moved since
it came in) and `view/deform.rs` `Deformation::push`; tests `what_moves_through_a_plant_pushes_it`,
`a_pushed_grid_bends_and_recovers`. The formula was not compared with a picture of the original.

Nest objects (§4.9, 2026-12-22): `Level::nest_objects`, put into a round by
`round::level::add_nest_objects`; no mission calls it yet. Test `nest_objects_grow_near_the_nest`.

Direct hits (§3.4, 2026-12-22): a hitscan ray breaks an object with `takelevelwalldamage` at once, a repair tool
wears it down (`level_triggers.rs` `strike`, `hit`).

Not yet: object bodies (none in vanilla) and with them hits of flying projectiles and melee
weapons on objects; explosions look for objects by the distance of their position instead of
the grid (§5.8); §7 network; light sprites of
`lightsource` (none in vanilla).

# Physics (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the rigid-body
physics the original runs: units, world settings, how and when the world is stepped,
collision filtering, which bodies, shapes and joints the game creates, how the bundled
physics library (a modified Farseer Physics 3.5, itself a C# port of Box2D 2.x)
**differs from stock Box2D**, what decides determinism, and how the game layer uses
the physics each tick (callbacks, submarine forces, the world/hidden coordinate
spaces). Detailed character animation (ragdoll walking/swimming), water flow and
networking corrections are later specs (§8).

Written in our own words; no code copied. "Derived" = follows from reading the code,
not yet observed in the running game. Statements about stock Box2D were checked
against Box2D v2.3.1 and v2.4.1 (zlib; read as a reference for the comparison).

**Licence note.** Farseer Physics Engine is under the Microsoft Permissive License
(Ms-PL) according to its file headers; under `AGENTS.md` §2.2 it is **reference
only**, like the game code. Box2D 2.x is zlib and may be ported closely with
attribution. This spec is therefore written as "Box2D 2.3 behaviour plus the listed
differences" (§4), so that Abyssal can port Box2D and apply the differences from this
description without reading Farseer.

Related: `game-loop.md` (authoritative main loop and per-tick order; §1, §2, §5
there summarise the physics step and point here), `submarine-format.md` (§5 step 3
hidden position H, §7.1 local/hidden/world coordinates, unit ratio), `map-entity-prefabs.md` (structure/item prefabs that carry
body definitions), `world-rendering.md` (draw positions interpolate physics state).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`SV/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`F/` = `Libraries/Farseer Physics Engine 3.5/`, `X/` = `Libraries/XNATypes/`.

## Sources

Game:
- `S/Physics/Physics.cs` (collision categories, unit ratio, neutral density, raycast/test-point helpers)
- `S/Physics/PhysicsBody.cs`, `C/Physics/PhysicsBody.cs`, `SV/Physics/PhysicsBody.cs` (game wrapper: shapes from XML/params, force helpers, water forces, smoothing)
- `C/GameMain.cs`, `SV/GameMain.cs` (world creation, gravity, solver settings, fixed-step loop)
- `S/Timing.cs` (step length, accumulator)
- `S/Screens/GameScreen.cs` (per-tick update order, the `World.Step` call)
- `S/Map/SubmarineBody.cs` (submarine body, buoyancy, drag, impacts, character entry, outside-bounds current, dislodge, depth damage), `C/Map/SubmarineBody.cs` (collision sounds, ice particles)
- `S/Map/Explosion.cs` (`RangedStructureDamage` result used for sounds), `S/Map/Levels/Level.cs` (`MaxEntityDepth`, outside-bounds constants, real-world depth)
- `S/Map/Hull.cs` (`FindHull`), `S/Map/Gap.cs` (`FindAdjacent`, room-to-room), `S/Map/MapEntity.cs` (world rect)
- `S/CoroutineManager.cs` (deferred entry timing)
- `S/Characters/Animation/Ragdoll.cs` (`FindHull`, limb handler, impact damage), `S/Characters/Character.cs` (`AddDamage` closest limb, knockback cooldown, `SetStun`), `S/Characters/AI/EnemyAIController.cs` (latched creatures cannot enter, active attack), `S/Characters/Attack.cs` (`SubmarineImpactMultiplier`)
- `S/GameSession/GameSession.cs` (round start without a level, sub placement, round duration), `C/Screens/SubEditorScreen.cs` (test mode)
- `S/Map/Submarine.cs` (hidden position, sub position, set position, docking offsets)
- `S/Map/Structure.cs` (wall, platform, stair bodies; wall sections)
- `S/Map/Levels/CaveGenerator.cs`, `S/Map/Levels/LevelWall.cs`, `S/Map/Levels/Level.cs`, `S/Map/Levels/DestructibleLevelWall.cs` (level bodies)
- `S/Items/Item.cs` (item body creation, water forces, sub transitions, impact callback)
- `S/Items/Components/Door.cs`, `S/Items/Components/Projectile.cs`, `S/Items/Components/Holdable/MeleeWeapon.cs`, `S/Items/Components/Holdable/Throwable.cs`, `S/Items/Components/DockingPort.cs` (bodies and joints of those components)
- `S/Characters/Limb.cs`, `S/Characters/Animation/Ragdoll.cs`, `S/Characters/Params/Ragdoll/RagdollParams.cs`, `S/Characters/AI/LatchOntoAI.cs` (collider, limbs, joints)
- `S/Networking/NetConfig.cs` (velocity limits)

Physics library:
- `F/Settings.cs`, `F/ConvertUnits.cs`
- `F/Dynamics/World.cs`, `F/Dynamics/World.Factory.cs`, `F/Dynamics/Island.cs`, `F/Dynamics/ContactManager.cs`, `F/Dynamics/Body.cs`, `F/Dynamics/Body.Factory.cs`, `F/Dynamics/Fixture.cs`, `F/Dynamics/FixtureProxy.cs`, `F/Dynamics/Category.cs`
- `F/Dynamics/Contacts/Contact.cs`, `F/Dynamics/Contacts/ContactSolver.cs`
- `F/Dynamics/Joints/Joint.cs`, `RevoluteJoint.cs`, `WeldJoint.cs`, `PrismaticJoint.cs`, `DistanceJoint.cs`, `FixedMouseJoint.cs`
- `F/Collision/Collision.cs`, `F/Collision/Distance.cs`, `F/Collision/TimeOfImpact.cs`, `F/Collision/DynamicTree.cs`, `F/Collision/DynamicTreeBroadPhase.cs`
- `F/Collision/Shapes/PolygonShape.cs`, `CircleShape.cs`, `EdgeShape.cs`, `ChainShape.cs`, `Shape.cs`
- `F/Common/Math.cs`, `F/Common/Maths/Complex.cs`, `F/Common/PolygonTools.cs`, `F/Common/ConvexHull/GiftWrap.cs`
- `F/Fluids/2/FluidSystem2.cs` (only to confirm it has no effect)
- `F/Farseer.NetStandard.csproj` (build symbols)
- `X/Vector2.cs` (vector normalisation and length)
- `X/MathHelper.cs` (`Lerp`, unclamped)

## 1. Units, world and stepping

### 1.1 Units

- **Sim units** are metres; **display units** are pixels. 100 display units = 1 sim
  unit (`DisplayToSimRation` = 100, also the library default; the client sets it
  explicitly, the server relies on the default).
- Conversion is a multiplication, never a division: display → sim multiplies by the
  single-precision value of 1/100 (`0.01f`, bits `0x3C23D70A`); sim → display
  multiplies by 100. `x * 0.01f` and `x / 100` can differ in the last bit; parity code
  must multiply. Double inputs are cast to single first, then multiplied.
- Axes: the game's "world" display coordinates are **Y-up** and map to sim
  coordinates by the factor alone. Only screen drawing flips Y
  (`DrawPosToSimPos`/`SimPosToDrawPos` scale and negate Y).
- Angles are radians, counter-clockwise positive in sim space.
- `NeutralDensity` = 10 (density of water-neutral bodies, default body density).
- `DisplayToRealWorldRatio` = 1/100 converts display units to "real world metres" for
  depth display only; not part of the simulation.

### 1.2 The world

- One physics world for the whole game (client and server alike), created lazily with
  gravity **(0, −9.82)** m/s². (The library default −9.80665 is never used.)
- The world contains both the outside level and every submarine interior; interiors
  sit far away in "hidden" coordinates (§6.5).
- No controllers are added, no contact listeners (`BeginContact`, `EndContact`,
  `PreSolve`, `PostSolve`, `ContactFilter`) are assigned by the game. All game
  reactions go through per-fixture/per-body events (§6.2).
- The library's built-in particle fluid system is stepped every step but holds no
  particles, so it has no effect. It can be omitted.

### 1.3 Solver settings actually used

The game overwrites four library settings at startup (client `GameMain` constructor,
server `GameMain` constructor); everything else keeps the library value.

| Setting | Value in game | Stock Box2D 2.3.1 | Note |
|---|---|---|---|
| Velocity iterations | **1** | (caller's choice, 8 recommended) | set by game |
| Position iterations | **1** | (3 recommended) | set by game |
| Continuous physics (TOI/CCD) | **off** | on | set by game; §3.10 |
| Allow sleep | on | on | set by game |
| TOI velocity / position iterations | 8 / 20 | — / 20 | unused (CCD off) |
| Max TOI sub-steps per contact | 8 | 8 | unused |
| Max TOI contacts | 32 | 32 | unused |
| Linear slop | 0.005 | 0.005 | |
| Angular slop | 2° (2/180·π) | same | |
| Polygon skin radius | 2 × linear slop = 0.01 | same | |
| Max manifold points | 2 | 2 | |
| Max polygon vertices | 8 | 8 | |
| **Fat-AABB extension** | **0.2** | **0.1** | difference D1 |
| AABB displacement multiplier | 2.0 | 2.0 (4.0 in 2.4) | |
| Restitution velocity threshold | 1.0 m/s | 1.0 | |
| Max linear correction | 0.2 | 0.2 | |
| Max angular correction | 8° | 8° | |
| Baumgarte | 0.2 | 0.2 | |
| TOI Baumgarte | uses 0.2 | 0.75 | difference D20 (unused) |
| Time to sleep | 0.5 s | 0.5 s | |
| Linear sleep tolerance | 0.01 m/s | 0.01 | compared squared |
| Angular sleep tolerance | 2°/s | same | compared squared |
| Max translation per step | 2.0 m | 2.0 | velocity clamp, §1.5 |
| Max rotation per step | π/2 | π/2 | |
| Max GJK iterations | 20 | 20 | |
| Warm starting | always on | on | |
| Auto-clear forces | on | on | |
| Friction mixing | √(f₁·f₂) | same | |
| Restitution mixing | max(r₁, r₂) | same | |
| Default fixture friction / restitution | 0.2 / 0 | same | game overrides per body, §3 |
| Collision filter bit width | 32-bit (31 usable) | 16-bit | §2 |

UNVERIFIED: the exact single-precision bits of the derived constants (angular slop,
max angular correction, angular sleep tolerance, max rotation) depend on how the C#
compiler folded the constant expressions. Verify by reading the constant values from
the shipped `Farseer.NetStandard.dll` metadata (or printing them from a parity probe)
and record them here.

### 1.4 Fixed time step and game loop

- Step length: `Timing.Step` = 1/60 s as a double; the world is stepped with it cast
  to single precision: dt = `0x3C888889` (0.016666668). 1/dt in single precision is
  59.999996. From the second step on the warm-start ratio (previous 1/dt × dt) is
  exactly 1.0; on the very first step it is 0 (no previous step), so warm-start
  impulses are discarded once.
- Loop (client `GameMain.Update`, server main loop, same rules): an accumulator gains
  the real elapsed time; if it exceeds `AccumulatorMax` = 0.25 s it is **reset to one
  step** (time is dropped, not caught up). While the accumulator holds at least one
  step, one fixed update runs and one step is subtracted.
- One fixed update of the in-game screen (`GameScreen.Update`) calls
  `World.Step(dt)` **exactly once**, near the end (order in §6.1). No sub-stepping.
  When the game is paused, the screen is not updated and the world is not stepped.
- Editors (character editor, test screens) also step or flush the world; not needed
  for gameplay parity.
- The separate-physics-thread path in `GameScreen` is compiled out (its define is
  commented); physics runs on the main game thread.

### 1.5 What one world step does

In order (this is Box2D 2.3's order plus the deferred-change and controller phases):

1. **Deferred changes**: bodies and joints queued while the world was locked are
   applied: added bodies (each followed by new-pair search), added joints, removed
   bodies, removed joints — in that order, each group in queue order.
2. If a fixture was added since the last step, **find new pairs** (§4.2) once.
3. Controllers update (none in the game).
4. **Collide**: walk the contact list (newest contact first). For each contact:
   skip it if either body is disabled; if flagged for re-filtering, destroy it when
   the bodies or fixtures should no longer collide (§2.2), else clear the flag; skip it
   if neither body is awake-and-non-static; destroy it if the two fat AABBs no longer
   overlap; otherwise **update** it (narrow phase, warm-start matching, begin/end
   events, §4.5).
5. **Solve** (only when dt > 0): build islands and solve each (§4.6), then move the
   broad-phase proxies of every non-static body that was in an island (bodies in
   **creation order**, oldest first; D5), then find new pairs.
6. **TOI**: skipped (continuous physics off).
7. Fluid step (no particles; no effect).
8. Clear all forces and torques of every body.
9. Remember 1/dt for the next step's warm-start ratio.

Inside one island solve (the same as Box2D 2.3 except the marked points):
1. For every body: remember the start-of-step centre and angle (used for swept AABBs
   in step 5 above); for dynamic bodies integrate velocity: v += dt·(g·gravityScale +
   F/m) — or v += dt·F/m when the body ignores gravity (D27) — and ω += dt·τ/I; then
   apply damping by the **clamped linear factor** v ·= clamp(1 − dt·c, 0, 1)
   (D17).
2. Prepare contact constraints; warm-start them; prepare joint constraints (enabled
   joints only, D30).
3. Velocity iterations (1): each enabled joint solves (and may break, D31), then all
   contacts solve.
4. Store contact impulses for warm starting.
5. Integrate positions with the translation clamp (|dt·v| ≤ 2 m: scale v down) and
   rotation clamp (|dt·ω| ≤ π/2: scale ω down); the clamped velocities are kept.
6. Position iterations (1): contacts, then enabled joints; "solved" when the minimum
   contact separation ≥ −3·slop and every joint reports its error within slop.
7. Write back positions/velocities; recompute body transforms.
8. Post-solve reporting (only per-fixture "after collision" events, unused by game).
9. Sleep: for every non-static body, reset its sleep timer when sleeping is not
   allowed or ω² > (2°/s)² or |v|² > 0.01²; else add dt. If the smallest timer in
   the island ≥ 0.5 s **and** step 6 reported solved, every body in the island is put
   to sleep (velocities and forces zeroed).

With one position iteration the island only sleeps when a single correction pass
already meets the tolerance.

## 2. Collision filtering

### 2.1 Categories the game defines

32-bit category masks; `All` = all 31 low bits (`0x7FFFFFFF`), `None` = 0.

| Name | Bit | XML name(s) (`collisioncategory`, `collideswith`) | Used by |
|---|---|---|---|
| Wall | Cat1 `0x001` | `wall`, `structure` | interior walls, doors, submarine body fixtures |
| Character | Cat2 `0x002` | `character` | character colliders and limbs; damageable items (§3.2) |
| Platform | Cat3 `0x004` | `platform` | platform structures |
| Stairs | Cat4 `0x008` | `stairs` | stair structures |
| Item | Cat5 `0x010` | `item` | ordinary item bodies |
| ItemBlocking | Cat6 `0x020` | `itemblocking` | items that block projectiles/weapons (by XML) |
| Projectile | Cat7 `0x040` | `projectile` | launched projectiles, swinging melee weapons |
| Level | Cat8 `0x080` | `level` | level cave walls, barriers, level objects |
| RepairableWall | Cat9 `0x100` | `repair` | sensor body over damaged walls (repair tools) |
| LagCompensation | Cat10 `0x200` | — | server-only hit-test bodies for limbs |
| — | — | `all` | every bit |

XML names are compared case-insensitively; an unknown name is not a category (for
`collisioncategory` the default stays; in a `collideswith` list it is skipped).
`DefaultItemCollidesWith` = Wall | Level | Platform | RepairableWall.

### 2.2 Filter rule

Two fixtures may form a contact when, in this order (Box2D 2.3 rules):
1. they belong to different bodies;
2. at least one body is dynamic, and no joint between the two bodies has
   "collide connected" off — **including disabled joints** (D30);
3. group rule: if both fixtures have the same non-zero group, they collide iff the
   group is positive (the game never sets groups; all are 0);
4. otherwise (A.collidesWith & B.categories) ≠ 0 **and** (B.collidesWith & A.categories) ≠ 0;
5. per-fixture "before collision" vetoes (unused by the game).

The rule is applied when a new pair is reported by the broad phase and again on the
next Collide for contacts flagged for re-filtering (category, mask or group change,
joint added/removed). Changing a fixture's filter also re-buffers its proxies so new
pairs are searched. There is no "Farseer-style category" switch in this fork: the
rule above is the only one.

The broad phase additionally pre-filters by **body-level** masks (D8), which can drop
pairs the rule would accept in unusual configurations.

### 2.3 Who uses what

| Body | Categories | Collides with |
|---|---|---|
| Submarine body (world) | Wall | Item, Level, Character, Projectile, Wall |
| Interior wall section | Wall (Platform for platforms) | All |
| Stair | Stairs | All |
| Damaged-wall sensor | RepairableWall | All |
| Door body (interior) | Wall | Character, Item, ItemBlocking, Projectile |
| Door "outside" fixture on the sub body | Wall | as sub body; None while the door is open (derived) |
| Level cave body (triangles) | Level | All |
| Level top/bottom barrier (edges) | Level | All |
| Character collider | Character | Wall, Level (platforms/stairs handled in callbacks and raycasts, later spec) |
| Limb | Character (None if `ignorecollisions`) | All except Character, Item, ItemBlocking (None if ignoring) |
| Server lag-compensation limb copy | LagCompensation | None |
| Item (default) | Item | Wall, Level, Platform, RepairableWall |
| Item damageable by projectiles/melee/repair tools (and condition > 0) | Character | default + Projectile |
| Item with XML `collisioncategory` | that category (+ Projectile if it contains Character) | per XML |
| Active projectile | Projectile | Character, Wall, Level, ItemBlocking (adjusted by the projectile, later spec) |
| Swinging melee weapon | Projectile | Character, Wall, ItemBlocking |
| Destructible level wall fragment | None | Wall |

## 3. Bodies and fixtures the game creates

Enough to know which solver features are exercised. Field-by-field item, character
and level details belong to their own specs.

### 3.1 Factory behaviour (library)

- Creating a body adds it to the world **before** its fixtures exist; by default the
  creation also runs a new-pair search (which flushes the whole move buffer, §5).
  Fixtures are added afterwards; each addition with density > 0 recomputes mass and
  sets the "new fixture" flag (pairs found at the next step start).
- **Rectangle** = one convex polygon built from the four corners
  (−hw,−hh), (hw,−hh), (hw,hh), (−hw,hh), optionally rotated and offset, then passed
  through the convex-hull step (D11), which re-orders it to start at the corner with
  the greatest x (lowest y on ties) and go counter-clockwise.
- **Circle**: one circle fixture (optional local offset).
- **Capsule** (vertical): a rectangle of width 2r and height h (as a one-element
  compound polygon) plus two circles of radius r at (0, ±h/2) — three fixtures, all
  with the same density, overlapping (the overlap counts twice in the mass).
  **Horizontal capsule**: rectangle w × 2r plus circles at (±w/2, 0).
- Game shape choice from width/height/radius (`DefineBodyShape`): radius only →
  circle; radius and width > height → horizontal capsule; radius otherwise →
  capsule; else rectangle (needs width and height > 0). An invalid size reports an
  error and leaves no body.
- Mass: per-fixture polygon/circle mass properties as in Box2D 2.3 (polygon
  reference point = vertex average), summed **in fixture creation order** (D12).
  Static bodies keep the summed mass value (D13). Dynamic bodies with zero total mass
  get mass 1. Fixed rotation → zero inertia.

### 3.2 Item bodies (`<Body>` element)

A `<Body>` child of an item creates a game `PhysicsBody`:
- `width`, `height`, `radius`: display units × item scale → sim units; shape as in
  §3.1.
- `density`: default `NeutralDensity` (10), clamped to ≥ 0.01 (`MinDensity`);
  may be forced by the caller.
- `bodytype`: `Dynamic` by default (parsed as the enum name).
- `friction` default 0.5, `restitution` default 0.05, `gravityscale` default 1.0
  (invalid numbers ignored by the library), `angulardamping` default 0.2,
  `lineardamping` default 0.1.
- `ignorecollision` → categories and mask None; else categories/mask from §2.3 and
  `collisioncategory` / `collideswith` (comma list).
- The body is created at the item position with rotation 0, without immediate pair
  search; the transform is set "ignoring contacts".
- `<StaticBody>` (no own body): adds rectangle / capsule / circle fixtures of density
  5 to the **submarine body** at the item's position (§3.3).
- `mindensity` / `maxdensity` (vanilla: 4 items, always both): when min < max the
  density is drawn per item with a seeded .NET `Random` (`random.md` §6.3): seed =
  the item's entity id, density = min + (max − min) × `(float)NextDouble()`; the
  result is then treated like `density`. UNVERIFIED: the defaults when only one of
  the two is present, and whether the ≥ 0.01 clamp applies after the draw; verify
  with a probe printing body densities of the four vanilla items.
- The "damageable" filter case of §2.3 is decided by the item-element attributes
  `damagedbyprojectiles`, `damagedbymeleeweapons`, `damagedbyrepairtools` (vanilla
  data; default false) and condition > 0. UNVERIFIED: the defaults and the
  precedence when the `<Body>` also sets `collisioncategory` (Abyssal: the XML
  category wins).
- "Item scale" is the instance scale (`submarine-format.md` §2.3). `bodytype` is
  matched case-insensitively against `Static`, `Kinematic`, `Dynamic`; anything
  else gives `Dynamic` (UNVERIFIED: the original may report an error).

### 3.3 Submarine body

Built once per loaded sub, in sub-local coordinates (before entities move to H):
- A body is created (no pair search), made **dynamic**, given categories Wall and the
  mask of §2.3, and **disabled** while fixtures are added (so no proxies yet). Outposts
  are switched to **static** before the fixtures are added; outposts and ruins end up
  static (also set after load).
- Fixtures, in this order:
  1. every structure of the sub that has a body, does not have `DisableCollision`, is not a
     platform and not stairs:
     a rotated rectangle `BodyWidth × BodyHeight`, density **50**, at the structure
     rect centre plus its body offset, rotation −body rotation (the centre is X + W div 2,
     Y − H div 2 in whole pixels, for rooms too, and the offset is *not* scaled here: confirmed
     against recorded rounds of an original server, where half a pixel decided about a waypoint);
  2. every hull of the sub: rectangle of the hull rect, density **100** (hull areas
     are solid from the outside; entry is decided by callbacks, §6.3);
  3. every door item: rectangle of the door body size, density **5** ("outside
     fixture", mask toggled with the door state);
  4. every item with `<StaticBody>`: rectangle and/or circles, density **5**.
  Entities are visited in the global entity list order (structures and items) and
  hull list order. Fixture user data points at the structure/hull/item.
- Then: enabled (proxies created for all fixtures in fixture order), restitution 0,
  friction 0.2 on all fixtures, **fixed rotation**, awake, **sleeping not allowed**,
  **ignores gravity**, collision event subscribed. Mass = sum of all fixture masses
  (large: hull area alone at density 100; derived).
- A sub with no hulls gets a static 1×1 rectangle (density 1) instead.
- The body is placed at the sub's hidden position H, then moved to its world position
  when the sub is positioned (`SetPosition` sets the body transform with rotation 0
  and runs a pair search).
- Docked subs are joined by a weld joint (frequency 1 Hz, collide-connected off) or a
  distance joint (length 0.01, 1 Hz, damping 0.8, collide-connected on) between the
  two sub bodies.

### 3.4 Structures (interior)

Static bodies in hidden coordinates (§6.5):
- Wall/platform: one static rectangle per run of intact wall sections (sections at
  full damage leave holes; bodies are destroyed and recreated when the pattern
  changes, which also changes body list order), density 1.5, friction 0.5, category
  Wall or Platform, wall collision event subscribed. With holes (or no bodies), an
  extra rectangle covering the whole structure with category RepairableWall.
- Stairs: one static rectangle 10 px thick along the slope (angle ≤ 75°), density
  1.5, friction 0.8, category Stairs; exact geometry in §3.4.1.

#### 3.4.1 Stair body (exact)

A structure whose prefab `stairdirection` is `Left` or `Right` gets one body, built
from the structure's **current** rect (hidden coordinates once the sub is loaded),
direction, rotation and flips. Inputs: rect X, Y (top), W, H (integers, Y up);
a = radians(min(prefab `stairangle`, 75)) in f32 (default 45); direction D (after
flips, below); R = instance rotation in radians, r = −R when flipped on exactly one
axis, else R; prefab `bodyoffset` o.

1. Length L = W / cos(a) (double division, cast to f32, then × 0.01 to sim);
   thickness T = 10 px (0.1 m). Created as a centred rectangle (§3.1) of L × T,
   density 1.5, at the origin; then made static, rotated, positioned (below);
   category Stairs, mask All, friction 0.8 on the fixture, body user data = the
   structure.
2. Rise s = W × (f32) tan(a) (px, f32).
3. d = (0, s/2 − H/2), rotated by −r; negated when flipped in Y.
4. Centre (px) = (rect X + W/2, rect Y − H/2) + d; in sim units ×0.01, then
   + offset × 0.01 × instance scale, where the offset is o rotated by −R when R ≠ 0,
   then X negated if flipped in X and Y negated if flipped in Y.
5. Angle = +a for `Right`, −a for `Left`, then − r.

Consequence (unrotated, unflipped): the centre is at (rect centre x, **rect bottom +
s/2**): the slope's centre line runs over the full rect width from the **bottom**
corner on the low side up to height bottom + s on the high side (`Right`: from
(X, Y − H) to (X + W, Y − H + s); `Left`: from (X, Y − H + s) to (X + W, Y − H)). It
reaches the rect's top corner only when H = W·tan(a); taller rects (railings in the
sprite) leave the top end **below** the rect top. The walkable top face is 5 px above
the line (5/cos a px vertically); the box ends are cut perpendicular to the slope.

Flips: flipping in X or in Y each toggles the direction (`Left` ↔ `Right`) and rebuilds
the body; a flip in Y also negates d, which anchors the slope to the **rect top**
instead (centre y = rect Y − s/2). Loading applies the saved `flippedx`/`flippedy` after
construction (X first). Scale enters only through the rect (a non-resizable stair's
rect is resized from the saved rect × scale / prefab scale when the scale changes) and
the offset term.

**Leaked bodies (quirk).** Building does not remove the previous body from the world:
it only replaces the structure's body list. During construction the body is built once
per assignment of `Rotation` (the property defaults pass assigns it, and again when
the element has a `Rotation` attribute — 215 of the 216 stairs in the install have
one), once per `Scale` assignment that changes the value (initially 1; 57 stairs in
the install have another scale), and once more at the end of construction, in the
order the element's attributes are applied. So a vanilla stair leaves **two or three
extra static Stairs bodies** in the world, built from the rect at that moment (the
file-frame rect). Moving the structure (recentring, + H at load, §6.5) and flips move or
rebuild only the current body, so the extras stay at the file-frame position in world
space (near the world origin, unflipped) until the world is discarded at sub unload.
They can only touch things outside subs (limbs collide with Stairs; the ragdoll's stair
rules compare against the structure's current rect, `ragdoll.md` §8.2 step 7). They
add bodies, proxies and creation order that parity recordings will see; reproduce them
for bit parity, or document the omission.

Implementation status (Abyssal): implemented in `abyssal-sim/src/physics.rs`
(`stair_box`), except the leaked extra bodies (not built; documented omission until
bit-parity recordings need them). Install test `walking_over_the_top_of_humpback_stairs`.

Worked example (Humpback `stairsleft3`: prefab 254 × 343, `stairangle` 45, `Left`;
instance rect (−617, 14, 254, 343), not flipped, rotation 0, scale 1, no offset):
- a = 0.7853982 (f32); L = 254 / cos(a) = 359.210 px → 3.5921 m; T = 0.1 m.
- s = 254 × (f32) tan(a) = 254 × 1.0 = 254 px (tan of the f32 angle rounds to 1.0f).
- d = (0, 127 − 171.5) = (0, −44.5); centre = (−617 + 127, 14 − 171.5) + d =
  (−490, −202) px → (−4.90, −2.02) m; angle −0.7853982.
- Centre line from (−617, −75) (high end, left) to (−363, −329) (low end, right); rect
  bottom −329, rect top 14: the high end is **89 px below** the rect top. Top face at
  the high end ≈ −75 + 7.07 = −67.9 px.
- The neighbouring hulls put the upper floor at y = −72 (`roomname.centralaccesspassage`
  bottom) and the lower floor at −328 (`roomname.engineering` bottom): the slope joins
  floor to floor. A body centred on the rect centre (−490, −157.5) instead would run
  from (−617, −30.5) to (−363, −284.5): its top end stands ≈ 41 px above the upper
  floor and its low end ≈ 44 px above the lower one — a step a walking character runs
  into.
- Thresholds of the ragdoll's stair rules (rect edges, `ragdoll.md` §8.2 step 7,
  §6.2): no climb below bottom + 10 = −319; no climb while not moving down with the
  collider bottom ≥ top − 80 = −66; the floor ray accepts the stair when the collider
  bottom ≥ bottom + 30 = −299 (or moving up).

### 3.5 Doors

A static rectangle (door size, density 1.5), category Wall, mask Character | Item |
ItemBlocking | Projectile, in hidden coordinates; enabled/disabled as the door
opens/closes: disabled while fully open and still disabled while closing from fully
open; broken doors become sensors instead (`doors.md` §3.1, §4.4–§4.5, §7).

### 3.6 Level

- Cave walls: **one static body** holding many triangle polygon fixtures (density 5,
  category Level, mask All), added without mass recomputation; triangles under
  1 m² area are skipped. Cells are processed from last to first. Sleeping not
  allowed (irrelevant for a static body).
- Extra walls (`LevelWall`) are separate bodies of the same construction; moving ones
  are dynamic and pushed toward a sine-wave target with a force each update.
- Top and bottom barriers: static edge bodies, category Level.
- Level objects, ice chunks, spires: dynamic or static bodies with fixed rotation,
  ignore gravity, damping (later spec).
- Destructible wall fragments: dynamic, category None colliding with Wall only,
  damping drawn from the RNG, gravity scale 0.1.

### 3.7 Characters

- **Collider**: one body from the ragdoll's collider params (radius/width/height ×
  limb scale; shape per §3.1), density 10, dynamic by default, category Character,
  mask Wall | Level, **fixed rotation** (animation toggles it), friction 0.05,
  restitution 0.05, angular damping 5. When "frozen", linear and angular damping are
  set to 1.5/dt = 90 and gravity is ignored: with the clamped damping (D17) the
  factor 1 − 90·dt is −0.5, clamped to 0, so velocity is wiped each step.
- **Limbs**: one dynamic body per limb (radius/width/height × limb scale × ragdoll
  limb scale; density default 10, ≥ 0.01; friction default 0.3; restitution 0.05;
  angular damping default 7), filters per §2.3.
- **Limb joints**: per joint params, either a **weld joint** or a **revolute joint**
  with the motor enabled, motor speed 0 and max motor torque = `Stiffness`
  (default 0.25) — a motor at speed 0 acts as joint friction — limits enabled by
  default with lower/upper limits from params in degrees (mirrored and swapped when
  the ragdoll is flipped), anchors from params × scales, collide-connected off.
  Severing a joint **disables** it (it stays in the world, D30).
- **Pull joints**: each limb has a single-body mouse joint (D33) at its pull
  position, max force 1000 × limb mass, frequency 5 Hz, damping ratio 0.7,
  disabled by default; animation moves its target.
- **Latching / sticking**: weld joints with "body B treated as infinite mass" (D32),
  sometimes soft (1 Hz, damping 0.5), or a revolute joint (latch AI).
- Exercised: revolute (motor, limits), weld (rigid and soft), mouse joints, fixed
  rotation toggling, many small dynamic bodies per character.

### 3.8 Projectiles and weapons

- Launch: the item body is enabled and given an impulse (scaled by mass, velocity
  clamped to 0.95 × 64 m/s) or a set velocity (kinematic bodies), marked "bullet",
  collision event subscribed, filters switched (§2.3).
- The bullet flag only matters to game logic here (CCD is off): it reduces water drag
  and is cleared below 5 m/s. Fast projectiles therefore rely on discrete collision;
  the per-step translation clamp (2 m, i.e. 120 m/s) caps their speed in the solver.
- **Hitscan** projectiles do not use the solver: they ray-cast in the world and in
  every sub's hidden space (later projectile spec).
- Sticking projectiles attach with a **prismatic joint** (motor on, max motor force
  30, limits on, break point from XML) or a weld (later spec).
- Melee weapons switch to category Projectile and the bullet flag while swinging.

### 3.9 Solver features exercised

| Feature | Exercised? |
|---|---|
| Static, dynamic, kinematic bodies | yes (kinematic: some items/colliders by XML) |
| Polygons (≤ 8 vertices, mostly boxes and triangles), circles | yes |
| Edges | yes (level barriers only) |
| Chain shapes | no (UNVERIFIED: no game call found) |
| Sensors | yes (trigger components, some items) |
| Revolute (motor + limits), weld (rigid/soft), prismatic, distance, mouse | yes |
| Rope, wheel, pulley, gear, friction, motor, angle joints | no |
| Breakable joints | yes (prismatic stick joints) |
| Sleeping | yes (the sub never sleeps; interior items do) |
| Continuous collision (TOI), bullets in the solver | **no** |
| Raycasts and AABB/point queries | yes, by game code (not part of stepping) |

### 3.11 A loaded submarine: which entities get bodies

Collected from §3.2–§3.5, `submarine-format.md` §3.3.3, §5, §6.2 and
`map-entity-prefabs.md` §4.6, for building the bodies of a loaded sub. Points not
stated by those sources are marked UNVERIFIED; verify them with the parity probe by
dumping every body (type, position, angle, fixtures with filters and densities) of
a freshly loaded vanilla sub.

- **Hidden position H** (`submarine-format.md` §5 step 3): (−50 000, 10 000) plus
  the level height on Y; then for each sub in load order up to and including this
  one: negate X, add that sub's border height + 5 000 to Y (this sub's borders are
  still empty, height 0). So the first sub without a level gets (50 000, 15 000).
  "Border" = the sub's own borders (`outpost-generation.md` §16.5.1: extents from the
  local origin over collider walls, hulls and static item bodies), not only the hulls.
- **Items with a `<Body>`** get a free body unless: attached (`Holdable`, §3.3.3:
  no free body), inside a container (body disabled), a wire connected to a
  connection panel (body disabled, §6.2), or disabled (§5 step 10b). Abyssal creates
  no body at all for these instead of a disabled one (UNVERIFIED for body list order:
  the original probably creates and then disables or removes them).
- **Structure body geometry** (used for the sub-body fixture §3.3 and the interior
  body §3.4 alike): width = prefab `bodywidth` × instance scale, or the rect width
  when `bodywidth` is 0 (likewise height, as in `map-entity-prefabs.md` §3.5);
  centre = rect centre (real division) + prefab `bodyoffset` × instance scale (Y up);
  angle (counter-clockwise) = −(instance `Rotation` + prefab `bodyrotation`) in
  radians. On a flipped axis the offset component is negated. Flipped on exactly one
  axis, the **whole** angle is mirrored: ≡ `bodyrotation + Rotation` (mod π), not only
  `bodyrotation` (flips never change the stored rotation). The body is built like a
  wall-damage run covering the whole wall: length along the wall rounded half to even
  (min 1), thickness truncated to an integer, offset rotated by the instance rotation;
  exact rules in `wall-damage.md` §3.5 and §7.2, which supersede this item.
- An undamaged wall or platform has one interior body covering its whole body
  rectangle. Section damage is not applied yet (only 3 `section` elements exist in
  the install).
- **Stairs** = structures whose prefab `stairdirection` is `Left` or `Right`
  (they have no `body` attribute). Geometry resolved in §3.4.1: length = rect width ÷
  cos(angle), 10 px thick, angle ±`stairangle` (≤ 75°), but anchored to the rect
  **bottom** (centre y = rect bottom + width·tan(angle)/2), not the rect centre; flips
  toggle the direction (a Y flip anchors to the top); construction leaks two extra
  bodies.
- **Door body size**: resolved by `doors.md` §3.1: leaf `<Sprite>` size × instance
  scale ((int) truncation), centred on the rect centre, not the item rect. Body
  enabled/disabled and outside fixture mask per `doors.md` §3.3, §4.4–§4.5; broken
  doors become sensors, not disabled (`doors.md` §7).
- **A sub without hulls**: a static body with a single 1 × 1 display-unit rectangle,
  density 1 (UNVERIFIED: the unit).
- Static subs (§3.3): `type` `Outpost`, `OutpostModule` or `Ruin`
  (case-insensitive). UNVERIFIED for other types (wrecks, beacon stations).
- `<StaticBody>` sizes are × instance scale like `<Body>` (UNVERIFIED).

## 4. Farseer (this fork) vs Box2D 2.x: differences that change results

Baseline: **Box2D 2.3.1**. The fork is mostly 2.3-era, with some 2.2-era code (marked)
and Farseer/Barotrauma additions. Box2D 2.4 changed several of the same areas
(revolute/prismatic joints, broad-phase pair order, edge collision, multiplier 4.0),
so **2.4 is not a suitable base**.

"Confirmed" = read in the fork's code and compared with Box2D 2.3.1 source.

### 4.1 Constants

- **D1** Fat-AABB extension is **0.2** m (Box2D 0.1). Changes when proxies move in
  the tree and therefore pair timing and contact order. Confirmed.
- **D2** Solver iterations 1/1 and CCD off are game settings (§1.3), not library
  differences, but any scene test must use them.

### 4.2 Broad phase

- **D3 Pair order is not sorted.** Box2D 2.3 collects candidate pairs, sorts them by
  (lower proxy id, higher proxy id), removes duplicates, then creates contacts in that
  order. The fork **does not sort**: pairs are reported in discovery order — for each
  proxy in the **move buffer** (in buffer order), the tree query order (depth-first,
  using a stack: a node's second child is visited before its first) — and duplicates
  are dropped by remembering already-reported pairs (key = lower id + higher id·65536)
  so the **first discovery wins**. Each pair is reported as (lower id, higher id).
  This decides the order of new contacts in the contact list and in body contact
  lists, hence island order and solver order. Confirmed (the sort is commented out in
  the fork; Barotrauma modification, derived from the comments).
- **D4** The duplicate key above collides when a proxy id reaches 65 536 (e.g.
  (65 536 + a, b) and (a, b + 1)), which would silently drop a real pair. Reachable
  only with ≥ 65 536 live proxies (a huge level). UNVERIFIED whether any level gets
  there; verify by counting proxies after loading the largest vanilla level.
- **D5 Move-buffer order after solving.** After island solving, proxies of moved
  bodies are synchronised in **body creation order (oldest first)**; Box2D iterates
  its body list newest first. With D3, this order matters. Within a body, fixtures
  are processed in fixture creation order (Box2D: newest first). Confirmed.
- **D6 Tree insertion heuristic.** When inserting a leaf, the descent stops (new
  sibling at the current node) only if the cost of creating a parent here is below
  child 1's cost **and child 1's cost is below child 2's** (Box2D: below both
  children's costs); otherwise it descends into the cheaper child (child 2 on ties).
  Different tree shapes → different query order (D3). Confirmed.
- **D7 Same-body skip in pair queries (owner tags).** Every tree node carries an
  "owner body" tag, set when a proxy is placed on a leaf and never cleared when a node
  is freed or reused. During the pair search for a moved proxy, any node whose tag
  equals the querying proxy's body is skipped together with its subtree (game AABB
  queries do not use the tag). **This never changes results**: the node pool behaves
  exactly like Box2D 2.3.1's (free list, last freed first; creating a proxy allocates
  the leaf first and then, if the tree was not empty, the new parent; destroying a
  proxy frees the parent first, unless the leaf was the root, and the leaf last;
  moving a proxy frees its parent and immediately allocates it again; the pool
  rebuild routines that could mix roles are never called). With that order a node
  that was once a leaf is only ever reused as a leaf (whose tag is overwritten before
  any query), and internal nodes never carry a tag. So the skip only hides leaves of
  the querying body itself, which pair creation rejects anyway, and hidden same-body
  pairs leave no state behind. Abyssal may implement it as "skip same-body leaves" or
  omit it. Confirmed by code reading (allocation order compared with Box2D 2.3.1).
- **D8 Body-level mask pre-filter.** During the pair search, for each candidate
  **leaf** N (body BN) found while querying for the moved proxy Q (body BQ), the
  pre-filter is applied only when BN's fixtures all have the same mask **and** BQ's
  fixtures all have the same categories (each body keeps these two "all fixtures
  agree" flags). When applied, the candidate is skipped unless
  (BN.mask & BQ.categories) ≠ 0 and (BQ.mask & BN.categories) ≠ 0, using the bodies'
  **cached** body-level values. A skipped candidate is **not remembered**: it is not
  added to the "already reported" set (D3), so the same pair can still be reported in
  the same pair search when it is discovered from the other proxy (if that proxy is
  also in the move buffer), and in any later pair search. The test expression is
  symmetric, but the gate is not: seen from the other side the gate requires BQ's
  masks to agree and BN's categories to agree. A pair is therefore rejected in one
  direction and accepted from the other exactly when one gate holds and the other
  does not.
  Cached values: setting a body's categories or mask sets the cache and every
  fixture; adding/removing a fixture or changing one fixture's mask recomputes the
  flag, and the cache is updated to the common value only when all fixtures agree
  (with one fixture: that fixture's value; with none: unchanged); otherwise the cache
  keeps its previous value. The test also reads the two values whose flags are not
  checked (BN's categories, BQ's mask), which may be stale. When the cache is
  accurate the pre-filter rejects only pairs that §2.2 rule 4 rejects anyway (it
  ignores groups, which the game does not use). Accepting too much is harmless (the
  full rule still runs); rejecting wrongly needs a stale cache with fewer bits than a
  fixture's real value. The only per-fixture filter change found in the game is the
  door "outside" fixture on the sub body (mask set to None while open), which clears
  the sub body's mask flag and leaves its cached mask at the full sub mask, so no
  wrong rejection results (derived). Confirmed (Barotrauma modification).
- **D9** Fixture proxy records are value copies: the AABB stored in a fixture's
  proxy record is the one computed at proxy creation and is not updated when the body
  moves (the tree's own fat AABB is updated). Only client drawing code (docking port,
  level wall) reads it. Abyssal must return the creation-time AABB from that query if
  it ever ports those callers. Confirmed.
- **D10** Ray casts can be pre-filtered by a category mask (proxies whose fixture
  categories do not intersect it are skipped). Game-side only. Confirmed.

### 4.3 Shapes and narrow phase

- **D11 Polygon vertex order.** Every polygon with ≥ 4 vertices goes through the
  gift-wrap hull (start at max x, lowest y on ties; counter-clockwise; collinear
  points: farther one kept), **including rectangles** (Box2D's box helper skips the
  hull and keeps (−,−),(+,−),(+,+),(−,+)). Hull output, exactly: the first vertex is
  the input vertex with the greatest x; among equal x the smaller y; among exact
  duplicates the earliest index. Then, from the current hull vertex, the next one is
  chosen by scanning all input vertices in index order and keeping the candidate
  such that every later vertex is not clockwise of it (a vertex strictly clockwise
  of the current candidate edge replaces it; an exactly collinear one replaces it
  only if farther away); the walk stops when it returns to the first vertex.
  Interior and collinear-nearer points are dropped. The result is counter-clockwise.
  Example: the factory rectangle (−,−),(+,−),(+,+),(−,+) becomes
  (+,−),(+,+),(−,+),(−,−). Rotated rectangles start at whichever rotated corner wins
  the exact float comparison. Triangles (3 vertices) skip the hull: if their signed
  area (accumulated vertex by vertex as Σ(xᵢ·yᵢ₊₁) then − yᵢ·xᵢ₊₁, halved) is
  not > 0 (clockwise or degenerate) the **whole list is reversed**
  ([v0, v1, v2] → [v2, v1, v0]); otherwise unchanged (Box2D runs the hull on
  triangles too). No vertex welding (Box2D drops points closer than
  √(0.5·slop)). Vertex order decides edge indices, contact feature ids and
  tie-breaking in polygon collision. Confirmed.
- **D12 Mass accumulation order** follows fixture creation order (Box2D newest
  first); float sums differ in the last bits for multi-fixture bodies (sub body,
  capsules, level walls). Confirmed.
- **D13 Static bodies keep their summed fixture mass** as their reported mass (Box2D
  reports 0); inverse mass and inertia stay 0, and the centre is set to the body
  origin. Game code reads it (e.g. sub-vs-outpost impact ratios). Kinematic bodies
  report 0. Confirmed.
- **D14 Polygon–polygon reference face (2.2-era).** For each polygon, the
  separating edge is found by a **local search**: in polygon 1's frame, pick the edge
  normal with the largest projection onto the vector from polygon 1's centroid to
  polygon 2's centroid; evaluate its separation and its two neighbours'; if a
  neighbour is better, keep walking in that direction while separation increases.
  Separation of an edge = (support vertex of polygon 2 for −normal, found by minimum
  dot product of polygon 2's vertices with the normal, minus polygon 1's edge vertex)
  · normal, computed in polygon 2's frame through the relative transform (polygon 1
  → polygon 2). Expression shapes: the relative transform R is Box2D's
  "inverse-of-xf2 times xf1" (MulT(xf2, xf1)) with Box2D's operand layout. The
  centroid direction is also computed through R, **not** from world centroids:
  polygon 2's centroid is mapped back into polygon 1's frame by the inverse of R
  (MulT(R, c2)), then polygon 1's centroid is subtracted. Initial edge = the first
  index with the strictly largest dot(normalᵢ, direction). Edge separation: normal
  n = R.q · normal₁ (rotation), support index = first index with the strictly
  smallest dot(v2ⱼ, n), edge vertex v = R · vertex₁ (rotation then translation),
  separation = dot(v2_support − v, n). Search: with s, s_prev, s_next for the edge and
  its neighbours (wrapping), go backwards if s_prev > s and s_prev > s_next, else
  forwards if s_next > s, else return the edge; then keep stepping in that direction
  while the next separation is strictly greater. All vector/rotation products have
  Box2D's b2Mul/b2MulT operand order (up to commutation of single + and ×, which is
  exact). First maximum wins ties. Polygon 2 is the reference if
  sepB > **0.98·sepA + 0.001** (Box2D 2.3: brute force over all edges, and
  sepB > sepA + 0.1·slop). Incident edge, clipping, manifold points and feature ids
  are as in Box2D 2.3. Confirmed.
- **D15** Edge–polygon uses the Box2D 2.2/2.3 "EP collider" (with ghost-vertex
  handling and its 0.98/0.001 tolerances) — same as Box2D 2.3.1, different from 2.4.
  Polygon–circle, circle–circle, edge–circle as Box2D 2.3, except that a normal is
  normalised without Box2D's "length below epsilon → leave unchanged" guard
  (zero-length → NaN; only in degenerate overlaps). Confirmed.
- **D16** Distance (GJK) never warm-starts from a cache: every call starts from a
  fresh single-vertex simplex (vertex 0 of each proxy). Box2D's time-of-impact
  routine reuses the cache between iterations. Only affects TOI, which is off.
  Confirmed.

### 4.4 Solver and islands

- **D17 Damping uses the clamped linear factor** v ·= clamp(1 − dt·c, 0, 1)
  (Box2D ≤ 2.2 style). Box2D 2.3+ uses v ·= 1/(1 + dt·c). Large damping values (the
  game uses 90 for frozen colliders) stop the body dead in the fork but not in 2.3.
  Confirmed.
- **D18** Contact solving, warm starting, the two-point block solver (condition
  number limit 1000), restitution bias, friction, position correction (Baumgarte,
  slop, max correction, −3·slop exit test) and island building order (seeds from the
  newest body, depth-first over the body's contact list then its joint list, both
  newest first; static bodies end propagation and may join several islands) are as in
  Box2D 2.3.1. Confirmed.
- **D19** Position correction for circle manifolds: the normal is normalised only if
  it is not exactly zero (Box2D: unless shorter than epsilon). Confirmed.
- **D20** TOI position correction uses Baumgarte 0.2 (Box2D 0.75). Unused (CCD off).
  Confirmed.
- **D21** The library's multithreaded collide/solve paths are compiled only for
  .NET Framework/portable targets; this build (netstandard2.1) always takes the
  sequential path. Confirmed from the project file and build symbols.
- **D22** No "awake body set", "active contact set" or "island set" optimisations
  are compiled in (their symbols are not defined); all loops walk the full body list
  and the full contact list as described. Confirmed.

### 4.5 Contacts and events

- **D23 Begin events can veto.** When a contact starts touching (narrow phase finds
  points and it was not touching), the fork calls, in order: fixture A's collision
  handlers (A, B), fixture B's (B, A), body A's (A's fixture, B's fixture), body B's
  (B's fixture, A's fixture); each handler returns "collide?". If any handler of
  either side returns false, the contact is **disabled for this step and marked not
  touching** — so it does not reach the solver, and next step it counts as a new
  touch again and the handlers run again. All handlers run even after a false.
  Box2D has a single listener with no veto at begin (vetoing is done per step in
  pre-solve). The game depends on this (§6.2). Confirmed.
- **D24 Separation events**: when a touching contact stops touching, or is destroyed
  while touching (bodies no longer overlap in the broad phase, a body is disabled,
  removed or changes type, a fixture removed, re-filtering), the fork calls fixture
  A's and B's separation handlers, then body A's and B's (argument order as in D23).
  A contact disabled by a veto is not touching, so it gets no separation event.
  Confirmed.
- **D25** Each update re-enables the contact before evaluating (Box2D too). The
  "pre-solve" hook is called for every non-sensor contact update, touching or not
  (Box2D: only touching). Unused by the game. Confirmed.
- **D26** Contact creation order of fixtures: the higher shape type becomes fixture
  A (circle < edge < polygon < chain), except edge–polygon keeps the edge as A — same
  outcome as Box2D's registration table. Confirmed.

### 4.6 Body API semantics

- **D27** Extra per-body flags: "ignore gravity" (gravity skipped during velocity
  integration), gravity scale (rejected if not finite), "ignore CCD". Confirmed.
- **D28** Setting a body's transform through the normal call **immediately runs a
  new-pair search** (flushing the move buffer); the "ignore contacts" variant behaves
  like Box2D 2.3's set-transform. Adding a body with the default flag also runs a pair
  search immediately. Game call sites choose explicitly (§3). Confirmed.
- **D29** Applying a force without a point applies it at the **body origin**, not the
  centre of mass (torque if they differ). Applying an impulse without a point applies
  it at the centre (no torque). Every force/impulse/torque call wakes the body
  (Box2D 2.3 also wakes by default). Confirmed.
- Disabling a body destroys its proxies and contacts (with separation events);
  enabling recreates proxies in fixture order (new proxy ids), contacts appear at the
  next pair search. Box2D 2.3's set-active behaves the same except fixture order.
- Setting the body type: as Box2D 2.3 (mass reset, static zeroes velocity, wakes,
  destroys contacts, re-buffers proxies).
- Setting fixed rotation zeroes angular velocity and resets mass (as Box2D 2.3).

### 4.7 Joints

- **D30 Joints can be disabled.** A disabled joint is skipped in constraint
  preparation and solving, but **still links its bodies in island building** and still
  blocks collision between them if collide-connected is off. Box2D 2.3 has no such
  flag. Severed limbs rely on this. Confirmed.
- **D31 Breakable joints.** After each velocity solve of an enabled joint, if
  |reaction force|² (impulse × 1/dt) exceeds its break point², the joint is disabled
  immediately (remaining iterations skip it) and a "broke" event fires. Default break
  point = float max (never breaks; its square is infinity). Confirmed.
- **D32 Weld "body B infinite mass" option** (Barotrauma): body B's inverse mass and
  inverse inertia are treated as 0 inside that joint only. Otherwise the weld joint is
  Box2D 2.3's (rigid 3×3, soft angular spring with frequency/damping, the
  zero-angular-mass fallback). Confirmed.
- **D33 Single-body mouse joint**: a mouse joint with only body A and a world target
  (no ground body; no edge on a second body). Behaviour as Box2D 2.3's mouse joint:
  spring from frequency and damping using body A's mass, the 0.98 angular velocity
  "cheat" damping at preparation, impulse clamped to dt × max force. Confirmed.
- Revolute (motor, limits with the 3×3 block solver and limit states, equal-limit
  threshold 2·angular slop), prismatic (2.3 style with limit states), distance
  (length, frequency, damping ratio): as Box2D 2.3. Revolute confirmed line by line in
  behaviour; prismatic and distance identified as the 2.3 family by structure —
  UNVERIFIED in detail; verify with joint parity scenes (§7).
- Joint property setters wake the bodies; the revolute motor-enabled, motor-speed and
  max-torque setters wake **every time** they are set, limits only when changed.
  Adding a joint does not wake; removing one wakes both bodies.

### 4.8 World API

- **D34** Bodies and joints are stored in growing lists in creation order (removal
  keeps relative order). The world body list order is what seeds islands (newest
  first) and synchronises proxies (oldest first, D5).
- **D35** Adding/removing while the world is locked (inside callbacks) is either
  rejected or queued, depending on the call; queued changes apply at the next step
  start (§1.5 step 1), in queue order. UNVERIFIED whether the game queues anything
  during a step; verify by instrumenting the queue sizes in a parity probe.

### 4.9 Recommendation for Abyssal

Port Box2D 2.3.1 (zlib, attribution in `THIRD_PARTY_NOTICES.md`) as the structural
base and apply D1, D3–D9, D11–D14, D17, D19, D23–D35. Skip TOI entirely while the game
keeps continuous physics off (keep the start-of-step sweep bookkeeping: the swept AABB
uses it). Use single-precision floats and the same expression shapes (§5).

## 5. Determinism-relevant details

- **Single thread.** The world is stepped on the game thread; the library runs
  sequentially (D21, D22). No randomness inside the physics library. Game code that
  creates bodies may use its RNG (e.g. fragment damping) — that is the caller's
  business.
- **Orders that change results** (all must be reproduced for bit parity):
  - world body list: creation order; island seeds newest first; proxy sync oldest
    first (D5, D34);
  - fixture order within a body: creation order (proxies, mass sums, D12);
  - world contact list: new contacts inserted at the **head**; collide walks
    head → tail;
  - body contact edges and joint edges: new edges at the head (newest first);
  - new contacts per pair search: D3 discovery order with the D6 tree shape and D8
    skips (D7 has no effect); proxy ids from the tree's node pool (free list, last freed first; pool
    starts at 16 nodes and doubles, the free list continuing at the old count);
  - pair searches happen at: body creation with the default flag, normal
    set-transform calls (D28), step start when a fixture was added, end of solve. The
    move buffer is flushed each time, so the **game's call pattern** shapes contact
    order;
  - island contents: depth-first order of §4.4 D18; contacts inside an island in the
    order they were reached; joints likewise;
  - polygon vertex order (D11).
- **Floating point**: everything is IEEE single precision (C# `float`). Square roots
  are computed in double and rounded to single, which equals a correctly rounded
  single square root. The .NET JIT does not fuse multiply-adds and uses SSE scalar
  arithmetic (no x87 extended precision) — UNVERIFIED for the shipped runtime;
  verify by bit-comparing a parity scene. Rust must not use FMA or fast-math, and must
  keep the same operation order (re-ordering operands of a single + or × is exact;
  re-associating is not).
- **Trigonometry**: rotations are stored as (cos, sin) recomputed from the angle with
  the single-precision `MathF.Cos`/`MathF.Sin` every time a transform is built (body
  transform sync, every joint/contact preparation). These come from the platform C
  runtime, so the original itself may differ between Windows and Linux builds.
  UNVERIFIED: whether Windows and Linux originals produce identical trajectories.
  Abyssal needs a sin/cos that matches the platform the parity data was recorded on,
  or tolerance-based comparison.
- Multiplayer does not depend on bit-identical physics: the server sends positions
  and clients correct toward them (later networking spec). Bit parity is a testing
  goal, not a compatibility requirement; tolerances are acceptable where trig
  differs.

## 6. How the game layer uses physics each tick

### 6.1 Order inside one fixed update (`GameScreen.Update`)

Summary from the physics point of view; `game-loop.md` §2 is authoritative for the full
order and its conditions.

1. Per-body draw-offset smoothing for active bodies and character colliders (does
   not touch the simulation).
2. Game session update.
3. Level update (moving level walls apply forces; client also updates particles).
4. All characters update (AI, controls; may set velocities, transforms, joints).
5. Status effects update.
6. (Client) camera.
7. Remember previous transforms of subs and active bodies (for interpolation).
8. All map entities update: items (water buoyancy/drag forces, flow forces, sub
   transitions), hulls, gaps, structures.
9. Character animation update (forces, torques, pull-joint targets, motor speeds).
10. Ragdoll update (limb/collider forces, hull changes, teleports between spaces).
11. Each loaded submarine updates (impact queue, buoyancy, drag, out-of-bounds
    forces, §6.4).
12. **`World.Step(1/60)`** — collision events (§6.2) fire inside this call.
13. Character post-physics animation update.
14. Client/server specific updates (network).

Server: same order minus client-only parts; its level update runs right before the
character update (step 4) instead of at step 3.

### 6.2 Collision events

Begin events (D23) fire during the step's collide phase, i.e. based on positions from
the end of the previous step, before that step's solve. Handlers must not modify the
world (it is locked); the game records impacts in queues and processes them in the
next update, or defers actions (e.g. finding a character's hull) to the coroutine
manager. Summary of the handlers (detailed behaviour in later specs):

- **Submarine body**: limbs → character check (may veto when the character is
  entering through a gap); queue an impact when it collides. Characters' colliders →
  the same check, no impact (exact rules §6.7). Docking port fixtures → veto.
  Everything else → queue an impact and collide.
- **Interior wall/platform**: platforms veto limbs of characters that currently ignore
  platforms; heavy limbs (mass ≥ 100) produce wall impact effects (client sounds).
- **Limbs** (`Ragdoll.OnLimbCollision`): veto contact with the character's own sub
  body and with hull fixtures when inside a sub (partial-entry rules for some
  creatures); structures of other subs/platform/stair rules; otherwise queue impacts
  (impact damage, sounds) using the collider velocity relative to the sub.
- **Items**: projectiles ignore characters and ignored bodies here (projectile hits
  are handled by the projectile's own handler); otherwise queue the impact speed
  (normal component of velocity) for sounds/damage after the first second of the
  round; the item becomes active.
- **Projectiles, melee weapons, throwables, trigger components, level triggers,
  respawn shuttle, selective colliders**: own handlers (later specs). Trigger
  components and level triggers also use separation events.

### 6.3 Submarine collisions (impact handling, summary)

Everything that touches characters is specified exactly in §6.7; this list is the
overview.

Processed in the sub's next update from the impact queue (§6.7.5):
- **Level** (cave cell or other static structure): ignored in the first 10 s of the
  round (§6.7.8); impact = relative velocity · (−normal) (normal from the level toward
  the sub); below 3 ignored; × 3; `ApplyImpact` with direction **−normal** (from the
  sub into the level) on the sub and each docked sub; destructible cells may damage
  nearby walls. Exact: §6.8.1.
- **Other sub**: impulse = (relative velocity · normal)/2 × other mass/(both
  masses, including docked subs); extra "crushing" impacts if this sub also touches
  the level. Exact: §6.7.10.
- **Limb** (§6.7.6): impact mass = limb mass (or the largest of limb, main limb and
  collider mass during an attack, × attack multiplier); above 10 the crew gets an
  impact without wall damage; if the limb is pinned against the level, the sub is
  slowed along its own direction of travel and the character takes impact damage.
- `ApplyImpact` (§6.7.7): impulse = direction × impact × 0.5, length clamped to 5;
  ignored below 3. It never pushes the sub body itself (the solver does that); every
  character inside (5 s knockback cooldown) gets Δv = impulse on each limb (speed
  capped at 10 m/s) and on its collider unless holding a ladder or controller;
  impacts ≥ 5 stun (≤ 1 s) and damage. Items inside get pushed; walls near the point
  take ranged damage. Client camera shake.
- Character entry (`CheckCharacterCollision`, §6.7.2–§6.7.4): characters already
  inside a sub never collide with any sub body; creatures that cannot enter always
  collide; otherwise the game looks for a hull just inside the contact point (three
  probes) and an open room-to-outside gap within 200 px; with a gap (or when the
  touched wall is all holes) the contact is vetoed and the character is moved into the
  hull's space in the coroutine stage of the same tick, else it collides. A breach gap
  counts only while its wall section is a hole (`wall-damage.md` §7.3).

### 6.4 Forces on the submarine

Computed in `SubmarineBody.Update` (skipped for static subs; on multiplayer clients
only the position correction runs):
- **Buoyancy**: over all hulls of the connected (docked) subs that are dynamic,
  water fraction = water volume / volume. b = 0.07 − fraction (0.07 =
  `NeutralBallastPercentage`); if b > 0 it is doubled, else limited to ≥ −0.5; while
  the "force upwards" timer runs, b is blended toward 0.1. Force = (0, b × total
  connected mass × 10) × (this body's mass / total connected mass).
- **Outside the level's horizontal bounds** (exact: §6.8.2): vertical velocity
  limited so that the sub's borders move back below the level top / above the level
  bottom; a horizontal push of 0.5 N per px past a 30 000 px margin (not scaled by
  mass), plus a quadratic term past a further 150 000 px; outward velocity stopped
  past 200 000 px beyond the margin.
- **Drag** (when speed² > 0.0001): per axis −sign(v)·v²·k·mass with k = 0.01
  horizontal, 0.05 vertical, each + attached-character mass/5000, capped at 0.1.
  "Attached-character mass" = over every joint on the sub body whose other body is a
  **limb**, the mass of that limb's character (sum of its limb masses), once per such
  joint; colliders are not limbs. A latched crawler (one limb weld + one collider weld)
  adds 23.1 / 5000 = 0.00462 (`ai-enemy.md` §15.8).
- Total force applied through the game force helper (§6.6) at the body origin
  (no torque matters: fixed rotation). If the sub is nearly still and two of its
  level contacts have opposite raw manifold normals, the total force × 100 is applied
  once more to dislodge it (exact: §6.8.3).
- Engines and other devices add forces through the same helper (later specs).
- Depth kill below the maximum entity depth: §6.8.4. Depth damage (random wall damage
  near and below crush depth, pressure sound): §6.8.5; wall side in `wall-damage.md`
  §4.5.

#### 6.4.1 Order inside the sub update, and what runs without a level

Per loaded sub, in sub-list order, `Submarine.Update` (game loop §6.1 step 11) does:
refresh the connected (docked) sub set; layer movers (not in editors); wreck/turret AI;
return if the sub has no body; **with a level only**: if the sub's world y is below the
level's maximum entity depth (−1 000 000) and its body is enabled (and it is not a
respawn shuttle), the body is stopped and disabled, everyone inside is killed (pressure)
and disabled, and the update ends (exact: §6.8.4); the debug locks (`lockx`/`locky` console commands, reset to off at
every round start) zero the matching velocity component; then the body update:

1. Process the whole impact queue (§6.7.5; one FIFO of all kinds, §6.8.6).
2. Static body (outposts, ruins) → stop here. Multiplayer client → only the position
   correction (network spec), stop.
3. total force = buoyancy (zero while `locky` is on).
4. **Level loaded only**: outside-bounds rules (§6.8.2).
5. Force-upwards bookkeeping (only when the total force points up and another sub of a
   different team without a capable crew sits on top; needs another sub).
6. Drag, when speed² > 0.0001.
7. Apply the total force through the capped force helper (§6.6: 64 m/s cap, forces
   with |F|² < 0.01 are dropped).
8. If speed² < 0.01: dislodge check over the body's touching level contacts (needs
   level cells; §6.8.3).
9. Depth damage: returns at once in the test game mode or without a level (§6.8.5).
10. Force-upwards timer −= dt × 0.1, clamped to [0, 30].

So **without a level the original still applies buoyancy and drag** (steps 3, 6, 7);
only the out-of-bounds push, the dislodge check (no level contacts exist), the depth
kill and depth damage are absent. Nothing else gates the body update: there is no
test-mode or "no level" switch for forces. The first-10-seconds rule (§6.7.8) is about
level impacts only.

**Sub editor test mode** (the editor's "test" button) starts an ordinary round in the
test game mode with **no level data**: no level is generated and the sub is placed at
world (0, 0) by `SetPosition` (the no-level placement branch does not touch the
ballast). The test mode's own start then, for every loaded sub, **neutralises the
ballast** (`pumps-vents-oxygen.md` §8) and makes outposts, outpost modules, wrecks and
beacon stations static. Physics then runs on the game screen exactly as in a round (the
editor screen itself never steps the world). Inputs:
- hull water = each hull's saved `water` attribute (default 0; every vanilla sub in the
  install saves none), then the ballast hulls are set to volume × (n − E/V) × 0.9
  (n = the last nav terminal's `NeutralBallastLevel`, E = water outside ballast hulls,
  V = total hull volume);
- neutral point = 0.07 of the total hull volume of the connected dynamic subs;
- afterwards the water changes only through the hull water simulation
  (`hull-water.md`; pumps, leaks). With no steering input a powered nav terminal asks
  the ballast pumps for fill level n (`engine-steering.md`, `velocity_y_out`), not
  n × 0.9.

Worked example (Humpback, test mode): V = 2 575 104 px²; ballast hulls (the two pumps
tagged `ballast`) 736 × 256 + 1 088 × 256 = 466 944; n = 0.386, E = 0 → fill
0.386 × 0.9 = 0.3474 → water 162 216.3 → fraction 0.062994 → b = 2 × 0.007006 =
0.014012 → (0, 0.14012 M) N, i.e. 0.140 m/s² upward; vertical drag 0.05 × M × v²
balances it at √(0.14012/0.05) = **1.674 m/s** if nothing changed the water. Once the
pumps reach fill 0.386: fraction 180 240.4 / 2 575 104 = 0.069993 → b = 0.000013:
practically neutral. A sub that is not neutralised (water 0) would get b = 0.14 →
1.4 m/s² and a terminal 5.29 m/s upward. Horizontally there is no buoyancy; a constant
push F (N) on a sub of mass M (kg) gives the terminal speed √(F / (0.01 M)): e.g.
F = 3 000 N, M = 40 000 kg → 2.74 m/s. Without drag (Abyssal's current level-less view)
the same push accelerates the sub without limit (only the 64 m/s force cap of §6.6
stops it).

For Abyssal's level-less view to match the original's test mode: neutralise the ballast
once after loading (`pumps-vents-oxygen.md` §8, Abyssal hook), then run steps 1–3,
5–7, 9–10 above every tick whenever the sub body is dynamic, with the hull water as the
water simulation leaves it, and skip only the level-dependent steps.

### 6.5 Coordinate spaces (world vs hidden)

- **World space**: the level, every submarine **body** (positioned at the sub's world
  position; fixtures in sub-local coordinates), and characters/items that are
  outside any sub.
- **Hidden space of a sub**: H + local coordinates (H from `submarine-format.md` §5
  step 3; e.g. (+50 000, 10 000 + level height) px for the first sub, far above and
  beside the level, each sub further up). Interior structures, stairs, doors, and all
  bodies of characters/items inside that sub live here, as ordinary bodies in the
  same physics world. Interiors are static frames: the sub moving does not move or
  accelerate them; the game only transfers impacts (§6.3).
- Positions: sub `Position` = body position − H (= the offset from hidden to world);
  sub `WorldPosition` = body position. An interior entity's world position = its
  hidden position + sub `Position`.
- **Leaving a sub** (ragdoll hull change to "no hull"): every limb gets
  + sub velocity, the whole ragdoll is moved by + sub `Position` (sim units),
  contacts on the limbs are disabled for that step, impact damage is suppressed for
  0.25 s. **Entering**: − sub `Position` and − sub velocity. Between two subs: both
  offsets combined (derived).
- Items: when an item's sub changes, its body is moved "ignoring contacts" by
  ± the subs' sim positions; the velocity is not changed. Item positions inside are
  hidden coordinates. The check runs in the item's update, after its components, while the
  item has an enabled body that collides with something and moves faster than 0.01 m/s on
  an axis: the hull at the item's world position is looked up (the current one first); in no
  inventory and with a dynamic body the item belongs to that hull's submarine, without a
  hull to none. The rectangle then follows the body (corner = body position ∓ half the size,
  truncated), each velocity component is clamped to ±64 m/s and contained items take the new
  submarine. A stuck projectile follows what it is stuck in instead.
- With a level, a moving item outside every hull whose body is below the maximum entity depth
  (`level-generation.md` §25) is removed.
- Docking joints act between sub bodies in world space.

### 6.6 Game force helpers (summary)

`PhysicsBody` wraps the library calls with validity checks (values outside
±1000 m/s velocity or ±1e10 force/impulse are rejected and logged) and with velocity
caps. **Capped force (exact; settled 2026-12-21)**, cap default 64 m/s:
1. Ignored entirely if the body is not dynamic, the cap is not a valid number, or
   |F|² < 0.01. A tiny force is dropped, not applied.
2. Δv := F / mass × dt (dt = f32 1/60); v' := v + Δv. If |v'|² ≤ cap² → F unchanged.
3. Otherwise:
   - if dot(v, F) > 0 (the force pushes along the current velocity), Δv is clamped to length
     max(cap − |v|, 0);
   - else if dot(v', F) > 0 (the force turns or reverses the motion), Δv is clamped to length
     cap + |v|;
   - else F is unchanged (a pure slowing force).

   In the clamped cases F := clamped Δv × mass / dt.
4. The (possibly reduced) F is rejected if a component lies outside ±1e10; otherwise it is
   added to the body at its centre.

The trigger is the **total** new speed |v + Δv|, not the speed along the force. The limits
use the **total** current speed |v|. A force perpendicular to a fast motion is therefore
clamped too (dot(v, F) = 0 falls to the second case). `ropes.md` §5.9 states the same rule.
Impulses with a cap clamp
the resulting velocity. Water forces on generic bodies: buoyancy (0, mass × 9.6 ×
multiplier), quadratic drag capped at mass × 500, angular drag −0.08 × ω × mass.
**Item water model (exact; settled 2026-12-22).** Runs in the item's update after the space check
of §6.5 for an enabled body, while the item was in water at the end of its previous update.
In water = outside every hull, or in a hull that holds water with the item's position below
the hull's surface; in a waterproof container never. Only for dynamic bodies with mass and
density above 0:
1. f := 1; in a hull f := min((water level − item y) / item rectangle height, 1), water level =
   hull bottom + water volume / hull width; f ≤ 0 → nothing.
2. moving := |v|² > 0.001; volume := mass / density.
3. Moving: front := the body's local front point — (0, h/2 + r) for a vertical capsule, (w/2 + r, 0)
   for a horizontal one, (0, r) for a circle, for a rectangle the middle of its top side when it
   is taller than wide, else of its right side; u := the velocity of that point; drag := |u|² ×
   `waterdragcoefficient` (attribute of `<Body>`, default 5; 0.5 for an item in throwing
   flight) × volume × 10, a tenth of that for bullets; the force −û × drag acts at the world
   point of −0.01 × front, so the front turns ahead.
4. Moving, or density ≤ 10: buoyancy −gravity × gravity scale × f × volume × 10 at the centre.
5. |ω| > 0.0001: torque −0.1 × ω × volume.
The drag force (at a point) and the torque skip the capped force above, the buoyancy goes
through it. An item that enters the water of a hull faster than 1 m/s downwards keeps a fifth of its velocity
(not an active projectile) and splashes [client].
 `SmoothRotate` applies a torque toward a target angle
(or sets angular velocity for kinematic bodies). These run before the step and are
part of later item/character specs; listed here because they decide the inputs.

### 6.7 Submarine body and characters (exact)

The submarine body's own side of every contact with a character body, and what the
sub does with limb impacts. The character's side of the same contacts is
`ragdoll.md` §8. Display px = sim m × 100 throughout.

#### 6.7.1 Contacts and handlers

- Sub-body fixtures (§3.3), all category Wall: **wall** fixtures (user data = the
  structure), **hull** fixtures (user data = the hull), **door outside** fixtures (user
  data = the door item; their mask is None while the door is open or its body is
  disabled, `doors.md` §3.3, §4.5, §7, so an open door's outside fixture never touches
  anything), **static item** fixtures (user data = the item; rectangles and circles).
- Character bodies collide with Wall | Level (§2.3), so the collider and every limb can
  touch all of these; limbs whose collisions are switched off (mask none,
  `ragdoll.md` §5 step 5, §2.9) touch nothing.
- On every begin event between a sub fixture and a character body (D23) two handlers
  run: the sub body's (own fixture = the sub fixture, other = the character fixture)
  and the character body's (`ragdoll.md` §8.2). Both always run; the contact is
  enabled only if both say "collide".
- The sub handler, by the other fixture's body:
  1. a **limb** → run the character check (§6.7.2) for the limb's character; if it says
     "collide", queue an impact (§6.7.5) — even when the ragdoll handler vetoes the same
     contact; return the check's answer;
  2. a **collider** (body user data = the character) → return the check's answer;
     nothing is queued;
  3. anything else (items, projectiles, level, other subs; docking ports veto) — §6.2.
- A vetoed contact is "not touching", so both handlers run again in **every step**
  while the fixtures still overlap (D23): every rule below is re-evaluated each step,
  and impacts may be queued each step.

Resulting contact, normal fixture order (§6.7.2):

| Character (ragdoll `canentersubmarine`) | Body | Wall / door / static item fixture | Hull fixture |
|---|---|---|---|
| inside any sub | any | none | none |
| outside, False | any | contact | contact |
| outside, Partial | collider, or limb with limb `canentersubmarine` false | contact | contact |
| outside, Partial | other limbs | gap search: near a gap → none, else contact (+ impact queued) | none (ragdoll veto); the sub handler still queues an impact when no gap is near |
| outside, True | any | gap search: near a gap → none + deferred entry, else contact | same |

#### 6.7.2 The character check (`CheckCharacterCollision`)

The check reads the contact's own fixture order (fixture A, fixture B as the library
created the contact), **not** the handler's (own, other) order. Order (D26, D3):
polygon vs circle → the polygon is A; two polygons or two circles → the fixture with
the **lower broad-phase proxy id** is A. Sub fixtures are polygons except the circle
parts of static item bodies; character fixtures are circles (circle limbs and
colliders, capsule ends) or polygons (rectangle limbs and colliders, capsule middle
boxes). "Normal order" = the sub fixture is A (always for a character circle against a
sub polygon); "reversed" = the character fixture is A (always for a character polygon
against a sub circle; for polygon–polygon and circle–circle whenever the character's
proxy id is lower). Abyssal's physics port reproduces proxy ids and fixture order, so
implementing the steps literally reproduces both cases.

1. The character has a submarine (it is inside any sub) → **no contact**.
2. By the **ragdoll parameter** `canentersubmarine` (the AI's override, §6.7.4, is not
   read here):
   - False → **contact**;
   - Partial → **contact** if fixture B's body is the character's collider, or fixture
     B's body is a limb whose limb `canentersubmarine` is false; otherwise go on;
   - True → go on.
3. World manifold of the contact (below): n = unit normal from A to B, p = its first
   point (world, sim).
4. ĥ = the **collider's** linear velocity normalised, or (0, 0) when it is exactly zero.
   Used for limb contacts too; not made relative to the sub.
5. Hull probes, each with the general hull lookup (`hull-water.md` §4.3, last paragraph:
   world coordinates, edges inclusive, no guess, hulls of any submarine), point
   converted to display px:
   a. p − 0.1·n (10 px against the normal);
   b. if nothing found: p − n (100 px);
   c. if nothing found: p + ĥ (100 px along the collider's heading; p itself when the
      collider is still).
   H = the first hull found, or none. In normal order n points from the sub fixture to
   the character, so a and b probe **into** the sub; reversed, they probe outward. H
   may belong to another sub (e.g. a docked one).
6. Gap requirement. If fixture A's user data is a structure (a wall fixture) whose
   sections are **all holes** (`wall-damage.md` §3.3: every section damage ≥ max
   health), skip to step 7. Otherwise search for an adjacent gap (§6.7.3) at p (display
   px) within 200 px, in the list: H's connected gaps if H exists, else every gap of
   **this** sub in global gap-list order. No gap → **contact**. (The all-holes shortcut
   applies only when the wall fixture is A; reversed, the gap search always runs.)
7. Partial → **contact** if fixture B's body is the collider, else **no contact**. In
   normal order only an enterable limb gets here, so it passes through and pokes into
   the sub (it never switches into sub space, `ragdoll.md` §12.1 step 6). Reversed, a
   Partial collider or a non-enterable limb also gets here (step 2 tested fixture B,
   which was the sub fixture) and B is not the collider, so it passes through too —
   reproduce this quirk.
8. True → if H exists, schedule the deferred entry (§6.7.4) of this character into H.
   **No contact**, whether or not H exists.

The check has no side effects other than step 8's scheduling.

World manifold (unchanged from Box2D 2.3's world-manifold initialisation; evaluated
with the bodies' transforms at the collide phase, i.e. the end of the previous step
plus transforms the game set since): circles — n = normalise(centre B − centre A), or
(1, 0) when the centres are within ε; p = midpoint between A's surface point
(centre A + r_A·n) and B's (centre B − r_B·n). Face of A — n = A's face normal in world;
for the clip point c on B: A's surface point = c + (r_A − (c − plane point)·n)·n, B's =
c − r_B·n, p = their midpoint. Face of B — the same with the roles swapped, then n is
negated so that it points from A to B. r = circle radius, or the polygon skin radius
0.01 m.

#### 6.7.3 Adjacent gap (`Gap.FindAdjacent`)

Inputs: a gap list, a world point q (display px), a distance d, and whether room-to-room
gaps are allowed (the character check: d = 200, not allowed; the ragdoll's in→out wait,
`ragdoll.md` §12.1 step 7, uses the same helper with 150 and allowed). Walk the list in
order and return the **first** gap that passes:
1. open amount exactly 0 → skip (a closed door's gap, a fully repaired breach);
2. room-to-room (linked to exactly two entries; a gap linked twice to the same hull
   counts, `hull-water.md` §4.3 step 6) and not allowed → skip;
3. breach gap (it has a connected wall, `wall-damage.md` §6): section index of the
   gap's **local** position (`wall-damage.md` §3.5, not clamped); a valid index whose
   section is **not a hole** → skip; index −1 → not skipped. Door gaps and
   designer-placed gaps have no connected wall;
4. world rect R: X = trunc(sub position.x + rect X), Y = trunc(sub position.y + rect Y)
   (f32 sum, truncated toward zero), W and H unchanged; a gap with no sub uses its rect;
5. horizontal or diagonal gap: match when R.Y − R.H < q.y < R.Y (strict) and
   |cx − q.x| < d, cx = R.X + ⌊R.W / 2⌋ (integer);
6. vertical or diagonal gap: match when R.X < q.x < R.X + R.W (strict) and
   |cy − q.y| < d, cy = R.Y − ⌊R.H / 2⌋ (integer).

A diagonal gap matches if either test passes. Only existence matters to the character
check.

#### 6.7.4 Deferred entry ("move into the hull's space")

- Scheduled through the coroutine manager with no delay, one per vetoing True contact
  per step (several bodies touching → several calls, run in scheduling order).
- Runs in the **coroutine stage of the same tick** (`game-loop.md` §1.6): after the
  world step, the post-physics animation update and the network update, before the next
  tick. Runs on every peer that steps the physics (shared code; no message of its own).
- When it runs: nothing if the character has been removed. Otherwise the ragdoll's hull
  detection (`ragdoll.md` §12.1) with world position = **H's world centre** (hull rect
  centre + its sub's position), set-submarine on, set-in-water off. From §12.1:
  - the lookup finds the hull containing H's centre (normally H itself), trying the
    ragdoll's current hull first;
  - same as the current hull (e.g. an earlier call of this tick already moved the
    character in) → nothing;
  - the **AI** says it cannot enter — an enemy AI that is latched onto a sub reports
    False even when the ragdoll parameter is True — and the hull belongs to a sub →
    the collider is pushed out of the hull (§12.1 step 5), the hull is not changed;
  - Partial never schedules (step 7 returns first); False never gets past step 2;
  - True, out → in: teleport by (−sub position, −sub velocity) (§12.2). The character
    keeps its world position, now expressed in the sub's hidden frame, and its velocity
    relative to the sub; it is **not** moved to H. Its hull becomes the lookup result
    and its submarine that hull's sub.
- From then on step 1 vetoes every sub-body contact, and the ragdoll's per-tick hull
  detection takes over (it keeps the character inside while it is near a gap,
  §12.1 step 7). Without the deferred call the character would still enter once its
  collider centre lies inside a hull rect (per-tick detection, `ragdoll.md` §5 step 7);
  the call makes entry happen as soon as the contact begins, even with the collider
  centre still in the wall or the gap.

#### 6.7.5 Impact queue and its timing

- Queued record (during the step, in begin-event order): target = the character
  fixture; v = sub body velocity − limb body velocity (both as they are at the collide
  phase); p = the first world-manifold point; normal = the manifold normal turned to
  point from the character toward the sub (negated when the sub fixture is A; limb
  impacts do not use it).
- Processed at the start of this sub's update in the **next** tick (§6.4.1 step 1),
  first in first out, before the static-body return. Dispatch by target: fixture user
  data a level cell → level; body user data a structure → level; another sub's body →
  sub–sub; a **limb** → §6.7.6. Colliders are never queued.
- Every other begin event of the sub body is queued the same way (one record per
  contact that starts touching, same fields; for a level cell the normal points from
  the level toward the sub) except docking-port fixtures; targets that match no branch
  above (items, projectiles, the level barriers, level objects) are dropped when
  processed. **All kinds share this one queue** (§6.8.6).

#### 6.7.6 Limb impacts

Inputs: the queued record, the limb L (nothing if its body is gone or it has no
character), its character C.
1. m = L's body mass, k = 1. If C's AI is an enemy AI with an active attack:
   m = max(L's mass, main limb mass, collider mass), k = that attack's
   `submarineimpactmultiplier` (default 1; vanilla values above 1 on attacks of the
   hammerheads, matriarch, bonethresher, moloch, endworm and cyborg worm, 3 to 5; three
   attacks use 0).
2. If m × k **> 10** and the sub body is not static:
   - dir = normalise(sub body position − L position) (world, sim), or (0, 1) when the
     squared distance is < 0.0001;
   - impact = min(v · (−dir), 50) × min(m / 300, 1) × k;
   - ApplyImpact(impact, dir, p, no structure damage) (§6.7.7) on this sub, then on
     each docked sub (docked-list order) with the same arguments.
3. Pinned against the level: L's contacts that are enabled, touching and whose other
   body has a level cell as user data (cave walls and extra level walls; not the
   top/bottom barriers), in L's contact-list order; N = their count. N = 0 → done.
4. For each: n = its world normal; cell = fixture B's user data if it is a cell, else
   fixture A's; if n · (L display position − cell centre) < 0 → n = −n (now from the
   cell toward the limb); add n to a sum; ApplyImpact(((−v) · n) / 2 / N, n, p, no
   structure damage) on this sub only.
5. avg = sum / N; c = (current sub body velocity) · (−avg). If c > 0.001:
   - Δ = normalise(sub velocity) × c; not finite → analytics event, stop;
   - sub velocity −= Δ — along the sub's **own direction of travel**, not along the
     normal, so motion parallel to the wall is reduced too;
   - if c > 0.1: damage = c × sub body mass / C's mass (ragdoll mass, `ragdoll.md`
     §2.8); C's last damage source = this sub; damage L directly (at p in display px,
     one impact-damage affliction (`blunttrauma`) of that strength, stun 0, sound on, no
     impulse; L's damage modifiers apply, then the 200 cap; `character-health.md`); no
     impact tolerance, no 0.1 × vitality cap, no impact-damage timer; if C is now dead and this is not a multiplayer client:
     sever every non-severed joint that has L as limb A or B, in joint order
     (`ragdoll.md` §9.5).

v comes from the tick of the touch; the sub velocity in step 5 is the current one
(after earlier queue entries of this update and the lock zeroing).

#### 6.7.7 `ApplyImpact` on the crew

Inputs: impact, dir, p (world, sim), structure-damage flag. It never pushes the sub
body (the solver does that).
1. impact < 3 → nothing.
2. I = dir × impact × 0.5, clamped to length 5. Not finite → analytics event, stop.
3. Client: if the controlled character is in this sub and its knockback cooldown ≤ 0
   (read before step 4 resets it): camera shake = max(impact × 10, current); player
   subs (no non-player sub docked) also get a camera spin (client spec).
4. Each character, in character-list order, whose submarine is this sub:
   - knockback cooldown > 0 → skip; else cooldown = 5 s (counted down by dt in every
     character update);
   - every non-severed limb: capped impulse mass × I with cap 10 m/s — new velocity =
     v + I, clamped to length 10 if longer (a limb already faster than 10 m/s is
     slowed to 10);
   - holding on = the selected secondary item is a ladder or has a controller with
     limb positions, or else the selected item has a controller with limb positions;
   - not holding on: the collider gets the same capped Δv = I; and if **impact ≥ 5**:
     damage = min((impact − T) × 10, 0.1 × max vitality), T = impact tolerance
     (variant override; **not** halved while stunned, unlike `ragdoll.md` §8.3);
     add damage with one impact-damage affliction of that strength, stun =
     min(|I| × 0.2, 2) (≤ 1 s, because |I| ≤ 5), sound on. The hit limb is the one
     whose display world position is closest to **p's sim coordinates read as display
     px** (the original passes the sim point; reproduce). Stun uses the never-lowering
     setter (`character-health.md` §10.1). A negative strength (5 ≤ impact < T) is passed
     on unchanged and handled by `character-health.md` §5 (dropped when the limb has no
     instance, lowers an existing one). The affliction is `blunttrauma`; the hit limb's
     damage modifiers apply (vanilla human limbs: × 0.5), then the strength is clamped
     to 0..`maxstrength` (200). The 0.25 s impact-damage timer of `ragdoll.md` §8.3 is
     neither read nor set here; the 5 s knockback cooldown is the only lockout.
     Examples (human, T 7.5, max vitality 100, f32): impact 5.0 → damage
     (5.0 − 7.5) × 10 = −25, a negative strength handled by `character-health.md` §5
     (no new affliction), stun min(2.5 × 0.2, 2) = 0.5 s; impact 8.0 → I = 4.0
     along dir, damage 5.0 → strength 2.5, stun 0.8 s; impact 20 → I clamped to 5,
     damage min(125, 10) = 10 → strength 5, stun 1.0 s; impact 4.9 → knockback only.
5. Items of this sub, item-list order: skip within 0.1 s (unpaused time) of the item's last
   submarine impact. An item without a body or with a non-dynamic one: when its prefab has
   `receivesubmarineimpacts`, it receives the impact (`repair.md` §5.6, not its contents) and
   the 0.1 s start. An **enabled** dynamic body inside a hull whose mass ≤ |I| gets the
   capped impulse I itself (v += I ÷ mass, the new speed clamped to 10 m/s), not mass × I, and
   the 0.1 s start. |I| ≤ 5, so bodies above 5 kg never move.
6. Ranged structure damage (`wall-damage.md` §4.4) at p (display), range impact × 50,
   damage impact × 3 with the flag, else 0 (the per-section path still runs with 0).
   Client: one collision sound from this call's result (§6.8.7; `StructureBlunt`, played
   also for 0-damage results, never for an empty result). Each call does this, so a
   level or sub impact applied to k docked subs damages the walls near p k + 1 times.

#### 6.7.8 The first-10-seconds rule

Only the **level** branch of the queue: when a game session exists and its round
duration (0 at round start, + dt in each session update, `game-loop.md` §2) is < 10 s,
the level impact is dropped completely (no `ApplyImpact`, no destructible-wall damage,
no client effects). Limb impacts, sub–sub impacts and the character check are never
affected. No game session → the rule never applies; the sub editor's test mode has a
session (but no level cells).

#### 6.7.8a Implementation status (Abyssal)

Implemented in `crates/abyssal-sim/src/sim/characters/sub_contact.rs` (check, adjacent
gap, deferred entry in `TickSet::Deferred`, limb impact queue processed at the start of
the physics stage, `ApplyImpact` on the crew) and `contact.rs` (the sub body's handler in
the shared listener); crew damage in `health/mod.rs` (`apply_crew_hits`). §6.4.1: the
viewer turns submarine forces on and neutralises the ballast once; hull water feeds
buoyancy every tick (`water::sync_submarine_water`). Since 2026-12-21 limb records run
in the one record-ordered queue of `sub_level.rs` (§6.8.6), `ApplyImpact` goes to the sub
and each docked sub, and every call runs its ranged structure damage (0 for limbs) and
collision sound; §6.7.6 step 1 uses the enemy-AI attack mass and multiplier. Since
2026-12-22 also limbs pinned against level cells (§6.7.6 steps 3–5), items (§6.7.7 step 5,
`sim/item_impacts.rs`), two submarines (§6.7.10) and the sound of the crew's damage. Not
yet: diagonal gaps use the gap's horizontal flag only. Tests: unit
tests for examples A, B, C, F; `tests/characters.rs` doorway entry and collisions;
install test `a_hammerhead_against_humpback_does_not_run_it_away` (terminal speed about
1.7 m/s, ballast water 162 216 as in the §6.4.1 example).

**Level contacts (2026-12-21; corrected to §6.8 the same day)**,
`crates/abyssal-sim/src/sim/sub_level.rs`, `level_forces.rs`, `physics.rs`:
- §6.7.5 level branch: a listener layer around every other handler records each begin
  event of a sub body with a level cell fixture with v = sub − level body velocity, the
  first manifold point and the normal turned to point from the level toward the sub. Limb
  and level records share one record counter and are processed in record order per sub
  (§6.8.6) at the start of the next physics stage.
- §6.8.1–§6.8.7 and the depth rules §6.8.4–§6.8.5 as specified; what is still missing is
  listed at the end of §6.8.9.
- Tests: `crates/abyssal-sim/tests/sub_level.rs` (depth timers 600 / 3601, frozen and
  test-mode cases, depth kill with an unkillable character, the §6.8.1 floor example, a
  side wall at 5 m/s, the 10 s rule, the −90 000 current, body order), unit tests in
  `level_forces.rs` (§6.8.2 table, vertical examples, hard limit, raw-normal dislodge
  test), `sub_level.rs` (impact value, depth ratio, unclamped sound range, sound structure
  choice) and `crates/abyssal/src/view/ice_impacts.rs` (draw counts); install test
  `abyssal-world/tests/sub_level_install.rs` (first wall pass at update 600, Humpback
  driven into a level wall: unclamped range, ice impacts).

#### 6.7.9 Worked examples

Common setup: sub position (hidden → world offset) (−40 000, −15 000) px; hull local
rect X 0, Y −20, W 200, H 200; door gap local rect X 200, Y −40, W 16, H 160,
horizontal, linked to this hull only.

A. **Entry through an open door.** Door open (gap open 1; the door's outside fixture
has mask None). A human's circle head limb touches the hull fixture's right face from
outside. Polygon vs circle → hull fixture is A; n = (1, 0); p ≈ world (−39 799.5,
−15 100) px (local (200.5, −100)).
- Steps 1–2: outside, True. Probe a: (−39 809.5, −15 100) → local (190.5, −100), inside
  the hull (0 ≤ 190.5 ≤ 200, −220 ≤ −100 ≤ −20) → H.
- Fixture A is a hull, so the gap search runs over H's gaps. Door gap: open 1, one
  link, no wall; R = (−39 800, −15 040, 16, 160); horizontal: −15 200 < −15 100 <
  −15 040 and |(−39 800 + 8) − (−39 799.5)| = 7.5 < 200 → found.
- True → entry scheduled, no contact. (The ragdoll handler said "collide" and queued its
  own impact; the contact stays disabled.)
- Coroutine stage, same tick: hull detection at H's centre (−39 900, −15 120) → H;
  teleport by (+400, +150) m and −sub velocity. Next tick the head's contacts with the
  sub body are vetoed by step 1.

B. **Closed door / intact breach.** Door closed: its gap's open amount is 0 → skipped
→ no gap → contact (the door's outside fixture is solid anyway). A breach gap whose
section has damage 0.6 × max health (leaking, open > 0) is skipped because the section
is not a hole → contact; at damage = max health the same gap counts.

C. **Distance.** The same door gap, but the touch point is at y = −15 230 (local
−230, below the gap): the horizontal test needs −15 200 < y → fails → contact, however
small the x distance. With y inside and |cx − x| = 242 → fails (≥ 200).

D. **Hammerhead ram** (`canentersubmarine` False → always contact). Head box
1.7 × 1.4 m, density 50 → 119 kg; collider capsule r 0.8, h 3.0, density 10 →
88.2 kg (the capsule's two circles count fully, §3.1); main limb (torso)
1.5 × 1.5 m, density 10 → 22.5 kg. Ramming during an attack (k = 3), closing speed along dir 10 m/s: m = 119, m × k = 357 > 10; impact =
10 × (119 / 300) × 3 = 11.9; I = 5.95 → clamped to 5 along dir. A human inside
(T 7.5, max vitality 100, not holding on, cooldown 0): every limb and the collider
get +5 m/s along dir (capped at 10 m/s); impact ≥ 5 → damage min((11.9 − 7.5) × 10,
10) = 10 → `blunttrauma` 5 on the hit limb (× 0.5), stun min(5 × 0.2, 2) = 1.0 s; cooldown 5 s, so a second ram 1 s later moves
nobody. Walls: ranged damage with amount 0 over 595 px. Same ram without an active
attack: impact = 10 × 0.39667 = 3.97 → I = 1.98: knockback only (no damage, no stun).

E. **Pinned limb.** Sub velocity (2, 2) m/s, a limb (velocity ≈ 0) caught between the
sub and a cave cell, one level contact (N = 1) with oriented normal (−1, 0).
Per-contact impact: ((−(2, 2)) · (−1, 0)) / 2 = 1 < 3 → nothing. c = (2, 2) · (1, 0) =
2 → Δ = (0.70711, 0.70711) × 2 = (1.41421, 1.41421) → sub velocity (0.58579, 0.58579):
the vertical motion is cut too. c > 0.1 → damage = 2 × 40 000 / 70 = 1 142.9 for a
40 000 kg sub and a 70 kg ragdoll; a human limb's × 0.5 gives 571.4, clamped to
`blunttrauma`'s maximum strength 200; if that kills the character, every joint of that limb is severed.

F. **Fully broken wall.** A wall fixture (A) whose sections are all holes: no gap is
needed. If a probe finds H → entry as in A; if all three probes miss hulls (a thick
outer wall far from any hull, character still) → no contact and no entry: the character
drifts into the sub's outline until its collider centre is inside a hull rect, then the
per-tick hull detection moves it in.

G. **Reversed order.** A crawler's rectangle limb (polygon) touches a wall fixture
(polygon) and the limb's proxy id is lower: A = limb, n points from the limb into the
sub, probes a and b look outward (no hull), probe c follows the heading. The all-holes
shortcut cannot apply (A is not a structure); a gap within 200 px still lets the limb
through and, if probe c found a hull, schedules entry.

#### 6.7.10 Two submarines (exact; settled 2026-12-22)

Sources: `S/Map/SubmarineBody.cs` (`OnCollision`, `Update`, `HandleSubCollision`,
`GetLevelContacts`), `S/Map/Submarine.cs` (`IsAboveLevel`, `DockedTo`).

Each of the two sub bodies has its own handler, so one touch queues one record in **each**
sub's queue; docking-port fixtures veto the contact (§6.7.1). A record (§6.7.5) seen from sub
A about sub B: v = A's velocity − B's, p = first manifold point, n = the manifold normal
turned to point from A **toward B**. Outposts and other static subs process their queue too
(the queue runs before the static return, §6.4.1).
1. A level is loaded and A's world y is above the level's top → nothing at all.
2. M_A, M_B = body mass plus the masses of the subs in its docked list (a static body
   reports its summed fixture mass, D13); ratio r = M_B ÷ (M_A + M_B).
3. impact = (v · n) ÷ 2 × r. `ApplyImpact(impact, n, p, structure damage on)` (§6.7.7) on A,
   then on each sub docked to A. B's share comes from B's own record. (`ApplyImpact` drops
   impacts below 3, so two equal subs have to close at 12 m/s to feel anything, a sub that
   hits an outpost at a little over 6 m/s.)
4. A's own level contacts (the list of §6.8.3), N of them; none → done. For each, in contact
   order: its world normal c, turned when c · (A's position − cell centre) < 0, so that it
   points away from the cell; `ApplyImpact((v · c) ÷ 2 × r ÷ N, c, p, damage on)` on A alone.
5. c̄ = mean of the turned normals; k = B's velocity · (−c̄). k > 0 (B presses A against the
   wall):
   - B's |velocity|² > 0.0001 → B's velocity −= its direction × k;
   - impact = B's (new) velocity · n; `ApplyImpact(impact, n, p, damage on)` on B, then on
     each sub docked to B.

Example: A (100 t) rests, B (300 t) rams it from the left at 8 m/s; seen from A: v = (−8, 0),
n = (−1, 0) (toward B), v · n = 8, r = 0.75, impact 3.0 → applied, direction toward B: the
crew of A is thrown to the left, against the wall that comes in. Seen from B: v = (8, 0),
n = (1, 0), r = 0.25, impact 1.0 → nothing.

### 6.8 Submarine and level (exact; settled 2026-12-21)

Sources: `S/Map/SubmarineBody.cs` (`Update`, `HandleLevelCollision`, `ApplyImpact`,
`GetLevelContacts`, `UpdateDepthDamage`), `C/Map/SubmarineBody.cs` (ice particles,
`PlayDamageSounds`, `PlayDamageSound`), `S/Map/Submarine.cs` (`Update`, `WorldPosition`,
`RealWorldDepth`, `RealWorldCrushDepth`, `AtCosmeticDamageDepth`, `IsRespawnShuttle`),
`S/Map/Levels/Level.cs` (`MaxEntityDepth`, `OutsideBoundsCurrent*` constants, `Size`,
`BottomPos`, `GetRealWorldDepth`), `S/Characters/Character.cs` (`Update` depth branch,
`Kill`), `S/Items/Item.cs` (`Update` depth removal), `S/Map/Explosion.cs`
(`RangedStructureDamage` result), `S/Map/Structure.cs` (wall list membership),
`F/Dynamics/Body.cs` (`ResetDynamics`, `Enabled`), `F/Dynamics/Contacts/Contact.cs`
(handler argument order), `X/MathHelper.cs` (`Lerp` is **unclamped**:
`a + (b − a) × t`), `Libraries/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs`
(`ToPoint` truncates toward zero).

Notation: P = the sub body position in display px (= the submarine's world position =
body sim position × 100, f32); v = the body's linear velocity (m/s); M = body mass (kg);
W = level width `Size.X`, H = level height `Size.Y` (ints, `level-generation.md` §25);
B = `BottomPos` (int); dt = f32 1/60. **Borders** = the sub's border rectangle
(`outpost-generation.md` §16.5.1: int left X, **top** Y, width, height, in the body's
local frame, extents starting at the origin); **world borders** = Borders with its
location moved by (trunc P.x, trunc P.y) in int arithmetic. Every handler below that
"applies a force" uses the capped force helper (§6.6, cap 64 m/s).

#### 6.8.1 Level impact

Record (§6.7.5): at the begin event, with the sub's fixture as "own" (the library passes
the subscriber's fixture first, D23): v_rel = sub body velocity − other body velocity (as
at the collide phase), p = first world-manifold point (sim), n = the manifold normal
(A → B) negated when the sub's fixture is A, so **n points from the level toward the sub**.
One record per contact that starts touching (a sub fixture that starts touching three
triangle fixtures of one cell records three impacts in one step).

Processing (next tick, in queue order with every other record, §6.8.6), "level" =
other fixture's user data is a level cell (cave batches, extra walls; the barriers are
not cells), or other body's user data is a structure (then there is no cell):
1. A game session exists and its round duration (f32, + dt per session update, which
   runs before the submarines in the tick) is < 10 → drop (§6.7.8).
2. w = v_rel · (−n) (closing speed); w < 3 → drop. w := w × 3.
3. `ApplyImpact(w, dir = −n, p, damage on)` (§6.7.7) on this sub. **dir = −n points from
   the sub into the level**: the crew and loose items are thrown toward the wall that was
   hit, i.e. onward in the direction of travel.
4. The same call (same w, −n, p) on each sub in this sub's docked list, in list order,
   with that sub's crew, items and camera.
5. Each `ApplyImpact` call of steps 3–4 ends with its **own** ranged structure damage
   (`wall-damage.md` §4.4) at p (display), range w × 50, damage w × 3, level-wall damage
   w × 3, no attacker, then its own client collision sound (§6.8.7). A sub with k docked
   subs therefore runs k + 1 complete passes at the same point (walls of any sub in range,
   destructible level walls, level objects), each applied before the next call starts.
6. If there is a cell, it is **destructible** (a cell of a destructible level wall,
   `level-generation.md` §24) and w > 0 (always true here): find the extra wall whose
   cells contain it; if its damage on touch > 0 (vanilla: ice spires, 50): ranged
   structure damage at p, range 500, damage = damage on touch, level-wall damage 0, no
   attacker; client: one `StructureSlash` collision sound for w from **this** call's
   result (§6.8.7). Once per impact, not per docked sub.
7. Client: ice particles (§6.8.7).

Example: a sub moving at v_rel = (3, −4) m/s touches a floor cell, n = (0, 1). w =
(3, −4) · (0, −1) = 4 ≥ 3 → 12. dir = (0, −1): I = (0, −6) → clamped to (0, −5); every
crew member (cooldown 0, not holding on) gets Δv (0, −5) on every limb and the collider
(toward the floor), impact 12 ≥ 5 → damage and stun per §6.7.7. Ranged damage: range 600,
damage 36, level-wall damage 36; docked to one shuttle → twice. Sound: `StructureBlunt`,
D = 120, range lerp(2000, 10 000, 4.5) = 38 000.

#### 6.8.2 Outside-bounds current (§6.4.1 step 4)

Runs on the authority for a dynamic body, after buoyancy, only with a level, and only when
**P.x < 0 or P.x > W** (strict). Inside 0 ≤ P.x ≤ W nothing here happens, also no vertical
rule.
1. Vertical (velocity writes, not forces). T = world-borders top (int), Bt = T − Borders
   height (int):
   - T > H → v.y := min(v.y, (H − T) × 0.01);
   - else Bt < B → v.y := max(v.y, (B − Bt) × 0.01).
   Written to the body at once (v.x kept). The sub is driven back at ≥ (distance)/100 m/s,
   i.e. the overshoot decays with a 1 s time constant; it is not merely stopped.
2. d = (P.x < −30 000) ? |P.x + 30 000| : P.x − (W + 30 000) (f32). For −30 000 ≤ P.x < 0
   the second form applies and is negative. d ≤ 0 → nothing more.
3. Hard limit, on the unmodified d: d > 200 000 → P.x < 0: v.x := max(0, v.x); else
   v.x := min(0, v.x) (written to the body). The force below still applies.
4. d > 150 000 → d := d + f32(((d − 150 000) × 0.01)²) (the product in f32, the square in
   double — exact for an f32 operand — rounded to f32 **before** the add, then an f32 add;
   corrected 2026-12-21 against the reference, which casts the power to f32 first).
5. F = 0.5 × d newtons (sim units), **independent of mass**; total force += (+F, 0) when
   P.x < 0, else (−F, 0).
6. Client: if the controlled character's submarine is this sub, camera shake
   s := max(s, min(F × 0.0001, 5)) (`camera.md` §11).

Measured from the level edge: the push starts 30 000 px out, the quadratic part
180 000 px out, the hard stop 230 000 px out (constants `level-generation.md` §25).
Drag (step 6) then uses the velocity as written here, and the total force goes through
the capped helper. **No other body** gets this current: characters have the barrier
clamps of `ragdoll.md` §5 step 11, enemy AI steers back (`ai-enemy.md`), items nothing.

| P.x (W = 100 000) | d | d after step 4 | F (N) | a for M = 100 000 kg | shake |
|---|---|---|---|---|---|
| −20 000 | −150 000 | — | 0 (vertical rule only) | 0 | — |
| −90 000 | 60 000 | 60 000 | 30 000 | 0.3 m/s² | 3 |
| −180 000 | 150 000 | 150 000 (not > 150 000) | 75 000 | 0.75 m/s² | 5 |
| −205 000 | 175 000 | 175 000 + 250² = 237 500 | 118 750 | 1.1875 m/s² | 5 |
| −230 000 | 200 000 | 200 000 + 500² = 450 000 | 225 000 | 2.25 m/s² | 5 |
| −240 000 | 210 000 (v.x := max(0, v.x)) | 210 000 + 600² = 570 000 | 285 000 | 2.85 m/s² | 5 |
| 190 000 | 60 000 | 60 000 | −30 000 | −0.3 m/s² | 3 |

At P.x = −90 000 a sub with no engine and v.y = 0 reaches the horizontal terminal speed
√(30 000 / (0.01 × 100 000)) = √30 = 5.48 m/s toward the level (horizontal drag only).
Vertical example: H = 50 000, Borders (X −1500, Y 600, W 3000, H 1200), P = (−1000.0,
50 200.7): T = 600 + 50 200 = 50 800 > H → v.y := min(v.y, −8.0): v.y = 2 → −8, v.y = −10
stays. Same sub at P.y = 49 300.0: T = 49 900 ≤ H, Bt = 48 700 ≥ B → no change.

#### 6.8.3 Dislodge check (§6.4.1 step 8)

After step 7 has applied the total force:
1. |v|² ≥ 0.01 → skip. v = the body velocity now (after the impact queue and step 4's
   writes; the force just applied is not integrated before the step).
2. L = the body's contacts, in the body's contact-list order, that are **enabled**,
   **touching**, and whose **other body** has a level cell as user data (cave wall batches
   and extra level walls; not the top/bottom barriers, not level objects, not subs) — the
   filter of §6.7.6 step 3.
3. For each pair i < j of L, in order: n_i, n_j = each contact's world-manifold normal
   **as stored** (A → B, *not* turned toward the sub). If n_i · n_j < 0: apply
   **total force × 100** once more (total force = steps 3–6 before the cap: buoyancy +
   outside-bounds push + drag), through the capped helper with the same current velocity,
   and stop (at most once per update).

No timers, counters or contact ages: "stuck" means only "slower than 0.1 m/s and two
level contacts with opposite raw normals". Consequences, all reproduced literally:
- the extra force is whatever the total force is: a sub resting on a floor that is
  slightly heavy (b < 0) is pushed **down** 100× harder; a near-neutral sub gets almost
  nothing; |100 F|² < 0.01 is dropped by the helper;
- the raw normals depend on which fixture is A (proxy-id order, §4.2 D3, §4.5 D26). With
  the sub on the same side in both contacts, "opposite" means floor + ceiling or left +
  right wall. With mixed roles one sign flips: floor + ceiling then gives a positive dot
  (no dislodge) and two floor contacts a negative one (dislodge). Abyssal's physics port
  reproduces proxy ids, so use the raw normals.

Example: v = 0, buoyancy b = 0.014 (§6.4.1 worked example), M = 100 000 kg, contact 1 =
floor cell with the sub as A (n₁ = (0, −1)), contact 2 = ceiling cell with the sub as A
(n₂ = (0, 1)): dot −1 → dislodge. Total force (0, 14 000) N (drag 0: v² ≤ 0.0001); step 7
applies it, step 8 applies (0, 1 400 000) N: Δv = 1 400 000 / 100 000 / 60 = 0.2333 m/s
< 64, not clamped; the step integrates (14 000 + 1 400 000) / M × dt = 0.2357 m/s upward.
Same scene with the ceiling cell as A (n₂ = (0, −1)): dot +1 → nothing extra.

#### 6.8.4 Depth kill (`Submarine.Update`, before the body update)

Compared coordinate: the **submarine's world position y** = the body position y in display
px (raw level/world coordinate; not the real-world depth, not relative to the level
bottom). Order in `Submarine.Update` (§6.4.1): connected-sub refresh, layer modifiers,
wreck/turret AI, return if no body, then:
- Condition: a level is loaded, world y < **−1 000 000** (`MaxEntityDepth`, strict), the
  sub body is **enabled**, and the sub is not a respawn shuttle (multiplayer only).
- Effect, in this order: `ResetDynamics` on the body (linear and angular velocity, the
  accumulated force and torque set to 0); body **disabled** (proxies and contacts destroyed,
  separation events per §4.5 D24); for every character in character-list order whose
  submarine is this sub: **kill** with cause Pressure and no affliction (no effect when
  already dead, unkillable, in god mode, removed, or on a multiplayer client without a
  network message), then **disable** it (always, even when the kill did nothing). Then the
  sub update returns: no lock zeroing and no body update this tick.
- Later ticks: the condition is false (body disabled) and the update runs normally: lock
  zeroing and the whole body update on the disabled body. The queue is empty (no
  contacts), forces have no effect (a disabled body is not integrated; forces are cleared
  at the end of every step), v = 0 (no drag, no dislodge contacts), but **depth damage
  (§6.8.5) keeps running**: the sub is far below crush depth, so its walls keep breaking
  every 5–10 s and the pressure sound keeps playing (client).
- Characters also check this themselves (`character-health.md` §7.1 step 1, `game-loop.md`
  §4.2): characters update before the submarines in a tick, so an **enabled** character
  whose own world y or whose submarine's world y is < −1 000 000 is first disabled, then
  killed (Pressure), in its own update. The sub's loop matters for characters that skipped
  their update (already disabled, a client's own unsynced character).
- Items: in the item update, an item with an enabled body that moved (|v.x| > 0.01 or
  |v.y| > 0.01, or transform dirty), is in no hull, with a level loaded and body sim y <
  −10 000 (= display −1 000 000) is queued for removal (`game-loop.md` §3.3 step 7).
  Items in the sub's hulls are not removed; the sub kill does nothing to items.
- No level → none of this.

Example: world y −1 000 000.5 → kill; exactly −1 000 000 → nothing. Outside a campaign
with the parameter `Height` 50 000 the limit is the real-world depth (1 000 000 + 50 000 +
80 000) × 0.01 = 11 300 m. The sea floor is clamped to ≥ −1 000 000 and the bottom barrier
sits above it, so normal play never reaches the limit (only teleports, console commands,
mods).

#### 6.8.5 Depth damage (§6.4.1 step 9)

State per sub body, set when the body is built (every sub load): pressure-sound timer
τs = **10**, depth-damage timer τd = **10**. In each body update after step 8:
1. Test game mode → return. No level → return.
2. Not at **cosmetic damage depth** → return (both timers frozen). D = real-world depth of
   the sub's world y (`level-generation.md` §25); Cs = the sub's crush depth = min
   `CrushDepth` over its wall-list structures that **have a body** and are **not
   indestructible** (cached; +∞ without any → never cosmetic); Cl = the level's real-world
   crush depth. Cosmetic: D > Cl − 500 **and** D > Cs − 500.
3. τs −= dt. If τs ≤ 0: c = clamp((D − (Cs − 500)) / 500, 0, 1) (uses the sub's Cs);
   client: pressure sound (damage type `pressure`, D_s = lerp(0, 100, c), at P +
   `Rand.Vector(len)` with len = U(0, min(Borders width, Borders height)), range 20 000,
   gain 1 + 2c, `world-audio.md` §9); then τs := U(5, 10) (every build).
4. τd −= dt. If τd ≤ 0 **and** (no game session, or round duration **> 60**): for each
   structure in **wall-list order** (structures whose prefab has a body, including ones
   whose collision is disabled and indestructible ones) whose submarine is this sub:
   - past = D − the wall's `CrushDepth`; r = clamp(past / 500, 0, 1);
   - one draw u = U(0, 1); u > lerp(0.1, 1, r) → next wall;
   - if past > 0: ranged structure damage at the wall's world position (centre), range
     100, damage lerp(50, 500, r), level-wall damage 0, no attacker (`wall-damage.md` §4.4,
     applied at once); client: `StructureBlunt` with D_w = U(0, 100) at the wall's world
     position, range 2000, no tags;
   - client: if the controlled character's submarine is this sub, camera shake
     s := max(s, lerp(10, 50, r)) — for **every wall that passed the draw**, also when
     past ≤ 0 (then r = 0 → 10).
   After the loop τd := U(5, 10).
   If τd ≤ 0 but the round is not yet past 60 s, nothing is reset: τd keeps falling and
   the wall pass runs in the first update in which the round duration is > 60.

The 60 s grace therefore gates **only** the wall pass; the timers and the pressure sound
run from the start. All draws are **unsynced**. Order within one update when both fire:
(client) len, angle, the damage-sound selection draws (`world-audio.md` §2.3); τs; then per
wall: u, and if past > 0: the ranged damage's own draws (client particles), D_w, the §2.3
draws; finally τd. The unsynced stream is randomly seeded in the original (`random.md`
§3.1), so values are never a parity target; the order only fixes Abyssal's seeded tests.

Timeline example (campaign session, sub spawned at cosmetic depth): updates 1…600 lower both
timers from 10; at update 600 τ = −1.95e-5 (f32) → the pressure sound plays, τs := U(5, 10);
τd ≤ 0 but the round duration ≈ 10.0 → no wall pass, τd keeps falling. Update 3601: round
duration 60.0159 (f32 sum of dt) > 60 → wall pass, τd := U(5, 10). From then on the two
timers are independent.

Wall example: `wall-damage.md` §14.8 (ratio 0.5 → chance 0.55, damage 275). A second wall
of the same sub with crush depth 3600 m at D = 3250 m: past −350, r = 0 → passes when
u ≤ 0.1, no damage, but the camera shakes 10.

#### 6.8.6 One impact queue, in record order

The original keeps **one FIFO per sub** for every queued kind (level cell, structure, other
sub, limb), in the order the begin events fired during the step (contact update order of
the collide phase; CCD is off, so no TOI events). The kind only selects the handler. The
order is observable:
- the crew's 5 s knockback cooldown (§6.7.7 step 4): only the first `ApplyImpact` of the
  update that reaches a character moves, damages and stuns it; with a level impact and a
  limb impact in the same step, the one recorded first decides the crew's Δv direction
  (level: into the wall; limb: away from the limb) and whether there is damage;
- the items' submarine-impact cooldown, likewise;
- §6.7.6 step 5 reads the current sub velocity, which earlier limb records changed;
- ranged structure damage (holes, gaps, broken level walls) is applied in queue order.
Processing limb records and level records as two separate queues is therefore wrong.

#### 6.8.7 Client effects of level impacts

- **Collision sound** (after each ranged-damage call of §6.8.1 steps 5–6; `ApplyImpact`
  of limb and sub impacts the same): nothing if impact < 3; nothing if the ranged-damage
  result is **empty**. The result holds every structure that has a body, is not a
  platform, has its centre within 3 × range and at least one section with factor > 0 —
  also when the damage is 0 (limb impacts) and for indestructible walls. Chosen
  structure: walk the result in insertion (wall-list) order; the first entry is taken,
  a later entry replaces it only if its total is **strictly** larger. Sound type
  `StructureBlunt` (`ApplyImpact`) or `StructureSlash` (touch damage), D = impact × 10, at
  p (display), range = lerp(2000, 10 000, (impact − 3) / 2) **unclamped**, tags = the
  chosen structure's tags; then `world-audio.md` §2.3. Level impacts have impact ≥ 9, so
  their range is ≥ 26 000 (impact 12 → 38 000); limb impacts of 3–5 give 2000–10 000.
- **Camera**: `ApplyImpact` step 3 (§6.7.7) per call.
- **Ice particles** (after steps 1–6, i.e. only for impacts that were not dropped): w₀ =
  v_rel · (−n) (before × 3), N = trunc(min(w₀, 10)), f = clamp(w₀ / 10, 0, 1), q = p in
  display px; all draws unsynced, in this order per particle:
  1. 5N × `iceshards`: position q + `Rand.Vector(U(1, 50))` (draws: length, angle),
     velocity (`Rand.Vector(0.9)` + n) × U(100, 10 000) × f (draws: angle, speed);
  2. N × `iceexplosion`: m = U(0, 1) first; position as above; velocity
     (`Rand.Vector(0.5)` + n) × m × 500 × f; if the particle was created: its velocity
     change multiplier := m × U(0, 1), its size × max(m, 0);
  3. if w₀ > 5: N × `iceburst`: position as above; rotation = angle of (n with y negated
     + `Rand.Vector(0.25)`), speed 0.
  (`particles.md` covers what a created particle does with these.)
  Example: w₀ = 4 → N = 4, f = 0.4: 20 shards, 4 explosions, no bursts.

#### 6.8.8 Test plan

Unit tests (no level generation needed; hand-built bodies):
1. Outside bounds: the §6.8.2 table (F, hard-limit writes, shake), both sides, P.x exactly
   0 / W (nothing), P.x = −30 000 (d = 0, nothing), the vertical examples (top and bottom,
   `else if`), and a mass change that must not change F.
2. Dislodge: the §6.8.3 example in both fixture-role variants; |v|² = 0.0101 → skipped;
   a heavy sub (b < 0) gets a downward extra force; a non-level contact pair is ignored.
3. Level impact: the §6.8.1 example — crew Δv (0, −5) toward the floor, two ranged
   passes with one docked sub, the 10 s rule, w = 2.9 → nothing.
4. Queue order: one step with a limb record before a level record and the reverse; the
   crew's Δv follows the first one (cooldown).
5. Depth kill: y = −1 000 000 (nothing) and −1 000 000.5 (body disabled, zero velocity,
   every character in the sub dead (Pressure) and disabled; an unkillable one disabled
   only); the next ticks still run depth damage on the disabled body.
6. Depth damage: the §6.8.5 timeline with a seeded unsynced stream (sound at update 600,
   first wall pass at update 3601), shake for a passing wall with past ≤ 0, no grace in
   the test mode (nothing at all), timers frozen above cosmetic depth.
7. Sounds: empty ranged result → no sound; a 0-damage result picks the first wall;
   range for impact 12 = 38 000.
Parity (needs the running game, UNVERIFIED until done): drive a sub past x < −30 000 in a
non-campaign level (console `teleportsub`, then let it drift out) and log its
velocity each second with no engine: it must approach 5.5 m/s for M = 100 000 kg at
60 000 px past the margin (scale by the logged mass).

#### 6.8.9 Abyssal implementation differences

Found 2026-12-21 against `crates/abyssal-sim/src/level_forces.rs`, `physics.rs`
(`apply_submarine_forces`, `level_contact_normals`), `sim/sub_level.rs`; **all fixed the
same day** except where noted:
1. **Fixed.** Outside-bounds force: F = 0.5 × d N, mass-independent, d from the 30 000 px
   margin, quadratic term past 150 000, hard limit at d > 200 000 (`level_forces.rs`).
2. **Fixed.** Vertical rule from the world borders' top / bottom (own borders kept per sub
   body in `physics.rs`), `else if`, velocity written.
3. **Fixed.** Dislodge uses the raw A → B normals, filtered by the other **body**'s user
   data (cave batches and extra walls).
4. **Fixed.** Level `ApplyImpact` with dir = −n.
5. **Fixed.** One queue in record order: the character listener and the level layer share
   a record counter; `sub_level::submarine_level_update` merges limb and level records
   per sub and sorts them by record number.
6. **Fixed.** Every `ApplyImpact` call (level and limb records) plays `StructureBlunt`
   from its own ranged-damage result (limb calls run the ranged pass with damage 0);
   the touch damage plays its own `StructureSlash`; no sound for an empty result;
   first-entry / strictly-larger choice; unclamped range.
7. **Fixed.** Touch damage only for destructible walls (`LevelRuntime::damage_on_touch`
   returns 0 for walls that are not destructible).
8. **Fixed.** Depth kill: velocities, force and torque reset, body disabled, every
   character of the sub killed (Pressure) and disabled, respawn-shuttle exception, records
   kept for the next update; a disabled body still runs the depth damage. The character's
   own check (`character-health.md` §7.1 step 1) disables, kills and stops, and also
   compares its submarine's world y. Difference left: Abyssal's own check runs inside the
   health step of the character update (after the dead / frozen checks), not at its very
   start, so an already dead character below the limit is disabled only by the sub's
   loop.
9. **Fixed.** Depth damage: two timers starting at 10, grace gates only the wall pass,
   redraws after the sound / after the wall loop, shake for every wall that passed the
   draw, pressure offset from min(own borders width, height), walls = every wall-list
   structure of the sub.
10. **Fixed.** Ranged damage runs inside each `ApplyImpact` call and wall step, before the
    next call and the next sub's update.
11. **Fixed:** ice particles (`crates/abyssal/src/view/ice_impacts.rs`, from
    `Simulation::take_level_ice_impacts`). Items in `ApplyImpact` (§6.7.7 step 5), limbs
    pinned against level cells (§6.7.6 steps 3–5) and sub–sub impacts (§6.7.10): done
    2026-12-22, tests `a_limb_between_the_submarine_and_the_floor_is_crushed`
    (`tests/sub_level.rs`), `submarines_that_collide_shake_their_things`
    (`tests/loose_items.rs`).
Order inside the sub update: Abyssal runs §6.4.1 steps 1 and 9 for every sub in
`sub_level.rs`, then steps 3–8 for every sub in the physics scene (before the step). The
only reads this can change: sub k's dislodge check sees level-wall contacts after later
subs' impacts and depth passes have broken walls (the original: before).

### 6.9 Loose items (exact; settled 2026-12-22)

Sources: `S/Items/Item.cs` (`Update`, `UpdateTransform`, `FindHull`, `ApplyWaterForces`,
`OnCollision`, `ReceiveImpact`, `Drop`), `S/Map/Hull.cs` (`ApplyFlowForces`, `FindHull`),
`S/Map/SubmarineBody.cs` (constructor masks, `ApplyImpact`), `S/Items/Components/Holdable/Pickable.cs`,
`Holdable/Holdable.cs` (`Drop`), `S/Characters/Character.cs` (`Kill`), `C/Items/Item.cs` (`Splash`).

#### 6.9.1 Order in the item's update

1. The impacts queued by the last step, oldest first (§6.9.4).
2. `Always` and (not) contained effects, components (`game-loop.md` §3.3).
3. With an enabled body: when it moves (an axis faster than 0.01 m/s) or was just dropped,
   the space check of §6.5, and the removal below the maximum entity depth.
4. In water (as decided at the end of the previous update): the water model of §6.6, then the
   room's current (§6.9.2).
5. In water now? (§6.6), the plunge, `InWater` / `NotInWater` effects.

The hull of an item is looked up only in step 3; an item at rest keeps its hull. The lookup
tries that hull first (edges inclusive), so an item in two overlapping hulls stays in the one
it was in. The water check of step 5 runs every tick, also for items at rest: water that rises
over an item on the floor reaches it.

#### 6.9.2 The room's current

For every gap linked to the item's hull that is open (> 0), in the hull's gap order:
F = the gap's smoothed flow force (`hull-water.md` §5.3) ÷ max(d² ÷ 1000, 1) × dt, d = distance
from the item to the gap's centre in px. |F|² > 0.01 → the capped force of §6.6 at the body's
origin. Not divided by or scaled with the mass: a wrench flies, a crate hardly stirs. Items
outside every hull feel none (level currents are triggers, `level-objects.md`).

Example: smoothed force (8000, 0), item 100 px away: d² ÷ 1000 = 10 → 800 × dt = 13.3 N; on a
0.5 kg item 26.7 m/s², at 400 px (÷ 160) 0.83 N, 1.7 m/s².

#### 6.9.3 Through a hatch and back

The sub body's hull and wall fixtures collide with items (§3.3), and items inside a sub collide
only with the interior bodies of the hidden space. Therefore:
- **Out**: an item whose centre leaves the last hull rectangle (an open outer door, a breach)
  continues in world space at the same world position, at the edge of the hull fixture it came
  from, which pushes it away. The velocity is not changed: the sub's own speed is not added.
- **In**: the hull fixture is solid, an open door or a hole only switches off the wall or door
  fixture. A slow item is held at the hull's edge; it gets in when its centre lies inside a hull
  at an update, i.e. when it moves further in one step than from the edge to its half size
  (a thrown grenade at 10 m/s: 17 px per step), or when it was dropped there by somebody inside.
- **Through the floor's skin**: continuous collision is off (§1.3), and a hull usually ends where
  its floor begins. A thing that falls faster than its half size (+ 2 px) per step can end a step
  with its centre below the hull: it is then outside (step 3 of §6.9.1) before the floor has
  stopped it. In world space it has no contacts until the end of the next step, so it sinks one
  step further; then the wall fixture pushes it up (or down, past the middle of the floor) while
  the hull fixture above keeps it from coming back. Most come back by themselves in that first
  moment; some stay in the floor's upper edge, counted as outside, or drop out below. Read from
  the reference step by step (lookup, space change, solver order, no safeguard anywhere); the
  share is ours: let go 90–102 px above the floor, 24 of 543 revolver rounds, 4 wrenches, 1 oxygen
  tank, no crate (Humpback, Dugong, Remora). **UNVERIFIED** in the running game: test mode of the
  submarine editor, Humpback, drop 100 single revolver rounds in the airlock access and count
  those that cannot be picked up; about 5 are expected.
  **Abyssal differs** (user decision 2026-12-22: things dropped aboard must not get lost through the
  floor). An item that would leave its submarine for open water stays aboard unless it went through
  an opening:
  - *Opening*: a gap of the hull it was in that leads outside (not room to room) and is open (> 0),
    on the side where the item passed the hull's edge, with the item's centre within the gap's
    height (width for vertical gaps) ± its half size.
  - Its hull is the one it was in; just let go and in no hull, the nearest of its submarine.
    More than 64 px beyond that hull it is outside, as in the original (moved by other means).
  - Up to 12 px beyond the edge nothing is moved: it keeps hull and submarine, and the floor or
    wall of the hidden space pushes it back. Farther out its centre is put back inside by its half
    size and the outward velocity is taken away.
  This only concerns the authority's simulation; as a client Abyssal follows the server (phase 6).
- **Between two subs** (docked ports, an item falling into a shuttle): both offsets at once.
Contents follow their container at once, at every depth.

#### 6.9.4 Impacts

- Queued by the item's own handler at every begin event (D23) of one of its fixtures that it
  does not veto, only while no session runs or the round is more than 1 s old: s = own body
  velocity (at the collide phase) · direction toward the other body. Negative when the other
  body catches up with it. A capsule that lands on its side queues one impact per fixture.
- A projectile queues nothing for character fixtures, for bodies it ignores and for the
  submarine it is let through (`handheld-weapons.md`).
- Processed as `repair.md` §5.6 says, in item-list order. Contained items with a body get the
  same s, recursively.
- Submarine impacts: §6.7.7 step 5.

#### 6.9.5 Dropping

A dropped item gets its body back with velocities 0, at the hand (`inventory.md` §8.3), in the
**dropper's** submarine or in the open water when the dropper is outside; then step 3 of §6.9.1
decides at its next update. An item taken out of a container goes to the container's place and
submarine. Which submarine the item was in before it was picked up does not matter.

**Death** (`character-health.md`): a character that dies drops what it holds in its hands, right
hand first, unless its hands are locked (handcuffs) or the cause is a disconnect; an item that is
also worn at that moment stays on.

#### 6.9.6 Implementation status (Abyssal)

`crates/abyssal-sim/src/sim/item_bodies.rs` (space, water, current; the update runs right after
the item loop instead of inside it), `item_impacts.rs` (blows; received in the item loop),
`item_contacts.rs` (what the step notes), `inventory/ecs.rs` `give_body` (dropping),
`effects/triggers.rs` `let_go` (death). Differences:
- the current ignores gaps of another submarine; in the original their hidden coordinates are
  so far away that the force is dropped (docked hatches);
- a queued blow needs the whole contact to collide, not only the item's own handler;
- a carried item that feels submarine impacts is skipped; no vanilla item is both.
Tests: `crates/abyssal-sim/tests/loose_items.rs`; with the install
`crates/abyssal-world/tests/loose_items_install.rs` (Humpback: a flooded room, the airlock,
nitroglycerin, a save round trip, the time of 500 items).

## 7. Test plan

All scenes run with the game's settings (gravity −9.82, 1/1 iterations, CCD off,
sleep on, dt as in §1.4) and record, per step, every body's position, angle, linear
and angular velocity (as raw float bits), awake flag, and the contact list (fixture
pair, touching, enabled, manifold point count, normal/tangent impulses) in list
order. The parity probe builds the same scene with the original library through the
game's own factory calls (`tools/parity-probe`), so the call pattern (and therefore
pair searches, D28) matches.

Unit tests (hand-written, no install):
1. Units: display ↔ sim multiply by `0.01f`/100; step dt bits; warm-start ratio 0
   then 1.
2. Rectangle vertex order after the hull step; triangle orientation fix; capsule =
   3 fixtures; mass/centre/inertia of a box, a circle, a capsule, a static body's
   reported mass (D13).
3. Damping: a body with damping 90 stops in one step (D17); damping 1 gives
   v·(1 − dt).
4. Filtering table (§2.2) including joints with collide-connected off and disabled
   joints (D30); body-level pre-filter case (D8).
5. Broad phase: a scripted sequence of proxy adds/moves/removes produces the same
   pair order as the fork (D3), the same tree shape (D6) and node ids; D7 has no
   effect (a churn test that never sees a tagged internal node suffices).
6. Polygon reference face choice on near-ties (D14), feature ids stable across steps.
7. Begin/separation event order and veto semantics (D23, D24): a vetoing handler is
   called every step while overlapping; no separation event after a veto.

Parity scenes (original vs Abyssal; first goal bit-exact on the recording platform,
fallback tolerance 1e-4 m / 1e-4 rad over 600 steps):
1. **Falling box**: one dynamic 1×1 box (density 10) onto a static ground box;
   compare landing, sleep time.
2. **Stacked boxes**: 10 boxes stacked, then a pyramid of 15; compare per step, the
   contact order and the sleep step.
3. **Ragdoll drop**: a human ragdoll built from a vanilla ragdoll file (read from
   the install, ignored test) with its collider, revolute joints with limits/motor and
   disabled pull joints, dropped onto a static floor; then sever one joint and
   continue (D30).
4. **Sub against a level wall**: a sub body built from a small vanilla sub (install,
   ignored test) driven by a constant force into a static triangle-fixture level body;
   compare penetration, impact events (count, order, normals) and resulting velocity.
5. **Fast projectile**: a small dynamic body at 60–120 m/s toward a thin static
   wall; compare tunnelling vs hit (CCD off) and the translation clamp at > 120 m/s.
6. **Enable/disable churn**: a body disabled and re-enabled next to others for many
   steps (proxy id reuse, D3/D8) — compare contact lists.
7. **Docking**: two sub bodies joined by the soft weld and by the distance joint.
8. **Space transfer**: a character leaving and entering a sub (velocity and position
   offsets, §6.5) — game-level, after the character spec exists.
9. **Entry through a door** (install, ignored): a human swimming into an open airlock
   door of a vanilla sub in test mode; record the tick on which the character's
   submarine changes, its hidden position and velocity, and the sub-body contacts that
   were vetoed (expected: the tick of the first touch, §6.7.9 A).
10. **Hammerhead ram** (install, ignored): a hammerhead with an active attack driven
    into a vanilla sub with a human inside; record the crew's limb/collider velocities,
    stun, damage and knockback cooldown after each queued limb impact (§6.7.9 D).
11. **Level-less forces** (install, ignored): Humpback in test mode, no input, 600 s;
    compare the ballast water and body velocity per tick (neutralisation, buoyancy,
    vertical drag, §6.4.1).

Game-level unit tests for §6.4.1 and §6.7 (hand-written fixtures, no install):
1. Character check matrix: ragdoll `canentersubmarine` False / Partial / True × body
   (collider, enterable limb, non-enterable limb) × sub fixture (wall, hull, door
   outside, static item) × gap near / absent × inside / outside, in normal fixture
   order; expected contact, veto, queued impact and scheduled entry as in the
   §6.7.1 table. The Partial rows also in reversed order (§6.7.2 step 7 quirk).
2. Probe order: hull only reachable by probe b (10 px misses, 100 px hits); only by
   probe c (heading); collider at rest (probe c = p); reversed order probes outward.
3. Adjacent gap: strict bounds on both axes, integer centre (odd width), truncation of
   negative world-rect coordinates, open exactly 0, room-to-room (including one hull
   linked twice), breach section hole / not hole / index −1, diagonal gap passing
   either test, first match in list order, fallback to the sub's gap list without H.
4. All-holes shortcut: works with the wall fixture as A, not when reversed; one
   intact section disables it.
5. Deferred entry: character still outside after the step, inside after the
   coroutine stage of the same tick; several touching bodies → one teleport; a
   latched enemy (AI says False) is pushed out instead; removed character → nothing.
6. Limb impact: example D numbers, the strict > 10 threshold (m × k = 10 → nothing),
   v·(−dir) capped at 50, static sub skips the impact part, docked subs get the same
   impact.
7. Pinned limb: example E, two contacts with opposite normals (avg 0 → nothing), the
   non-finite guard, severing only when dead and not a client.
8. `ApplyImpact`: below 3 nothing; clamp to 5; knockback cooldown 5 s; ladder and
   controller exceptions (collider and damage skipped, limbs still pushed); a limb at
   15 m/s slowed to 10; stun 1.0 s at |I| = 5; damage limb chosen with p's sim
   coordinates; negative strength dropped.
9. First 10 s: a level impact at round duration 9.99 s dropped, at 10.0 processed; no
   session → processed; limb impacts processed at any time.
10. Level-less forces: §6.4.1 numbers with the water held fixed (fill 0.3474 →
    0.140 m/s² at rest, terminal 1.674 m/s within 1e-3 after 60 s; water 0 → 1.4 m/s²,
    5.29 m/s), horizontal terminal speed for a constant force, `locky` → no buoyancy
    and zero vertical velocity, static sub → no forces.
11. Stair body (§3.4.1): `stairsleft3` numbers (centre (−4.90, −2.02) m, length
    3.5921 m, angle −a); a `Right` stair; H = W·tan(a) (slope meets both corners);
    flipped in X (direction toggled, same anchor), flipped in Y (anchored to the top),
    rotation ≠ 0 with a body offset; and, if reproduced, the leaked extra bodies at the
    file-frame rect (count 2, or 3 with a non-1 scale).

## 8. Out of scope / later specs

- Ragdoll animation (walking, swimming, climbing, limb forces and targets), character
  collider state machine, impact damage formulas.
- Water: hull water volumes, flow forces on bodies, item/character buoyancy details.
- Projectile flight logic, hitscan, sticking, melee hit detection.
- Level generation (cells, triangulation), level objects and moving walls.
- Network position sync and correction (`PosInfo`, smoothing, lag compensation).
- Ray-cast helpers (`Submarine.PickBody`, `Physics.Raycast`, `TestPoint`) and their
  ordering rules.

## Open questions / UNVERIFIED

1. Exact float bits of derived constants (§1.3).
2. Whether the proxy-count limit of D4 is reachable in vanilla levels.
3. ~~Real-game impact of the stale node tag (D7).~~ Resolved: none (§4.2 D7).
4. Prismatic and distance joints line-by-line equality with Box2D 2.3 (§4.7).
5. JIT floating-point behaviour and Windows vs Linux trig differences (§5).
6. Whether anything is queued during a step (D35).
7. Chain shapes unused (§3.9); ~~door outside-fixture mask toggling details (§3.5).~~
   Door part resolved: `doors.md` §3.3, §4.5, §7.
8. Item velocity on sub transitions (§6.5).
9. §6.8.2 out-of-bounds current: derived from the source only; the drift observation of
   §6.8.8 (parity) is not done yet.

## Implementation status

`crates/abyssal-physics` (ADR 0012): a port of Box2D 2.3.1 with the differences of §4
applied, written from this spec and the Box2D source only. Checked by unit tests and
hand-built scene tests (`cargo test -p abyssal-physics`); no parity scene against the
original exists yet (§7 needs the probe).

Done:
- §1.3 constants (`settings.rs`, D1), §1.5 step order including deferred changes (D35)
  and the island solve (D17 damping, D27 ignore gravity, translation/rotation clamps,
  sleep rule); iterations are configurable, the default world uses the game's 1/1 and
  gravity (0, −9.82).
- §2.2 filter rule, including joints (disabled ones too, D30) and the body-level
  pre-filter (D8).
- Shapes (circle, edge, polygon with D11, chain), mass (D12, D13), narrow phase
  (D14, D15), GJK without cache (D16), dynamic tree and broad phase (D3–D7, D9, D10).
- Contacts: D23–D26 through a listener trait the caller passes to `World::step` and to
  the calls that destroy contacts (fixtures and bodies opt in with an `events` flag);
  contact solver D18, D19.
- Joints: revolute, weld (D32), prismatic, distance, rope, single-body mouse joint
  (D33), disabled joints (D30), breakable joints (D31).
- Bodies and joints in creation order (D34); generational handles instead of pointers.

Not done:
- Continuous collision (TOI, D20): not ported while the game keeps it off.
- Wheel, pulley, gear, friction, motor and angle joints; the per-fixture
  "before collision" hook (§2.2 rule 5); the particle fluid system. All unused.
- Game layer (§2.1 names, §3 body factories, §6) and parity scenes (§7).

Decisions and findings while implementing:
- D11: implemented as §4.3 D11 states: hull for ≥ 4 vertices (start at greatest x,
  then smaller y, then earlier index; scan in index order, strictly clockwise
  replaces, collinear only if farther; interior points dropped), triangles reversed
  as a whole list when the vertex-by-vertex signed area is not > 0 (degenerate ones
  are then refused as zero-area). Tested with the factory rectangle
  (−,−),(+,−),(+,+),(−,+) → (+,−),(+,+),(−,+),(−,−).
- D7: kept (owner tags never cleared, internal nodes checked); harmless as §4.2 D7
  states. A 2000-operation churn test confirms that internal nodes never carry a tag.
- D8: implemented as §4.2 D8 states: the gate is "candidate body's masks agree and
  querying body's categories agree", the test uses the cached values, and a rejected
  pair is not remembered (it can be found from the other proxy). Flags and caches are
  recomputed on fixture add/remove (both) and on a per-fixture mask change; a
  per-fixture category change recomputes the categories flag the same way, which the
  spec does not state (UNVERIFIED).
- D31: the "broke" event is delivered after the island's solve finishes, not inside the
  velocity iteration; the joint itself is disabled immediately as specified.
- D14: implemented as §4.3 D14 states: R = MulT(xf2, xf1), direction
  MulT(R, c2) − c1, initial edge, support search, local-search steps and operands as
  listed there.
- With 1/1 iterations a five-box stack sinks about 0.015 m more than with 8/3 at the
  top but stays upright and falls asleep after about 2 s; a revolute pendulum keeps its
  length within 0.02 m over 10 s.

### Game layer (`crates/abyssal-sim/src/physics.rs`)

`PhysicsScene` builds the bodies of every submarine of a loaded `abyssal_sim::World`
in one solver world with the game's settings and steps it once per fixed tick.
Written from §1–§3, §3.11, §6 and `submarine-format.md` §5, §7 only. Tests:
`crates/abyssal-sim/tests/physics_scene.rs` (hand-written sub) and the ignored
`physics_items_stay_inside_the_hulls` in `tests/real_subs.rs`
(`ABYSSAL_GAME_DIR=… cargo test -p abyssal-sim -- --ignored`).

Done:
- §2.1 categories, XML names and the §2.3 masks as named constants
  (`physics::category`); §1.1 conversions by multiplication.
- §3.2 item `<Body>` data (`abyssal-content` `BodyDef`, `StaticBodyDef`) and item
  bodies: shapes of §3.1, density with the seeded `mindensity`/`maxdensity` draw,
  filters (default, damageable, `ignorecollision`, XML category/mask), damping,
  gravity scale, body type; created at H + rect centre, angle 0, no pair search.
- §3.3 submarine body: fixtures in the stated order and densities (walls 50, hulls
  100, doors 5 with mask None when open, `<StaticBody>` items 5), friction 0.2,
  restitution 0, fixed rotation, no sleep, ignores gravity, created disabled at H,
  enabled, then moved to the sub's world position with a pair search. Static for
  outposts/ruins and subs without hulls.
- §3.4 interior walls/platforms (density 1.5, friction 0.5) and stairs (friction
  0.8), §3.5 door bodies (disabled when open or broken), as §3.11 describes. Every
  wall/platform body, damaged or not, comes from `sim::walls` (`wall-damage.md` §3.5,
  §7.2: length rounded half to even, thickness truncated, offset rotated by the
  instance rotation, one-axis flips mirror the whole angle, rotation wrapped in f32
  radians); the §3.3 sub-body fixture uses the same centre and angle with the exact
  float body size (`wall-damage.md` §7.4).
- §3.11 hidden positions and which items get a free body.
- §6.1 physics part of the tick: submarine forces, then one world step of 1/60 s.
- §3.3 docking joints between sub bodies (weld 1 Hz collide-connected off; distance
  0.01 m, 1 Hz, damping 0.8, collide-connected on) and §6.4 buoyancy over the connected
  (docked) dynamic subs (`docking-port.md` §24, `PhysicsScene::create_docking_joint`,
  `set_connected_sets`).
- §6.4 buoyancy and drag, behind `SceneOptions::submarine_forces` (off by default:
  without a level and without ballast pumps a sub that is not exactly neutral would
  drift; the sub body then stays where it was put). The force goes through a
  capped force helper of §6.6 (`physics::limit_force`, the exact rule since
  2026-12-21: trigger on |v + Δv|, clamp to max(cap − |v|, 0) or cap + |v|, tiny
  forces dropped, range check after clamping; used by every capped force).
- Query API in sub-local display units (`item_transform`, `rest_transform`,
  `dynamic_items`); positions are computed from the body's displacement since
  creation so the large hidden offset costs no precision.

Characters (ragdolls, colliders, the §8-style contact listener through `PhysicsScene::step_with`) are implemented since in `crates/abyssal-sim/src/sim/characters/` (`ragdoll.md` status); the submarine body's own collision handler for characters (§6.3) is not.
Level bodies (2026-12-21): a round with a generated level creates every body of the level
(`level-generation.md` §18.3, §22: wall batches, extra walls, barriers) through
`PhysicsScene::with_level` interleaved with the submarines' bodies in the original's
creation order (`level-generation.md` §26, §33 "Body creation order"), with the hidden
positions computed from the level height; the extra walls' runtime (§3.6 moving walls) runs in
the level stage (`abyssal-sim/src/sim/level.rs`, hook from `abyssal-world`). The sub body
collides with them by its mask. The §6.3 level impacts, the §6.4 outside-bounds forces and
dislodge check and the §6.4.1 depth kill (exact, §6.8): see §6.7.8a "Level contacts".
Items (2026-12-22, `sim/item_bodies.rs`): an item outside every hull lives in world space, with or
without a level, changes between the water and submarines, and gets the water forces of §6.6 (§6.9).
The "force upwards" timer of §6.4 (2026-12-22): `lift_what_lies_on`, test
`a_dead_enemy_on_top_is_lifted`. Not done: the same without a level.

Findings: Humpback has 235 items with a `<Body>`, of which 56 are attached, 33
contained and 144 connected wires, so only 2 get a free body (Dugong: 0 of 238). Over
all 301 install subs 160 items get a free body; after 600 ticks none of those that
start inside the hulls' bounding box leaves it (they settle by at most ~20 px onto
the surface below them).

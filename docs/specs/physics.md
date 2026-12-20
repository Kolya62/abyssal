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
- `S/Map/SubmarineBody.cs` (submarine body, buoyancy, drag, impacts, character entry)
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
  1. every structure of the sub that has a body, is not a platform and not stairs:
     a rotated rectangle `BodyWidth × BodyHeight`, density **50**, at the structure
     rect centre plus its body offset, rotation −body rotation;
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
  1.5, friction 0.8, category Stairs.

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
  UNVERIFIED: "border" is taken as the bounding box of the sub's hulls (the same box
  as recentring); it might also include structures.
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
  radians. On a flipped axis the offset component is negated; flipped on exactly
  one axis, `bodyrotation` is negated. UNVERIFIED: all of the combination rules in
  this item (scale on the offset, its Y direction, flips, instance rotation).
- An undamaged wall or platform has one interior body covering its whole body
  rectangle. Section damage is not applied yet (only 3 `section` elements exist in
  the install).
- **Stairs** = structures whose prefab `stairdirection` is `Left` or `Right`
  (they have no `body` attribute). UNVERIFIED geometry: the 10-px-thick rectangle
  is centred on the rect centre, angle = `stairangle` (default 45, at most 75°)
  rising to the right for `Right`, to the left for `Left`, length = rect width ÷
  cos(angle).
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

- **Submarine body**: limbs → may veto when the character is entering through a gap
  (§6.3); otherwise queue an impact. Characters' colliders → entry check. Docking
  port fixtures → veto. Everything else → queue an impact and collide.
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

Processed in the sub's next update from the impact queue:
- **Level** (cave cell or other static structure): ignored in the first 10 s of the
  round; impact = relative velocity · (−normal); below 3 ignored; × 3; applied to the
  sub and docked subs (`ApplyImpact`); destructible cells may damage nearby walls.
- **Other sub**: impulse = (relative velocity · normal)/2 × other mass/(both
  masses, including docked subs); extra "crushing" impacts if this sub also touches
  the level.
- **Limb**: impact mass = limb mass (or the largest of limb, main limb and collider
  mass during an attack, × attack multiplier); above 10 the sub gets an impact without
  wall damage; if the limb is pinned against the level, the sub's velocity component
  into the level is removed and the character takes impact damage.
- `ApplyImpact`: impulse = direction × impact × 0.5, length clamped to 5; ignored
  below 3. Every character inside gets that impulse × mass on each limb (velocity
  capped at 10) and on its collider unless holding a ladder or controller; impacts ≥ 5
  stun and damage. Items inside get pushed similarly (later spec). Client camera
  shake.
- Character entry (`CheckCharacterCollision`): characters already inside a sub never
  collide with any sub body; creatures that cannot enter always collide; otherwise the
  game looks for a hull just inside the contact point (three probes) and a gap within
  200 px; with a gap (or a fully broken wall) the contact is vetoed and the character
  is moved into the hull's space (deferred), else it collides. A breach gap counts
  only while its wall section is a hole (`wall-damage.md` §7.3).

### 6.4 Forces on the submarine

Computed in `SubmarineBody.Update` (skipped for static subs; on multiplayer clients
only the position correction runs):
- **Buoyancy**: over all hulls of the connected (docked) subs that are dynamic,
  water fraction = water volume / volume. b = 0.07 − fraction (0.07 =
  `NeutralBallastPercentage`); if b > 0 it is doubled, else limited to ≥ −0.5; while
  the "force upwards" timer runs, b is blended toward 0.1. Force = (0, b × total
  connected mass × 10) × (this body's mass / total connected mass).
- **Outside the level's horizontal bounds**: vertical velocity limited toward the
  level top/bottom; a horizontal push grows with distance past the margin
  (quadratic beyond a second margin); hard limit stops outward velocity.
- **Drag** (when speed² > 0.0001): per axis −sign(v)·v²·k·mass with k = 0.01
  horizontal, 0.05 vertical, each + attached-character mass/5000, capped at 0.1.
- Total force applied through the game force helper (§6.6) at the body origin
  (no torque matters: fixed rotation). If the sub is nearly still and touches the
  level on opposite sides, ×100 extra force to dislodge it.
- Engines and other devices add forces through the same helper (later specs).
- Depth damage (random wall damage below crush depth) — later spec; wall side in
  `wall-damage.md` §4.5.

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
  ± the subs' sim positions (velocity is not changed — derived; verify). Item
  positions inside are hidden coordinates.
- Docking joints act between sub bodies in world space.

### 6.6 Game force helpers (summary)

`PhysicsBody` wraps the library calls with validity checks (values outside
±1000 m/s velocity or ±1e10 force/impulse are rejected and logged) and with velocity
caps: applying a force estimates the next velocity (F/m × dt); if it would exceed
the cap (default 64 m/s), the force is reduced so speed in the force direction does
not exceed the cap, but slowing forces are never limited. Impulses with a cap clamp
the resulting velocity. Water forces on generic bodies: buoyancy (0, mass × 9.6 ×
multiplier), quadratic drag capped at mass × 500, angular drag −0.08 × ω × mass.
Items use their own water model (buoyancy from volume = mass/density, drag at the
item's front, angular drag). `SmoothRotate` applies a torque toward a target angle
(or sets angular velocity for kinematic bodies). These run before the step and are
part of later item/character specs; listed here because they decide the inputs.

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
  0.8), §3.5 door bodies (disabled when open or broken), as §3.11 describes.
- §3.11 hidden positions and which items get a free body.
- §6.1 physics part of the tick: submarine forces, then one world step of 1/60 s.
- §6.4 buoyancy and drag, behind `SceneOptions::submarine_forces` (off by default:
  without a level and without ballast pumps a sub that is not exactly neutral would
  drift; the sub body then stays where it was put). The force goes through a
  force-helper reading of §6.6 (rejects |F| > 1e10; a speeding-up force is reduced
  so the speed along it stays ≤ 64 m/s after one step, slowing forces unchanged) —
  UNVERIFIED in detail.
- Query API in sub-local display units (`item_transform`, `rest_transform`,
  `dynamic_items`); positions are computed from the body's displacement since
  creation so the large hidden offset costs no precision.

Not done: level bodies, characters, items outside every hull living in world space
(all items are put in their sub's hidden space; one vanilla item starts outside the
hulls: a railgun shell on top of `ClownSelkieHeavilyArmed`), item water forces, sub
transitions, impacts and collision handlers (the step uses no listener), docking
joints (linked subs are independent bodies), wall section damage and the
repairable-wall sensor, `DisableCollision` on structures, the out-of-bounds forces
and the "force upwards" timer of §6.4.

Findings: Humpback has 235 items with a `<Body>`, of which 56 are attached, 33
contained and 144 connected wires, so only 2 get a free body (Dugong: 0 of 238). Over
all 301 install subs 160 items get a free body; after 600 ticks none of those that
start inside the hulls' bounding box leaves it (they settle by at most ~20 px onto
the surface below them).

# Ragdoll: character bodies (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the physical body
shared by humans and monsters: how a ragdoll is built from its parameters (limb bodies,
limb joints, colliders, pull joints, rest pose), what the per-tick ragdoll update does
(hull detection and submarine entry/exit, floor detection, collider levitation, water,
buoyancy and drag, gap flow forces, limb updates), collision vetoes and impacts, stun and
loss of control, severing, simple physics, interpolation, and where the body-related
steps sit in the character update. The animation that drives limbs is `animation.md`;
the XML is `character-params.md`. Health, afflictions, inventory, AI and attacks are
separate specs; their hook points are named.

Order inside the tick is `game-loop.md` §2, §4, §5; this spec adds the formulas. Written
in our own words; no code copied. "Derived" = follows from reading the reference source;
nothing here has been traced in the running game yet (§16 says how).

Related: `physics.md` (units §1.1, categories §2, body shapes §3.1, character bodies §3.7,
collision events §6.2, coordinate spaces §6.5, force helpers §6.6), `hull-water.md` (§2.5
surface, §5.3 smoothed gap flow force, §10), `animation.md`, `character-params.md`,
`random.md` (unsynced stream).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`F/` = `Libraries/Farseer Physics Engine 3.5/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Characters/Animation/Ragdoll.cs` (creation, colliders, joints, rest pose, main limb,
  categories, update, hull detection, teleport, floor ray, water surface, flow forces,
  collisions, impacts, severing, simple physics, frozen, position setting, distance
  check, collider bottom)
- `S/Characters/Limb.cs` (limb joints, limb bodies, pull joints, flipping, per-tick
  update, severed state, sticking)
- `C/Characters/Animation/Ragdoll.cs` (network correction, impact sounds, splash, draw
  order; client only), `C/Characters/Limb.cs` (wet timer, draw position refresh)
- `S/Physics/PhysicsBody.cs` (body constructors, water forces, capped force and impulse,
  smooth rotate, transforms, previous transform, target position, draw smoothing)
- `S/Physics/Physics.cs` (neutral density, categories)
- `S/Characters/Character.cs` (update order, stun, can-move, ragdolling decision,
  impact-damage timer, enable/disable, kill, teleport, spawn)
- `S/Characters/AICharacter.cs` (simple physics switching)
- `S/Characters/Health/CharacterHealth.cs` (stun value and timer; hooks)
- `S/Characters/Params/Ragdoll/RagdollParams.cs`, `S/Characters/Params/CharacterParams.cs`
- `S/Characters/Animation/HumanoidAnimController.cs`, `FishAnimController.cs` (impact
  stun, ragdoll-controls-movement callers, collider re-enable)
- `S/Map/Hull.cs` (hull lookup, wave columns), `S/Map/Gap.cs` (adjacent gaps),
  `S/Map/SubmarineBody.cs` (hull fixtures, knockback), `S/Map/Submarine.cs`
- `S/Screens/GameScreen.cs` (body smoothing, previous transforms, pass order)
- `S/Networking/NetConfig.cs` (velocity limits, interpolation tolerances), `S/Timing.cs`
- `L/Utils/MathUtils.cs` (shortest angle, clamp length, line/rectangle intersection)
- `F/Dynamics/Contacts/Contact.cs` (fixture order in collision events),
  `F/Dynamics/Joints/FixedMouseJoint.cs`, `F/Dynamics/Joints/RevoluteJoint.cs`

---

## 1. Conventions and data model

- Sim metres, 100 px = 1 m (`physics.md` §1.1); ragdoll bodies live in the physics-world
  space of their submarine (hidden coordinates) or in world space outside (`physics.md`
  §6.5). dt = 1/60 s.
- A ragdoll owns: limbs in an array indexed by limb id; a map limb type → first limb of
  that type (lowest id, non-severed for lookups); limb joints (XML order); colliders
  (XML order) with one active index; total limb mass; facing (`Dir`, right initially) and
  a flipped flag; current hull; floor and water state; an impact queue; flow tolerances;
  the stairs it stands on; flags (ignore platforms, force standing, force not standing,
  levitating collider — initially on, frozen, invalid, simple physics); `movement`,
  `TargetMovement` and the network override (`animation.md` §3.1).
- All ragdolls are kept in one global list in **creation order**; the ragdoll pass of the
  tick iterates it (`game-loop.md` §5.1).

---

## 2. Building a ragdoll

### 2.1 Order

Building (on creation and when parameters change):
1. If currently flipped, flip once (so everything is rebuilt facing right); `Dir` = right.
2. Adopt new parameters if given; otherwise remember each limb's worn sprites to restore.
3. Apply the variant scale (once per params instance, `character-params.md` §3.3).
4. Validate every limb and collider shape: valid iff radius > 0 or (width > 0 and
   height > 0). An invalid one reports an error and gets **radius 10 px** (repaired, not
   refused).
5. Colliders (§2.3), limbs (§2.2), joints (§2.5) — joint creation also refreshes the
   collision categories (§2.9) and places the rest pose (§2.7) — then categories again,
   head attachments and husk appendages (hooks), restored wearables (by limb params id;
   ids beyond the new count skipped).

The constructor adds the ragdoll to the global list first, then builds it. Character
spawn then places it (§12.4) and finds its hull with "set in water" (§12.1).

### 2.2 Limb bodies

- Size: `radius`/`width`/`height` px × 0.01 × limb `scale` × ragdoll `limbscale`; shape
  per `physics.md` §3.1 (radius only → circle; radius and width > height → horizontal
  capsule; radius otherwise → capsule; else rectangle).
- Density max(`density`, 0.01); dynamic; friction, restitution, angular damping from
  params; linear damping 0; created at (0, 0), angle 0, without an immediate pair search.
- Filter: category Character, mask = everything except Character, Item and ItemBlocking;
  `ignorecollisions` → category and mask none.
- Mass = the physics library's mass for the shape and density (capsule overlap counted
  twice). The XML `mass` attribute is not used.
- Limb `Scale` (for its pull position) = limb `scale` × `limbscale`; step offset (sim) =
  `stepoffset` × 0.01 × `jointscale`.
- Limb ids must be in [0, 255] and below the limb count; otherwise creation throws (the
  character cannot be created). The limb goes to slot `id`; total mass += its mass; the
  type map keeps the first limb per type. An empty slot (missing id) stops the setup.
- **Pull joint** per limb (`animation.md` §1.5): single-body mouse joint, anchor A = its
  target = `pullpos` × 0.01 × limb `Scale` (body at origin), 5 Hz, damping ratio 0.7, max
  force 1000 × limb mass, disabled.
- Limb facing starts right; attacks, damage modifiers and status effects loaded (hooks).
  An attack without a damage range defaults to the body's extent in px (circle r; capsule
  h/2 + r; rectangle half-diagonal).
- The limb collision handler (§8) is registered on each limb body.

### 2.3 Colliders

- Old colliders removed. For each `collider` in order: an invalid shape reports an error
  and **stops** creating further colliders.
- Size px × 0.01 × `limbscale` (no per-limb scale, no jointscale); shape as §2.2;
  density **10** (neutral), body type from `bodytype` (dynamic default); category
  Character, mask Wall | Level (replaced by §2.9); angular damping 5; **fixed rotation**;
  friction 0.05; restitution 0.05; linear damping 0; at (0, 0), angle 0, no pair search.
- User data = the character; collision handler = the limb handler (§8).
- Every collider after the first has physics disabled. Active index 0.

### 2.4 Switching the collider (crouching)

Ignored if unchanged, no colliders or out of range. If the new collider is taller:
cast a ray from (current centre x, centre y − current height × `ColliderHeightFromFloor`)
upward by 1.1 × the new height — the product of a height and a height is what the
original computes; if any Wall-category fixture that is not a submarine body is hit, the
switch is refused. Otherwise the new collider is placed so the centres differ by
(new h − old h)/2 (box parts' bottoms aligned; radii ignored), with the same angle,
ignoring contacts; it copies linear and angular velocity and submarine; its physics is
enabled unless frozen; it is enabled unless simple physics is on (so in simple physics it
stays disabled — derived); the old collider's physics is disabled; the index switches.
Humanoids choose index 1 when crouching and not swimming (`animation.md` §5 step 3).

### 2.5 Limb joints

- Old joints removed; for each `joint` in XML order: both limb ids must be in
  [0, limb count), else an error and the joint is **skipped** (slot left empty; later
  checks report it).
- `weldjoint` true → weld joint; else revolute with motor **on**, motor speed 0, max
  motor torque = `stiffness` (default 0.25) — a motor at speed 0 acts as joint friction —
  limit on per `limitenabled`. Collide-connected **off**. Body A = `limb1`, body B =
  `limb2`. Reference angle 0 (all bodies at angle 0 when created).
- Joint scale = joint `scale` × ragdoll `jointscale`. Not flipped: local anchors =
  `limb1anchor`/`limb2anchor` × joint scale × 0.01; lower = rad(`lowerlimit`), upper =
  rad(`upperlimit`) (NaN → 0). Flipped: anchors' x negated; lower = rad(−`upperlimit`),
  upper = rad(−`lowerlimit`). Welds ignore limits.
- Anchors use **jointscale**, sizes use **limbscale**.
- Joint `Dir` starts at +1; both limbs refresh their joint lists.

### 2.6 Main limb

Evaluated on every access: the first non-severed limb of type `mainlimb` if valid (valid =
exists, not severed, not ignoring collisions, not hidden); else the torso, else the head
(first non-severed of each), if valid; else the first valid limb in id order; none valid
→ error and limb 0.

### 2.7 Rest pose

For each joint in array order (skipping empty slots), limb B is placed relative to body A
as it is at that moment: θ = (lower + upper)/2 (0 for welds); B's angle = A's angle + θ;
B's position = A's world anchor − R(A's angle + θ)·B's local anchor (R = counter-clockwise
rotation, computed in double, stored as single); set ignoring contacts, which also sets
the previous transform. Bodies all start at the origin, so the pose builds along the joint
order (XML must list parents before children). The main limb is not moved. The same
helper applied to limb A (relative to B) is used when un-severing (§9.5).

### 2.8 Mass and centre of mass

- Ragdoll mass = sum of limb masses at creation (collider excluded); adding a limb adds,
  removing subtracts; **severing does not change it**.
- Centre of mass = mass-weighted mean position of limbs that are not severed and whose
  body is enabled; the collider position when there are none, the total is ≤ 0 or the
  result is not finite (error reported).

### 2.9 Collision categories

- wall set = Wall | Level when the current hull is not in a submarine (or there is no
  hull), Wall only inside a submarine.
- set = wall | Projectile | Stairs, plus Platform unless ignoring platforms.
- If set equals the remembered value, nothing happens. Otherwise remember it; collider
  mask = set | ItemBlocking; each limb not ignoring collisions and not severed gets
  mask = set (categories stay Character).
- The remembered value starts as none; the distance check (§5 step 5) resets it to force a
  refresh. Derived quirk: the remembered value survives a rebuild, so after a rebuild with
  an unchanged set the new limbs keep their broad creation mask and the new collider Wall
  | Level until the set changes (UNVERIFIED, §17).

### 2.10 Runtime limb changes

Removing a limb: drop it from the array (others keep their order), fix the type map (the
next limb of that type takes it), drop every joint touching it, remove its body, pull
joint and stick joints, subtract its mass. Adding a limb appends (husk appendages).
Removing the ragdoll removes all limbs, colliders and joints and leaves the global list.

---

## 3. Limbs

### 3.1 Properties

- Position (px) = body position × 100 (hidden coordinates inside a sub); world position
  adds the character's sub position; rotation, mass and velocity read the body.
- Hidden = runtime flag, `hide`, or replaced by a prosthesis.
- Ignore-collisions setter: true → category and mask none; false → Character / all
  except Character, Item, ItemBlocking.
- Type groups: leg parts (`character-params.md` §6.3), arms, lower body (legs, feet,
  thighs, tail, legs, waist).
- `steerforce`, attack priority, health index (`character-health.md`), can-be-severed-alive (never
  the main limb).

### 3.2 Pull joint and `MoveToPos`

Pull joint anchors: setting anchor A or target B to a non-finite value or more than 50 m
away (from the limb for A, from A for B) is refused silently. `MoveToPos(target, k,
fromCentre)`: pull point = body centre or anchor A in world space; refused when more than
100 m; impulse (k·(target − point) − 0.5·v)·mass at the point (`animation.md` §1.3).
"Reset pull joints" disables them (optionally only some limbs) with B = A.

### 3.3 Per-tick limb update (from the ragdoll limb loop, §7.3)

1. Client only: dead colour, wet timer (1.0 in water, else −0.1·dt; drips while > 0),
   sprite states, lights, deformations — visual.
2. Status effects of type Always, then OnActive (dt) (status-effect spec).
3. In water: water forces on the body (§7.2) with multiplier `deadbuoyancymultiplier`
   when the character is dead, else 1.
4. Severed: fade timer += dt; at ≥ fade time the body is disabled; if the character is
   outside any hull and the limb's world position is inside a hull, the timer jumps to the
   fade time (disabled next tick). Not severed and alive (and not playing dead): blink
   timer, temporary-hide re-enable timer.
5. Attack cooldowns (`attacks-and-explosions.md`).

No damping changes underwater: limbs keep their angular damping and zero linear damping.

### 3.4 Severed state

- On sever: fade time = max(own `severedfadeouttime`, the largest fade time of limbs still
  connected through unsevered joints); the head of a character that dies from beheading
  → killed (`character-health.md`).
- On un-sever: replay wearable changes made while severed; move the limb back relative to
  each joint connecting it toward the main limb (§2.7 helper); reset dynamics; enable the
  body; body sub = character sub; flip if its facing does not match; fade timer 0.
- Client draw: invisible after the fade time; alpha = fade time − timer in the last
  second.

### 3.5 Hooks

Damage on a limb (damage modifiers by probability from the **unsynced** stream, armour
sectors, wearables, bleeding decals) → `character-health.md`. Attacks → `attacks-and-explosions.md`.

---

## 4. Flipping (ragdoll part)

`Dir` = −1 facing left, +1 right. Flipping toggles the flipped flag and `Dir`, then:
- every joint that is not severed (and not with both limbs severed): joint `Dir` negated;
  (lower, upper) → (−upper, −lower); both local anchors' x negated (no-op limits for
  welds);
- every non-severed limb that **mirrors**: limb `Dir` negated (the body's transformed
  rotation is rotation − π when facing left), mouth position x negated, pull anchor x
  negated; client: sprite origins mirrored. A limb mirrors iff it is a leg part or it
  "flips"; it flips iff (current params are grounded and it is a leg part) or its `flip`
  attribute.
- Controllers then re-place limbs (`animation.md` §15, §16.6).
- Un-severing re-flips a joint or limb whose `Dir` no longer matches.

---

## 5. Ragdoll update (one tick)

Runs in `TickSet::Animation` after all character controllers (`animation.md` §2), in
global-list order. Steps for one ragdoll:

1. **Skip** if the character is disabled or removed, the ragdoll is frozen or invalid, or
   it has no active (or a removed) collider.
2. **Impacts**: apply every impact queued during the previous physics step, in queue
   order (§8.3).
3. **Validity**: a body is invalid if its position is not finite or beyond 1e10 m, its
   velocity not finite or any component beyond 1000 m/s, its angle not finite, or |ω| >
   1000. An invalid collider has its dynamics reset; limbs are checked in order and the
   first invalid one has its dynamics reset (checking stops). Each invalid body found
   logs, moves the collider to (0, 0) if its own position is invalid, moves every limb to
   the collider with angle 0 and zero dynamics, and re-applies the rest pose. A lifetime
   counter of invalid ticks: above 3 the ragdoll becomes invalid (collider at (0, 0),
   limbs on it, frozen).
4. **Network position** (multiplayer only; networking spec): buffered server states are
   converted between sub and world space using the lowest submarine's bottom − 128 px.
5. **Distance from the collider**: allowed = 2 × max(collider radius, width, height), at
   least 1 m; reset distance = 5 × allowed; obstacle distance 0.3 m; d = collider −
   main limb.
   - |d| > reset distance, or |d| > 0.3 m and at least 1 s since the last obstacle hit and
     a ray from the collider to the main limb hits a Wall-category body (the time is
     stored only on a hit) → place the ragdoll at the collider (§12.4, lerp, main limb
     forced to the collider: every limb shifted by collider − main limb).
   - else |d| > allowed → every non-severed limb gets mask none and a force
     normalise(d)·mass·10 N (capped helper, max 10 m/s); collisions marked off.
   - else, if collisions were off → place at the collider position with lerp (only
     re-targets the collider and detaches latchers), clear the mark, force a category
     refresh.
   Example: collider r 0.25, h 0.5 → allowed 1.0 m, reset 5.0 m.
6. **Collision categories** (§2.9).
7. **Hull detection** (§12.1).
8. **Outside-collision refresh**: inside a sub, for each gap of the hull leading outside
   that lies on the character's side (horizontal gap: character y within it and on the
   same side of the hull centre; vertical gap: character x within it and on the same
   vertical side) refresh the gap's outside collider (gap spec hook).
9. **Body at rest** (§9.4).
10. Client splash sound timer −= dt.
11. **Level barriers** (outside any sub, level loaded): collider above the top barrier →
    v.y = min(v.y, −1 m/s); below the bottom barrier → v.y = clamp(v.y, bottomY − y, 10);
    the same for every limb (severed included).
12. **Collider speed clamp**: each component to ±64 m/s.
13. **Floor and water state** (§6, §7.1).
14. **Gap flow forces** (§7.4).
15. **Collider water forces**: when there is no hull, or the hull's water volume >
    0.95 × its volume, or the hull surface is above the collider centre: water forces
    (§7.2) with multiplier `deadbuoyancymultiplier` if dead, else 1 (the torque part is
    irrelevant: fixed rotation).
16. **Limb loop** (§7.3).
17. **Levitation** (§6.5).
18. Client visual deformations; force-not-standing flag cleared.

---

## 6. Floor detection and collider levitation

### 6.1 When the floor is refreshed

Branches in step 13:
- force standing: in water and head in water false; refresh the floor (ignoring stairs iff
  not currently on stairs);
- no current hull: in water and head in water true; the floor is not refreshed (onGround
  keeps its old value);
- otherwise: both false; refresh the floor (ignore stairs iff not on stairs); then the
  water rules (§7.1).

Refresh is throttled: a timer −= dt; recompute when it is < 0, when the ignore-stairs or
ignore-platforms flag differs from the last recompute, or when the collider moved more
than 0.1 m since then. After a recompute the timer = 1 s × U(0.9, 1.1) from the
**unsynced** stream. `onGround`, `Stairs`, floor fixture, floor normal and
`standOnFloorY` change only on a recompute. A forced refresh resets the last position to
(0, 0).

### 6.2 Floor ray

Reset onGround = false, Stairs = none, floor fixture = none. Ray from the collider centre
straight down by 2 × max(`ColliderHeightFromFloor`, head height, torso height) (finite
values only; head/torso heights from the grounded animation, `animation.md` §3.4). Hits
are considered on Stairs, Platform, Wall and Level fixtures; each hit is either ignored
or clips the ray:
- **Stairs**: ignored when in water and TargetMovement.y < 0.5. Otherwise a stand
  candidate (if closer than the best so far) when not being dragged and (collider bottom ≥
  stair bottom + 30 px, or TargetMovement.y > 0.5; stair bottom = the structure's rect
  bottom, compared in display px; `stairsleft3`: −299 px). Then ignored if stairs are
  ignored.
  (A third alternative, "already on stairs", is dead: Stairs was just cleared.)
- **Platform**: a candidate when not ignoring platforms, closer, and (bottom ≥ platform
  top − 16 px, or the raw target movement y > 0). Then ignored when bottom < platform top
  − 16 px and raw target y ≤ 0, or (ignoring platforms and TargetMovement.y < −0.5), or the
  collider centre is below the platform top.
- **Wall / Level**: ignored when it does not collide with characters, belongs to a
  submarine body while the character is inside a sub, or is a sensor; otherwise a
  candidate when closer.
- Other categories: ignored.
- Non-ignored hits update the floor normal and the closest fraction.

(TargetMovement = with the network override; "raw" = without; the original mixes them as
listed.)

### 6.3 Result

- With a stand candidate and the character neither hanging on a rope nor flying with an
  item: floor fixture = it; `standOnFloorY` = ray start y + (end − start).y × fraction;
  stand height = collider h/2 + r + `ColliderHeightFromFloor`; **onGround** = start y −
  standOnFloorY ≤ stand height + 0.1 m; a stair candidate sets `Stairs` only when
  onGround (so a stair floor fixture can be stored with `Stairs` empty). Without a
  stand candidate the floor fixture stays empty (cleared in §6.2) and `standOnFloorY`
  keeps its old value.
- Return value `floorY`: nothing hit → floor normal = up and −1000 m with no hull, else
  the hull bottom, lowered to the bottom of a lower hull through each vertical,
  room-to-room, fully open (open ≥ 1), door-less gap of the hull whose x range strictly
  contains the character x and that lies below it. Otherwise the closest hit's y.

Example: `ColliderHeightFromFloor` 0.45 m, head height 1.4 m → ray 2.8 m. Collider h 0.6,
r 0.2 → stand height 0.95 m; on ground when the stand hit is at most 1.05 m below the
collider centre. Human standing: 0.275 + 0.15 + 0.70 = 1.125 m.

### 6.4 Collider bottom

x = collider x; y = the lowest bound of the collider fixtures' bounding boxes, minus
`ColliderHeightFromFloor` when the character is alive, its stun is ≤ 0 (so not
ragdolled) and it is not incapacitated.

### 6.5 Levitation (step 17)

Condition: not in water, input allowed, levitating collider on (controllers turn it off
while climbing, hanging on a rope, or when the ragdoll controls movement), and not
attached to a controller item as its user.
- On the ground and collider v.y > −`impacttolerance`: targetY = standOnFloorY +
  |cos(collider angle)|·h/2 + r + `ColliderHeightFromFloor`. Slope pull = |movement.x ·
  |n.x|| / 5 when 0 < n.y < 1 and sign(movement.x) = sign(n.x) (walking downhill), else
  0. If |y − targetY − pull| > 0.01 m: v.y' = (targetY − y)·5; on stairs with targetY < y,
  v.y' = sign(v.y') (−1 m/s); v.y' −= pull·5; collider velocity = (v.x, v.y'). The
  collider floats; stepping up stairs and slopes comes from this proportional controller
  (gain 5 /s), not from a physical step.
- Otherwise (airborne, or falling faster than the tolerance): if the collider velocity is
  exactly zero, simple physics is off, and this is not a remote player nor a multiplayer
  client: the character is ragdolled ("probably stuck"); bots also hold the ragdoll input.

Example: floor 0, h 0.6, r 0.2, CHFF 0.45 → targetY 0.95; collider at 0.90 → v.y = 0.25
m/s. Walking left (movement.x −2) down a slope with normal (−0.2, 0.98): pull = 0.4/5 =
0.08; |0.90 − 0.95 − 0.08| = 0.13 > 0.01 → v.y = 0.25 − 0.4 = −0.15 m/s.

---

## 7. Water

### 7.1 In water, head in water, surface

Inside a hull whose water percentage > 0.001 (after the floor refresh):
1. (surface, ceiling) from the surface walk below (px → m).
2. If the raw target movement y < 0 (trying to go down): floorY = min(collider bottom y,
   floorY); if that is below the hull bottom, floorY = the bottom of the hull found at the
   collider bottom, if any.
3. stand height = head height, else torso height, else 0.5 × collider max extent.
4. Collider centre below the surface → **in water** when surface − floorY > 0.8 × stand
   height or ceiling − floorY < 0.8 × stand height.

Surface walk (px): (+∞, +∞) when the ragdoll's or the character's hull is missing.
Start: surface = current hull's surface, ceiling = its top; threshold = px(collider y +
1 m). Walk recursively from the current hull (each hull once): stop when the running
surface > threshold; "almost full" = current hull top − current hull surface < 5 px
(always the current hull). For each gap of the walked hull: skip horizontal gaps, gaps
with open ≤ 0, gaps below the walked hull's y, gaps whose x range does not contain the
collider x; a gap leading outside above the hull → ceiling += 100 000 (and surface +=
100 000 if almost full), end this branch; otherwise the first linked hull that is neither
the walked hull, the current hull nor visited: if almost full, surface = max(surface, its
surface); ceiling = max(ceiling, its top); recurse; continue with the next gap.

### 7.2 Water forces on a body

With multiplier b:
- buoyancy (0, mass × 9.6 × b) N;
- if speed² > 0.00001: drag of magnitude min((2|v|)² × max(h + 2r, h), 500 × mass)
  opposite to v (h, r = the body's height and radius in m; width unused);
- the sum through the capped force helper (64 m/s, `physics.md` §6.6);
- torque −0.08 × ω × mass.

Gravity is 9.82, so bodies sink unless b > 9.82/9.6 ≈ 1.023.

Worked example: capsule limb r 10 px, h 30 px, density 10 → r 0.1, h 0.3 m, area 0.2 × 0.3
+ 2π × 0.01 = 0.12283 m², mass 1.22832 kg. Buoyancy 11.792 N vs weight 12.062 N → net
−0.270 N (sinks at 0.22 m/s²). Falling at 2 m/s: drag = 4² × max(0.5, 0.3) = 8 N up (cap
614 N); total (0, 19.79) N → Δv = 19.79 / 1.22832 / 60 = +0.2686 m/s this tick before
gravity (−0.1637). Spinning at 3 rad/s: torque −0.295 N·m. A circle r 0.15 uses factor
0.3; a rectangle 0.5 × 0.1 m uses its height 0.1.

### 7.3 Limb loop (step 16; every limb in array order, severed included)

1. New limb hull = none when the ragdoll has no hull; else the hull containing the limb's
   world position (current hull tried first, edges inclusive).
2. Remember the old in-water flag; clear it.
3. Force standing → stays false. No limb hull → in water (head → head in water). Else, if
   that hull has water and the limb's local px position is **strictly** inside the hull:
   limb y < hull surface → in water, ragdoll `surfaceY` = hull surface (px), head → head in
   water. Then, if |v.y| > 5 m/s, the flag changed and the limb hull equals the limb's
   previous hull: splash (client effect), and when v.y < 0 (falling in) a wave: impulse =
   v.y × limb mass, column = floor((limb x − hull left) / 32 px), that column's wave
   velocity += clamp(impulse, −5, 5). **This wave runs on server and clients** and
   changes the hull's wave state (`hull-water.md` §2.7).
4. Store the limb hull; limb update (§3.3).

While the ragdoll is outside, every limb counts as in water even if it pokes into a sub.

### 7.4 Gap flow forces (step 14)

Only with a current hull. Constants: stun threshold 5, stun 0.5 s, tolerance increase 5
/s, decrease 1 /s, distance factor 0.5, force multiplier 0.035.

1. F = Σ over **all** gaps linked to the current hull (gap list order) that are open
   (> 0) and whose smoothed flow force L (`hull-water.md` §5.3) has |L|² ≥ 0.01:
   normalise(L) × max(|L| − 0.5 × d, 0) × 0.035, d = px distance from the main limb's world
   position to the gap's world position.
2. If the character can move, F × 2. F × (1 − clamp(flow resistance stat, 0, 1)) (stat
   from talents/items).
3. m = |F|; k = (limbs in water, from the **previous** tick's limb flags) / limb count.
4. If m × k − stunTolerance > 5: stun = max(stun, 0.5 s) (stun setter; ignored on
   multiplayer clients), stunTolerance = max(stunTolerance, m).
5. Client, controlled character in water: camera shake (visual).
6. If m > 0.0001: F = normalise(F) × max(m − flowTolerance, 0).
7. If flowTolerance ≤ 1.5 × m and in water: flowTolerance += 5·dt and stunTolerance =
   max(stunTolerance, flowTolerance); else both −= 1·dt, not below 0.
8. If |F|² > 0.001: collider force F × collider mass / ragdoll mass; every limb in water
   F × limb mass / ragdoll mass × limb count; through the capped force helper (64 m/s).

Worked example: one gap, |L| = 300 along +x, main limb 200 px away: 0.5 × 200 = 100 →
0.035 × 200 = 7.0 → conscious × 2 = 14.0. All 10 limbs in water (k = 1), tolerances 0:
14 > 5 → stun 0.5 s, stunTolerance 14. F stays 14 (flowTolerance 0); flowTolerance →
0.0833. Ragdoll mass 30 kg, collider 20 kg → collider force 9.33 N; a 3 kg limb gets
14 × 3/30 × 10 = 14 N. Under steady flow the force fades linearly to 0 after 14/5 =
2.8 s; the tolerance keeps rising to 1.5 × 14 = 21 (at 4.2 s) and hovers there. A gap
600 px away with |L| = 300 contributes nothing.

---

## 8. Collisions and impacts

### 8.1 Handlers

One handler on every limb body and every collider body. The physics library calls each
side's handler during the step (`physics.md` §6.2), **only on the begin-touch transition**
of a contact (the collide phase of the first step in which the pair's manifold has
points after a step without them, `physics.md` §4.5); a body resting on or sliding
along a surface does not call it again until the contact ends and begins anew. The
contact is enabled only if every handler returns true. The world is locked: impacts are queued and applied in the next
tick's ragdoll update (§5 step 2). Hull fixtures are Wall rectangles on the submarine's
world body (user data = the hull).

Contacts with a submarine's world body are also judged by the **sub body's own
handler** (`physics.md` §6.7): the character check (inside → never; cannot enter →
always; otherwise hull probes and an adjacent gap within 200 px), the deferred entry
into the hull's space, and the sub's own limb-impact queue (`physics.md` §6.7.5–6.7.7;
it can queue impacts for contacts this handler vetoes). The contact exists only when
both handlers say "collide"; the combined table is `physics.md` §6.7.1.

### 8.2 Vetoes and queueing (in order)

1. The other body is a submarine body and the character is inside that sub → no contact.
2. The other fixture is a hull fixture: the character is inside any sub → no contact.
   Ragdoll `Partial` → contact only for the collider and for limbs whose
   `canentersubmarine` is false (limbs may poke in, the collider may not). False/True fall
   through (the sub body's own handler decides entry, `physics.md` §6.7.2).
3. v = the **collider's** linear velocity in m/s (even for limb contacts), read at the
   collide phase, i.e. the velocity the previous step's solver left (the contact has not
   pushed back yet). Inside a sub it is already sub-relative (the character lives in the
   sub's space); outside a sub and hitting a submarine body: v −= sub velocity. While
   the ragdoll controls movement (§9) the collider is disabled and its velocity is the
   main limb's, copied in every ragdoll update (§5).
4. The other body is not a structure: queue an impact unless the other fixture is a
   sensor; contact.
5. A structure of another sub while inside a sub → no contact.
6. Platform: no contact when ignoring platforms, no current hull, collider bottom (§6.4) <
   platform top − 5 px, or the colliding body's own centre < platform top − 5 px.
7. Stairs (structure with a stair direction): when being dragged, Stairs = the dragger's.
   Decide:
   a. collider bottom < stair bottom + 10 px and raw target y < 0.5 → do not climb (same
      test with the dragger's bottom and target movement);
   b. raw target y ≥ 0 and collider bottom ≥ stair top − 80 px (5 × 16) → do not climb;
   c. the manifold's local normal y < 0 (hit from below) → do not climb if Stairs ≠ this
      structure, else climb without contact;
   d. first contact point y > collider centre y → do not climb;
   e. in water and raw target y < 0.5 → do not climb;
   f. else climb with contact.
   With contact → Stairs = it, continue to 8. Do not climb → Stairs = none, no contact.
   Climb without contact → no contact, Stairs unchanged.
   "Stair bottom" and "stair top" are the structure's **current rect** edges (rect Y − H
   and rect Y, the same frame as the collider), not the ends of the stair body, which
   is anchored to the rect bottom and may end below the rect top (`physics.md`
   §3.4.1). Thresholds exactly as in the original: + 10 px, − 80 px (5 × the 16 px
   grid), converted to sim units; collider bottom per §6.4. In c the normal is the
   manifold's **local** normal, i.e. in the reference body's frame: for a circle limb
   or collider (polygon–circle, stair is A) it is the stair box's own frame, so "y < 0"
   means the box's underside face, perpendicular to the slope; for polygon–polygon it
   is the frame of whichever body owns the reference face. Example with Humpback
   `stairsleft3` (rect (−617, 14, 254, 343)): a: collider bottom < −319 px; b: collider
   bottom ≥ −66 px.
8. Queue an impact; contact.

Queued data: own fixture, other fixture, manifold local normal, world normal and first
world point, v.

### 8.3 Applying an impact (next tick)

1. Skip while the character's impact-damage timer > 0 (counted down in the character
   update; set to 0.25 s by impacts and teleports, 0.15 s by a CPR pump).
2. Skip if the other body is an item with a non-static body.
3. impact = v · (−n), n = the contact's world normal.
4. If the own body is the collider, **or the collider is disabled** (ragdoll controls
   movement; then limb contacts count), and this is not a remotely controlled character
   on a multiplayer client:
   - T = `impacttolerance` (variant override), halved while stun > 0 (stun reads 1.0
     while ragdolled, §9.1);
   - impact > T (strictly): damage = min((impact − T) × 10, 0.1 × max vitality);
     last damage source = none; add damage (`character-health.md` §5): the impact-damage
     affliction is `blunttrauma` with that strength, the hit point is the contact's first
     world point converted to display px (plus the sub's position when the character is
     inside a sub, so a world position), the hit limb is the limb (all limbs of the
     ragdoll, severed ones included; first one wins a tie) whose display world position
     is closest to it, stun 0, sound on, no impulse, no attacker. The limb's damage
     modifiers apply: every vanilla human limb has `blunttrauma` × 0.5, so the stored
     strength is half the damage; strongest impact = max(strongest, impact − T); OnImpact
     status effects of the character (delta time 1); impact-damage timer = 0.25 s.
   - impact ≤ T: nothing at all (no damage, no timer, no stun).
5. Client hook (whenever 1–2 passed): sounds and camera shake (audio spec: limb hit sound
   for impact > 3 on a limb while not stunned; damage sound above the tolerance).
6. The next controller update turns the strongest impact into a stun (`animation.md` §5
   step 4 humanoid: min(0.5 × impact, 5) s, never lowering; §16.2 step 9 fish:
   clamp(0.5 × impact, current, 5)) and clears it.

Worked examples (f32; vanilla human: T = 7.5 from `HumanDefaultRagdoll.xml`, max
vitality 100, every limb `blunttrauma` × 0.5; `blunttrauma` lowers vitality by
strength/200 × 2 × 100 × the health limb's `damage` vitality multiplier, legs 0.5):

A. Formula. Collider lands at v = (0, −8.0) on a floor, n = (0, 1): impact = 8.0 > 7.5 →
   damage = min((8.0 − 7.5) × 10, 10) = 5.0 → closest limb a foot → strength 2.5 on the
   leg → vitality −1.25; strongest impact 0.5 → humanoid stun min(0.25, 5) = 0.25 s;
   timer 0.25 s. v = (0, −8.2): (8.2 − 7.5) × 10 = **6.999998** in f32 → 3.499999.
   v = (0, −12): damage = min(45, 10) = 10 → strength 5; stun min(2.25, 5) = 2.25 s.
   v = (0, −7.5): impact = T, not greater → nothing.
B. Stunned or ragdolled (stun > 0, or ragdolled → stun reads 1.0): T = 3.75. Impact 5.0
   → min(12.5, 10) = 10 → strength 5.
C. Opposite normal (polygon–polygon pair with the character's fixture as A, §8.4):
   n = (0, −1), v = (0, −12) → impact = −12 → nothing.
D. Default T = 50 (no attribute): needs a closing speed above 50 m/s.
E. **Walking off a ledge of height H (conscious human, approximate, g = 9.82, continuous
   free fall; the exact tick depends on the floor-refresh throttle §6.1).** The collider
   centre stands 1.125 m above the floor (§6.3), its bottom 0.70 m. After walking off,
   no floor is within reach, so the collider falls freely; once the lower floor is
   within stand height + 0.1 m (after a fall of H − 0.1 m) the character is on the
   ground again, and if v.y > −7.5 the levitation (§6.5) sets v.y = (targetY − y) × 5 ≥
   −0.5 m/s before the next step: the collider never touches the floor, only the feet
   do, and limb contacts do not count while the collider is enabled → **no damage**.
   This holds while √(2 × 9.82 × (H − 0.1)) ≤ 7.5, i.e. H ≲ 2.96 m (H = 1 m: 4.20 m/s;
   2 m: 6.11 m/s). Above that the levitation is skipped, the collider hits the floor
   after a total bottom drop of H + 0.70 m, at ≥ 8.48 m/s → damage ≈ 9.8–10 → strength
   ≈ 5 on the nearest limb: there is no smooth ramp, a human either takes nothing or
   about the cap. A stunned, unconscious or ragdolled human (collider disabled, T 3.75,
   any limb's first touch counts, with the main limb's velocity) already takes damage
   from about 0.72 m of torso fall: 1 m → ≈ 4.43 m/s → ≈ 6.8 → strength ≈ 3.4.

### 8.4 Normal direction

Derived from the physics library source (contact creation and the broad-phase pair
order); a probe (§16) only confirms the proxy ids of a concrete scene.
The world normal points from the contact's fixture A to fixture B, whichever side owns
the handler. The library pairs polygon–circle as (polygon, circle) and edges/chains as A,
so a circle limb or collider touching a wall polygon or level edge gets n from the wall
to the character (positive impact when moving into the wall). Polygon–polygon contacts
(rectangle limbs, a capsule's box part) are ordered by broad-phase proxy id
(`physics.md` §4.2): if the character's proxy has the lower id the sign flips and the
impact is ≤ 0. Proxy ids change when bodies are disabled and re-enabled. Abyssal's
physics port reproduces the fixture order, so implementing the rule literally is enough.
The usual landing (the collider's bottom circle on a floor or platform rectangle) is
polygon–circle, so n points up and the impact is positive. Never take |impact| or flip
the normal toward the character: that would turn every reversed polygon–polygon touch
into damage.

---

## 9. Stun, loss of control, severing

### 9.1 Predicates (character)

- input allowed = not removed, not incapacitated, stun ≤ 0;
- can move = (in water or can walk) and input allowed;
- incapacitated = unconscious or paralysed (`character-health.md`);
- **stun** reads 1.0 while ragdolled (and not hanging on a rope), else the stun
  affliction's strength (`character-health.md`); writing it goes through the stun setter: ignored
  on multiplayer clients, stuns shorter than one tick dropped when not already stunned,
  immunity rules, never lowered unless allowed; a change of sign resets pull joints; a
  positive stun deselects items (unless attached to a controller), the secondary item and
  the dragged character.
- knocked down = stun timer > 1 s or incapacitated.

### 9.2 The ragdoll controls movement

Called by controllers when the character cannot move (`animation.md` §5 step 6, §16.2
step 5): levitation off; collider rotation free; if the collider is enabled, the main
limb takes its velocity and the collider is disabled; collider velocity = main limb
velocity; collider placed at the main limb's position and angle (contacts ignored,
previous transform reset); pull joints reset unless the ragdoll is draggable and being
dragged. Re-enabling is the controller's (`animation.md` §5 step 7, §16.2 step 6).

### 9.3 Ragdolling decision (character update)

- A debug force-ragdoll flag → ragdolled.
- Not the locally controlled character: ragdolled = the Ragdoll input; if ragdolled and
  not a player and not a multiplayer client, the input is cleared (AI must request it every
  tick).
- The controlled character: too fast = collider or main limb |v|² > 64 (8 m/s) or (not in
  water and v.y < −5 m/s). A lock timer > 0 counts down; otherwise, unless too fast,
  ragdolled = input, and a change (not hanging on a rope) sets the lock to 0.2 s. The
  input is re-set to the state.
- Becoming ragdolled (not on a rope) → OnRagdoll talent hooks.
- Ragdolled or cannot move: humanoids stop crouching; ragdolled → ignore platforms
  (except a remote character on a client); pull joints reset; items deselected as in §9.1;
  the character update returns before control.

### 9.4 Frozen; body at rest

- **Frozen** on: collider linear and angular damping = 1.5/dt = 90, gravity ignored, the
  main limb's pull target = its position; off: linear damping 0, angular 5, gravity on
  (`physics.md` §3.7: velocity wiped each step). Frozen characters skip both animation
  passes and the ragdoll update. Single player clears it every tick; death clears it.
- **Body at rest** (skipped in simple physics): in water, collider speed² > 0.01, being
  dragged, or **alive** → timer 0, every limb's physics enabled. Else, when every limb is
  disabled or slower than speed² 0.001: timer += dt; above 1.0 s every limb's physics is
  disabled (bodies leave contacts but stay visible). Setting "at rest" directly
  enables/disables all limb physics and sets the timer to 1 or 0.

### 9.5 Severing a joint

This is the mechanical break of one joint. **Who may sever what, and when** (damage
threshold, probability, the single unsynced draw, alive rules, reference limb, beheading)
is the **severance attempt** of `prosthetics.md` §2.1, reached by the routes of
`prosthetics.md` §2.2 (attacks and explosions: `attacks-and-explosions.md` §6.1, §9.3 step
6; status effects: `status-effects.md` §11.5). Load, network, husk and prosthesis code call
this break directly, without the attempt's checks.

Inputs: joint, show hint (false), disable sever effects (false), drop prostheses (true).

1. Refused (message, false) if `canbesevered` is false or it is already severed.
2. The joint is **disabled**, not removed (collide-connected off still blocks contact
   between the two limbs, `physics.md` D30).
3. Separation impulses at the two limbs' midpoint: dir = normalise(A − B) (a random unit
   vector from the **unsynced** stream if |A − B|² < 0.0001); M = mass A + mass B; A gets
   dir × min(M, 500 × mass A), B gets −dir × min(M, 500 × mass B) (impulse helper; rejected
   above 1000 m/s).
4. Connectivity from the main limb through unsevered joints; for **every** limb not reached,
   in limb order (also limbs that were severed before): mark severed (§3.4; no-op if it
   already was); a `RightHand`/`LeftHand` limb drops the item in that hand slot (dropper =
   the character; refused for an item stuck in the hand) and the character stops dragging;
   with "drop prostheses", every worn item serving this limb as a prosthesis is dropped;
   newly severed limbs run their OnSevered effects (dt 1) unless effects are disabled.
5. Unless effects are disabled: blood decal in the current hull at the joint's limbs'
   world midpoint, size clamp(min(mass A, mass B), 0.5, 2) (not a network event).
6. **[client]** If any item in the character's inventory serves limb A or B as a
   prosthesis, effects and the hint are suppressed. Otherwise, unless disabled: for limb A
   and limb B, every gib emitter of the character (air emitters skipped in water, water
   emitters skipped out of water) emits at the limb with amount × clamp(limb mass / ragdoll
   mass, 0.1, 1); the joint's `breaksound` (`world-audio.md` §8.5: not empty, not `none`).
   With "show hint": the limb-severed hint hook.
7. **[server]** status event with affliction and severing data (and the disable flag).
8. Unless effects are disabled: the character's OnSevered effects (dt 1). Returns true.

### 9.6 Death (body effects)

Frozen cleared; movement and TargetMovement 0; held items dropped (unless hands are locked
or the player disconnected); selections cleared; pull joints reset; **every revolute limb
joint's motor disabled** (no joint friction: the corpse goes limp). Afterwards the body
comes to rest (§9.4) once still for 1 s.

### 9.7 Sticking and latching

A limb is "stuck" when it has a stick joint; the only creator in this version is
unreachable, so nothing is ever stuck by it (latching is AI: soft or rigid welds and a
revolute latch joint, `physics.md` §3.7, AI spec). Placing a ragdoll (§12.4) always
detaches every latcher on this character, and detaches this character's own latch when
moved by more than 10 m.

### 9.8 Knockback (submarine impacts; hook)

When a submarine takes an impact (`physics.md` §6.3), each character inside whose
knockback cooldown ≤ 0 gets the cooldown = 5 s, an impulse mass × impulse on every
non-severed limb (velocity cap 10 m/s) and on its collider unless it holds a ladder or a
controller with limb positions; large impacts stun and damage (submarine spec).

---

## 10. Simple physics

- Switched per AI character in the AI part of the character update (`game-loop.md` §4.2,
  §13 step 22): off while dead, unconscious, incapacitated or really stunned (ragdolling
  ignored), or a remote player; otherwise on beyond `simplephysicsdistanceindoors` (in a
  hull) or `…outdoors` from the reference (server: closest player; client: controlled
  character or camera), off again below 90 % of it; clients never simplify on-screen
  characters; `simplephysicsdistanceoffscreen` > 0 overrides on clients (on beyond 1.5 × it
  off-screen, off on-screen within it); a debug flag forces it on.
- Turning on: every non-severed limb body disabled (invisible, no physics), every joint
  disabled; only the collider simulates.
- Turning off: limbs re-enabled; non-severed joints enabled; every non-severed,
  physics-enabled limb placed **at the collider's position and angle** (stacked; joints
  pull them apart over the next steps); pull joints reset with B = the limb position.
- While on: body-at-rest check skipped; centre of mass falls back to the collider;
  controllers run their reduced paths and glue limbs to the collider (`animation.md` §5
  step 10, §16.2 step 15); the limb loop still runs (forces on disabled bodies do nothing,
  status effects still run).

---

## 11. Previous transforms, interpolation, draw positions

- **Body smoothing** (first step of the tick, `game-loop.md` §2 step 3): every active body
  (enabled, not static), then every character collider that is disabled or not static —
  so an enabled dynamic collider is smoothed **twice per tick** (derived). Smoothing:
  if |offset|² < 0.01 the custom factor is cleared; offset = 0 when |offset|² > 100, else
  offset × (custom factor, or lerp(0.95, 0.8, clamp(|offset|², 0, 1))); rotation offset =
  0 when > 2π (positive only), else × lerp(0.95, 0.8, min(|offset|, 1)); advance the
  "suppress smooth rotate" counter (suppression covers the rest of this tick and the
  next).
- **Previous transforms** (`TickSet::CapturePrevious`): every active body stores position
  and angle after the character, status-effect and camera stages and before map entities.
  Disabled bodies (resting corpses, inactive colliders) keep theirs. Any transform set
  with the default flag also resets the previous transform, so teleports and snaps do not
  streak.
- **Draw** (client): position = 100 × (lerp(prev, current, α) + offset) px, + the
  submarine's draw position when the body is in a sub; angle = current if |prev − current|
  ≤ 0.02 rad, else prev + shortest(prev, current) × α, plus the rotation offset. A
  non-interpolated refresh snaps prev to current and clears offsets.
- **Move to target** (lerped placement, network corrections, mirroring): if the target is
  within 10 m, offset = (current + offset) − target and prev = target, so the drawn body
  stays put and then glides; else offset 0. Rotation offset = −shortest(angle + offset,
  target angle). Then the body is set to the target ignoring contacts.
- Draw order and depth are visual (rendering spec).

---

## 12. Hulls, submarines and placement

### 12.1 Hull detection

Inputs: world position (default: collider display position + sub position when inside),
set-submarine (default true), set-in-water (default false).
1. A non-finite position → analytics error, return.
2. New hull = the hull containing the point (world coordinates, edges inclusive, current
   hull tried first).
3. Set-in-water: no hull, or the point is below the new hull's surface → in water.
4. Same hull → return.
5. **Cannot enter** (ragdoll `canentersubmarine` False, or the AI says so) and the new
   hull belongs to a sub: push the collider out — direction from the hull's world centre
   to the character (unit y if closer than √0.001 px); intersect a segment from the hull
   centre, length max(hull width, height) px, with the hull rectangle grown by 32 px on
   each side; on a hit set the collider there (normal transform set: runs a pair search;
   previous transform reset). Limbs are not moved (the distance check pulls them). The
   hull is **not** changed. Return.
6. `canentersubmarine` not True (False or **Partial**) → return without changing the
   hull: partial creatures never switch into sub space.
7. With set-submarine:
   - **in → out** (new hull none or sub-less, old hull in a sub): wait (return) while an
     open (> 0) room-to-room-capable gap of the old sub lies within 150 px orthogonally
     (horizontal gap: y strictly inside it and |gap centre x − x| < 150; vertical gap: x
     strictly inside and |gap centre y − y| < 150; gaps in intact walls ignored), or any
     non-severed limb is within (limb width + height in px) of a gap of the old hull.
     Otherwise clear network states and teleport by (+sub position, +sub velocity).
   - **out → in** (no old hull, new hull in a sub): teleport by (−sub position, −sub
     velocity).
   - **sub → sub**: teleport by (old sub position − new sub position, 0) (a missing sub
     counts as 0).
8. Set the hull: every non-severed limb body and the collider take the hull's sub as
   their submarine (draw offsets), the character's submarine = the hull's sub; attached
   projectiles follow.

Example of the limb margin: limb capsule r 0.1, h 0.3 → size (0.2, 0.5) m → 70 px.

### 12.2 Teleport (between spaces)

`teleport(move, dv)` in sim units: disable, for this step, every contact touching every
non-severed limb; add dv to every non-severed limb's velocity (the **collider's velocity
is not changed** — derived, UNVERIFIED §17); impact damage off for 0.25 s; place the
ragdoll at collider + move without lerp (§12.4); cursor += move; refresh all draw
positions (no interpolation streak).

### 12.3 Character-level hull

The character keeps its own current hull, looked up from its world position early in the
character update (§13 step 8); the ragdoll's hull is updated in the ragdoll pass. They
can differ within a tick.

### 12.4 Placing a ragdoll

`place(target, lerp = false, ignorePlatforms = true, mainLimbToCollider = false)`:
1. Non-finite target → error; no main limb → return.
2. move = target − (main limb position if forced, else collider position).
3. Latchers (§9.7).
4. Collider: lerp → move-to-target (§11); else set ignoring contacts (angle kept,
   previous transform reset).
5. If move is not (nearly) zero, each non-severed limb → ray-checked placement at limb
   position + move from `original` = target: if more than 0.01 m from `original`, cast a
   ray against Wall | Level (+ Platform unless ignoring platforms) and stop at 0.9 × the
   hit fraction; lerp → move-to-target; else set ignoring contacts and reset its pull joint
   (B = A, disabled). Attached projectiles move by the same delta.

### 12.5 Spawning and teleporting a character

- Spawn: the controller (humanoid or fish per `humanoid`) builds the ragdoll at the
  origin (§2); then `place(spawn position in sim)` without lerp, then hull detection with
  set-in-water; the character's submarine = the hull's; contained-ness default from mass
  (`character-params.md` §2); the character is appended to the character list (= update
  order); enabled = not multiplayer; OnSpawn effects. The fish controller waits 0.1 s
  before animating (`animation.md` §16.2).
- Teleport to a world position: hulls and submarine cleared (bodies take no sub), place
  without lerp (world space), hull detection (enters a sub's space if inside a hull),
  character hull = ragdoll hull, AI path reset. Transforms reset the previous transform,
  so teleports are not interpolated.

---

## 13. Body-related steps of the character update (`TickSet::Characters`)

Expands `game-loop.md` §4.2 for the body; character list order.
1. Client update (sounds use the unsynced stream; no simulation effect).
2. Chat volume, invisibility, targeting timers; **knockback cooldown −= dt** (no clamp).
3. A multiplayer client's own character not yet synced → stop.
4. Despawn timer.
5. Disabled → stop.
6. Below the level's maximum entity depth → disable, kill (pressure), stop.
7. Always effects.
8. Previous hull = hull; **character hull** = hull at its world position (current tried
   first).
9. Items in the inventory are moved with the character when it moved more than √0.1 px.
10. Sight and sound ranges (AI spec), attackers, talents.
11. Dead → stop (animation still runs: `animation.md` §17).
12. Network input or (single player) frozen cleared.
13. **Impact-damage timer −= dt**.
14. Pressure (`character-health.md` hooks: pressure timer, implosion; fish have maximum
    pressure protection).
15. InWater / NotInWater effects by the ragdoll's in-water flag; OnActive effects.
16. Controlled-character input (client).
17. Oxygen, health update (afflictions, speed multipliers, stun timer) — `character-health.md`.
18. **Incapacitated** → stun = max(5, stun), pull joints reset, items deselected, stop.
19. **Ragdolling decision** (§9.3); ragdolled or cannot move → stop.
20. **Control** (`animation.md` §4): input → TargetMovement, ignore platforms when
    TargetMovement.y < −0.1 or climbing (unless a controller fixes the pose), crouch,
    cursor facing.
21. Remote interaction, forced deselection.
22. AI characters (after the shared part, even when it stopped early): disabled → stop;
    pet behaviour; dead, unconscious, incapacitated or really stunned → simple physics
    off, stop; simple physics switching (§10); then (authority, not controlled, AI enabled)
    **AI update**, which writes TargetMovement for this tick (AI spec).

Enabling and disabling: disabling sets every non-severed limb body and the collider
disabled (held item bodies too); enabling re-enables them (held items only with an active
holdable). The first assignment always applies. Characters hidden by events are removed
from the character list; showing them again **appends them at the end** (changes update
order) without re-enabling (the distance pass does that).

---

## 14. Constants

| Constant | Value | Units |
|---|---|---|
| px per m | 100 | |
| collider density / friction / restitution / angular damping | 10 / 0.05 / 0.05 / 5 | |
| limb defaults density / friction / restitution / angular damping | 10 / 0.3 / 0.05 / 7 | |
| minimum density | 0.01 | |
| repaired invalid radius | 10 | px |
| joint stiffness default | 0.25 | max motor torque |
| pull joint | 5 Hz, 0.7, 1000 × mass | |
| pull anchor max distance / pull max distance | 50 / 100 | m |
| `colliderheightfromfloor` default | 45 | px × jointscale |
| `impacttolerance` default | 50 | m/s |
| scales clamp | [0.1, 2] | |
| TargetMovement clamp | 20 | m/s per component |
| collider velocity clamp | 64 | m/s per component |
| capped force / impulse velocity | 64 | m/s |
| angular velocity cap (impulse at point) | 16 | rad/s |
| validity limits | 1e10 m, 1000 m/s, 1000 rad/s; freeze after > 3 invalid ticks | |
| distance check | allowed = 2 max(r, w, h) ≥ 1 m; reset 5×; obstacle 0.3 m; ray lockout 1 s; pull-back 10 × mass N, 10 m/s | |
| floor ray | 2 × max(CHFF, head, torso) | m |
| floor recheck | 1 s × U(0.9, 1.1) unsynced, or moved > 0.1 m | |
| on-ground tolerance | 0.1 | m |
| stair margins | bottom + 30 px (ray), + 10 px (contact); top − 80 px (contact) | px |
| platform margins | 16 px (ray), 5 px (contact) | px |
| in-water ratio | 0.8 × stand height | |
| hull water threshold | 0.001 | % |
| collider water forces | hull > 95 % full or surface above collider | |
| buoyancy | 9.6 × mass × multiplier | N |
| drag | min((2v)² × max(h + 2r, h), 500 × mass) | N |
| angular water drag | −0.08 × ω × mass | N·m |
| surface walk threshold | collider y + 1 m; almost full < 5 px; outside gap +100 000 px | |
| splash / wave | \|v.y\| > 5 m/s; wave += clamp(v.y × m, ±5); column 32 px | |
| flow force | 0.035 × max(\|L\| − 0.5 d, 0), × 2 if can move | |
| flow stun | threshold 5, 0.5 s | |
| flow tolerance | + 5/s while ≤ 1.5 × \|F\| and in water, − 1/s otherwise | |
| levitation | gain 5 /s, dead band 0.01 m, slope pull /5, stairs ±1 m/s | |
| impact damage | (impact − T) × 10, ≤ 0.1 × max vitality; T halved while stunned or ragdolled; `blunttrauma` on the nearest limb (limb modifiers apply; human × 0.5) | |
| impact-damage lockout | 0.25 s (impacts, teleports), 0.15 s (CPR) | |
| impact stun | 0.5 × excess, ≤ 5 s | |
| ragdolling | too fast \|v\|² > 64 or v.y < −5 (dry); lock 0.2 s | |
| incapacitated stun | ≥ 5 s | |
| body at rest | collider speed² ≤ 0.01, limb speed² < 0.001, 1 s | |
| barriers | top v.y ≤ −1; bottom v.y ∈ [depth, 10] | m/s |
| in→out gap margin | 150 px; limbs: limb (w + h) px | |
| cannot-enter push-out | hull rect + 32 px | |
| latch detach distance | 10 | m |
| placement ray | stop at 0.9 × hit; skip within 0.01 m | |
| sever impulse | min(mA + mB, 500 × m) | N·s |
| frozen damping | 1.5/dt = 90 | |
| knockback cooldown | 5 s; limb velocity cap 10 m/s | |
| draw smoothing | 0.95 → 0.8; snap if \|e\|² > 100 or rotation > 2π | |
| rotation interpolation snap | 0.02 | rad |
| move-to-target range | 10 | m |

---

## 15. Edge cases and quirks to reproduce

- Invalid shapes are repaired to radius 10 px; a bad collider stops further colliders; a
  bad joint index skips the joint; a bad limb id makes the character uncreatable.
- Categories are not re-applied after a rebuild with an unchanged set (§2.9).
- The floor state persists between throttled checks; outside hulls the floor is never
  refreshed.
- The "already on stairs" alternative of the floor ray is dead.
- Impacts use the collider's velocity even for limb contacts; only collider contacts
  damage unless the collider is disabled.
- The water-entry wave is shared code and changes the hull simulation on all peers.
- The flow-force limb fraction uses the previous tick's limb flags.
- Placing always detaches latchers, even for small corrections.
- Severed limbs keep counting in the ragdoll mass.
- An enabled dynamic collider's draw offset decays twice per tick.
- The rotation draw offset resets only above +2π (large negative errors decay instead).
- The collider keeps its velocity on teleports; only limbs get the sub velocity (verify).

---

## 16. Test plan

Hand-written fixtures: a three-limb ragdoll (capsule torso, circle head, rectangle arm),
two joints (revolute −30…60°, weld), two colliders; a hull fixture set (floor, platform,
stairs, a lower hull through an open hatch, an outside gap).

Unit tests:
1. Body sizes and masses with `limbscale`/`jointscale` 1.5; anchors; flipped limits;
   rest-pose positions (θ = 15°); main limb fallback chain; invalid shape repair.
2. Flip twice = identity; anchors, limits, pull anchors mirrored; legs always mirror.
3. Categories inside/outside a sub, with and without ignore-platforms; refresh only on
   change.
4. Floor ray: flat floor; platform from above and below with target movement ±; stairs
   bottom/top; no hit with a lower hull through an open hatch; onGround tolerance;
   throttle (0.1 m movement, flag change, unsynced timer).
5. Levitation targets, slope pull, stairs ±1 m/s, "stuck" ragdolling at zero velocity.
6. Water: §7.2 numbers; in-water decision (0.8 × stand height, ceiling rule); surface walk
   through an almost-full hull and an outside gap; limb loop flags, splash wave column and
   clamp.
7. Flow force: the §7.4 example over 300 ticks (tolerance ramp, a single stun).
8. Impacts (§8.3 examples A–E): begin-touch only, collider velocity (not the limb's),
   tolerance halving while stunned, damage cap, nearest-limb modifier, 0.25 s lockout,
   no damage for a conscious human stepping off a 2 m ledge, queue applied
   next tick, limb contacts counted only with the collider disabled.
9. Hull transitions: out → in, in → out with the gap margin, sub → sub offsets,
   cannot-enter push-out, partial creatures never switch.
10. Distance check: reset at 5 × allowed; collisions off beyond allowed and restored.
11. Severing: joint disabled, impulses, severed set from connectivity to the main limb.
12. Simple physics on/off: bodies and joints disabled, limbs stacked on the collider.
13. Interpolation: move-to-target keeps the draw position; offset decay factors.

Parity (`#[ignore]`, needs the install and a probe in the original): per-tick collider and
limb transforms of a human falling 3 m onto a floor (impact, stun), a corpse sinking for
10 s, a character entering a moving sub through a hatch (teleport velocities), a
character pushed by a breached door's flow, a crawler walking and swimming.

## 17. Open questions / UNVERIFIED

1. Impact sign for polygon–polygon contacts (§8.4): log fixture order and impact sign for
   a capsule collider landing and a rectangle-limb corpse thrown at a wall.
2. Collider velocity unchanged by a teleport (§12.2): enter a moving sub through a hatch,
   compare collider velocity before and after.
3. Collision masks after a rebuild (§2.9): inspect after a husk transformation.
4. New collider disabled when switching in simple physics (§2.4): a crouching off-screen
   bot.
5. Order of queued impacts across limbs within one step (library contact list order):
   matters only for the strongest-impact/lockout interplay.
6. Stun decay rate (`character-health.md`) decides how long impact and flow stuns last.
   Answered by `character-health.md` §10.2: 1 per second (stun strength = seconds left).

## Ledger notes (to apply)

- `S/Characters/Animation/Ragdoll.cs` — studying, reference: "Building (colliders, limbs, joints, rest pose), categories, update order, hull detection and teleports, floor ray, levitation, water surface, flow forces, collisions and impacts, severing, simple physics, frozen, placement. (spec: docs/specs/ragdoll.md §2, §4–§12)"
- `S/Characters/Limb.cs` — studying, reference: "Limb bodies, joints (weld/revolute motor, limits, flipped anchors), pull joints, mirroring, per-tick update, severed state. (spec: docs/specs/ragdoll.md §2.2, §2.5, §3–§4)"
- `C/Characters/Animation/Ragdoll.cs` — studying, reference: "Client network correction, impact sounds, splash (wave is shared), draw order. (spec: docs/specs/ragdoll.md §5, §7.3, §8.3)"
- `C/Characters/Animation/Ragdoll.cs` — append: "Sever effects: gibs per joint limb, break
  sound, suppression under a prosthesis, hint hook. (spec: docs/specs/ragdoll.md §9.5)"
- `S/Characters/Animation/Ragdoll.cs` — append: "SeverLimbJoint inputs (hint, disable
  effects, drop prostheses), per-disconnected-limb hand drop and prosthesis drop. (spec:
  docs/specs/ragdoll.md §9.5; attempt rules docs/specs/prosthetics.md §2.1)"
- `C/Characters/Limb.cs` — studying, reference: "Wet timer and drips, draw-position refresh; visual. (spec: docs/specs/ragdoll.md §3.3, §11)"
- `S/Physics/PhysicsBody.cs` — add to notes: "water forces, move-to-target and draw smoothing for characters (spec: docs/specs/ragdoll.md §7.2, §11)"
- `S/Characters/Character.cs` — add to notes: "body-related update steps, stun/can-move predicates, ragdolling decision, enable/disable, death body effects, spawn and teleport (spec: docs/specs/ragdoll.md §9, §12.5, §13)"
- `S/Characters/AICharacter.cs` — add to notes: "simple physics switching rules (spec: docs/specs/ragdoll.md §10)"

## Implementation status (Abyssal)

Implemented from this spec (and the sections of `physics.md`, `hull-water.md`,
`game-loop.md`, `character-params.md` and `animation.md` §3 it points to) in
`crates/abyssal-sim/src/sim/characters/`: `build.rs` (§2), `ragdoll.rs` (data model,
§2.4, §2.6, §2.8, §2.9, §3.2, §4, §6.4, §9.2, §9.4–§9.6, §10, §11, §12.2, §12.4),
`update.rs` (§5–§7, §8.3, §9.4, §12.1), `contact.rs` (§8.1, §8.2, §12.2), `control.rs`
(§9.1, §9.3, §10, §13), `env.rs` (what the pass reads from hulls, gaps, subs and
structures), `mod.rs` (components, spawning §12.5, systems, snapshot, `Simulation` API).
Physics additions: `PhysicsScene::step_with` (listener), `solver_mut`, sub-body fixtures
carry their entity id as user value, `World::set_joint_anchors`/`set_mouse_anchor`.

Design: a character is an ECS entity with `GameId`, `Character` (identity plus the
health/control state the body reads: alive, stun, incapacitated, ragdoll input, impact
and knockback timers, impact tolerance, buoyancy multiplier) and `Ragdoll` (body handles
and body state). Bodies live in the scene's single solver world; handles stay with the
character. `EntityOrder::characters` is the character list = ragdoll list (creation
order). Systems: `Characters` (§13 body steps, ragdolling decision, simple-physics
switching), `CapturePrevious` (§11), `Animation` (controller stand-in, then the ragdoll
pass), `Physics` (step with the §8 handler; impacts and stairs written back after it).
Damage and severing go to an outbox (`CharacterEvent`). `SimSnapshot::characters` carries
id, species, sub, hull, collider and per-limb transforms (current and previous, world px),
dir/flip, severed/fade, in-water.

Tests: `crates/abyssal-sim/tests/characters.rs` (18, hand-written fixtures: spawn and
ids, rest pose, settle on a floor, joint limits, hard landing → impact damage and stun
(§8.3 example), sinking and a floating corpse, falling through a hatch, teleports between
hulls and spaces, cannot-enter push-out, flip twice, severing, simple physics, stun and
recovery, crouch collider, previous transforms, frozen, simple-physics distance, gap flow
push with one stun, water-entry wave), unit tests in `build.rs` (§16 items 1, main limb
chain, bad ids) and `update.rs` (§7.2, §6.5, §6.3, §7.4 worked examples). Install:
`characters_stay_together_in_humpback` in `tests/real_subs.rs` (human, crawler,
mudraptor, hammerhead for 600 ticks: human/crawler/mudraptor stand on floors, the
hammerhead (`canentersubmarine` False) is pushed out and sinks in open water; no NaN;
farthest limb 192/183/185/989 px from the collider vs reset 550/780/1200/3000; total limb
masses 10.8/23.1/24.5/197.8 kg).

Not implemented (hooks for later specs): network positions (§5 step 4), the gap
outside-collision refresh (step 8), level barriers (step 11, no level yet), client
visuals and sounds, body smoothing and draw offsets (§11; lerped and plain placements both
reset the previous transform), latching (§9.7), knockback (§9.8), un-severing and
wearables (§3.4), status effects and attack cooldowns (§3.3), runtime limb add/remove and
rebuilds (§2.1 steps 1–2, §2.10 except removing the whole character), dragging, ropes,
items, the death timer and falling prone (animation). Severing from damage and status
effects (§9.5 through `prosthetics.md` §2.1) is implemented in `characters/sever.rs`
(2026-12-20); un-severing by prostheses in `characters/prosthetics.rs`. **The submarine body's own
character handler (`physics.md` §6.3) is not implemented**, so characters outside a sub
collide with its hull fixtures and cannot swim in through gaps; teleports and spawns into
hulls work.

The animation controllers (`animation.md`, its implementation status) replaced the
temporary stand-in; they run in the first pass of `TickSet::Animation` and own the impact
stun, the hand-over to the ragdoll and the collider re-enable.

Assumptions (verify with the probe):
1. A spawned character takes the first free id from 1 (it has no submarine when created,
   like an item spawned without one, `submarine-format.md` §4.4).
2. §2.7 "the main limb is not moved": a joint whose limb B is the main limb is skipped.
3. §2.2 empty slot: limbs after the first missing id are dropped (bodies destroyed).
4. Head and torso heights (§6.2, §7.1) come from the current grounded parameters, set by
   the animation controller (`animation.md` implementation status, assumption 15).
5. §7.1 "0.5 × collider max extent" = 0.5 × max(width + 2r, height + 2r).
6. `floorY` is cached between throttled refreshes like the other floor state; §7.1 step 2
   works on a local copy.
7. §12.1 in → out: "room-to-room-capable" = a gap with two linked hulls; the limb margin
   is the distance from the limb position to the gap rect; every gap of the old hull
   counts for the limb rule (open or not).
8. Platform top and stair top/bottom (§6.2, §8.2) are the structure rect's edges
   (confirmed in the source; stair body geometry `physics.md` §3.4.1).
9. §2.4 "taller" compares the box heights; one solver flag stands for both "physics
   enabled" and "enabled" (new collider on iff not frozen and not in simple physics).
10. §9.4: living characters re-enable every limb except severed limbs past their fade time
   (otherwise the fade disable would be undone every tick).
11. Dead characters count as incapacitated (input not allowed).
12. Impacts queued in a step replace the queue of the previous step, so a skipped ragdoll
   update (disabled, frozen) drops them.
13. The stun affliction decays by 1/s in the character update until `character-health.md`
   exists; max vitality = `vitality` of the first `health` element.
14. Teleport (§12.2): "contacts disabled for this step" is done by refusing the limbs'
   contacts in pre-solve for the next step.
15. The distance check's obstacle ray counts every Wall-category fixture, sensors (broken
   doors) included (literal).

Derived consequence worth checking: a living character spawned in mid-air has collider
velocity exactly 0 in its first ragdoll update and is not on the ground, so §6.5 ragdolls
it ("probably stuck") for one tick and the stand-in hands control to the ragdoll (the
main limb takes the collider's zero velocity).

Spec questions: assumptions 2, 5, 6, 7, 8, 9 and 10 are readings of ambiguous sentences;
the spec should state them. Also: §9.4 "every limb's physics enabled" vs severed limbs;
§12.1 step 7 whether breach gaps count for the limb margin.

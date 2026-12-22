# Projectiles (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the projectile item
component of the original: its data, how a projectile is launched (by turrets, handheld
weapons, status effects and the network), physical flight without continuous collision,
which contacts count as hits, what a hit does (damage hand-off, impulse, speed loss,
deflection, piercing, sticking, removal), hitscan projectiles (ray casts in world and
submarine spaces), sticking joints, deactivation, and real values from vanilla ammo.
Damage itself is in `attacks-and-explosions.md`; the launchers are in `turrets.md` and
`handheld-weapons.md`.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§17 says how).

Related: `physics.md` (§1 units and stepping, §2 collision categories and filter rule,
§3.8 projectile bodies, §4.5 contacts, §6.5 world vs hidden coordinate spaces),
`random.md` (spread pool §6.2, unsynced stream §3), `game-loop.md` (§3.3 item update,
§3.6 status effects, §3.7 spawn/remove queue, §5 physics in the tick),
`attacks-and-explosions.md`, `character-health.md` / `afflictions.md` (what afflictions
do), `wall-damage.md` (structure sections), `turrets.md`, `handheld-weapons.md`.

Path abbreviations as in `turrets.md` (`S/`, `C/`, `V/`, `L/`, `X/`).

## Sources

- `S/Items/Components/Projectile.cs` (data, spread pool, launch paths, physical launch,
  hitscan ray casts, contact filter, impact handling, sticking, collision categories,
  deactivation)
- `C/Items/Components/Projectile.cs` (launch/stick event read, launch particles with
  tracer points)
- `V/Items/Components/Projectile.cs` (launch/stick event write)
- `S/Items/Item.cs` (water drag coefficient and water forces, `Drop`, transform refresh,
  velocity clamp)
- `S/Physics/PhysicsBody.cs` (capped impulses, max extent), `S/Physics/Physics.cs`
  (categories, neutral density)
- `S/Map/Submarine.cs` (`PickBody`), `S/Networking/NetConfig.cs` (velocity caps)
- `S/Characters/Attack.cs` (damage range default, calls from impacts)
- `S/Map/Structure.cs` (`AddDamage` with damage range circle, for the examples)
- `S/Items/Components/Holdable/Throwable.cs` (thrown projectiles)
- `S/Map/Entity.cs` (spread counter reset)
- Install data: `Content/Items/Weapons/{coilgun,railgun,chaingun,pulselaser,flakcannon,depthcharge,weapons}.xml`

## 1. Overview and tick stages

A projectile is an item with a physics body and a `<Projectile>` component (an item
without a body is a content error: reported, the component stays inert). While it sits
in a container it is an ordinary item. Launching drops it into the world, gives it a
velocity and switches its collision category to Projectile; a hitscan projectile instead
resolves its hits with ray casts at once.

| Part | Tick stage (`TickSet`) |
|---|---|
| Launch (impulse, hitscan rays and their hits) | stage of the launcher (`Characters` for periscopes and handheld weapons, `Items` for circuits, auto-operate, throwables and status effects) |
| Flight, contacts | `Physics` (one step, no time-of-impact) |
| Contact filter (accept/ignore, queue the impact) | inside the `Physics` step (collision callback) |
| Impact damage, status effects, sticking | `Items` of the **next** tick (the projectile component's update drains its impact queue) |
| Water drag | `Items` (item update step 7) |
| Deactivation, unsticking | `Items` |
| Removal on hit | `SpawnQueue`, 0.5 s later (delayed call) |
| Tracer particles | client, at launch |

## 2. Data (`<Projectile>` attributes)

| Attribute | Default | Meaning |
|---|---|---|
| `LaunchImpulse` | 10 | Velocity change on launch, m/s (scaled by mass, §5). |
| `ImpulseSpread` | 0 | Relative random variation of the impulse (±). |
| `LaunchRotation` | 0 | Degrees added to the body angle after launch (× body direction). |
| `Spread` | 0 | Degrees; random spread per launch/ray (§4.3). |
| `StaticSpread` | false | Evenly fan multiple rays instead of random spread. |
| `Hitscan` | false | Resolve hits by ray cast (§9). |
| `HitScanCount` | 1 | Rays (or physical launches) per shot. |
| `HitScanMaxRange` | 50 000 | Pixels; ray length (capped at 50 000). |
| `MaxTargetsToHit` | 1 | Hits before the projectile stops. |
| `MaxStructuresToHit` | −1 | Walls/doors before it stops (≤ 0 = not used). |
| `MaxCharactersToHit` | −1 | Characters before it stops (≤ 0 = not used). |
| `RemoveOnHit` | false | Delete after a hit (§8.9). |
| `DoesStick` | false | Stick to anything (legacy). |
| `StickToCharacters`, `StickToStructures`, `StickToItems`, `StickToDoors` | false | Stick targets. |
| `StickToDeflective` | false | Stick even when the hit was deflected by armour. |
| `StickToLightTargets` | false | Stick regardless of the target's mass. |
| `GoThroughLightTargets` | false | Pass through bodies lighter than the threshold. |
| `LightTargetMassThreshold` | −1 | kg; −1 = half the projectile's mass. |
| `StickDuration` | 0 | Seconds the joint is kept unconditionally. |
| `MaxJointTranslation` | −1 | Pixels the prismatic joint may slide (−1 = half the sprite width × scale, max 1000). |
| `JointBreakPoint` | 1000 | Break force of the stick joint. |
| `Prismatic` | true | Prismatic (sliding) joint, else a soft weld. |
| `FriendlyFire` | true | Off = ignore characters friendly to the user. |
| `DamageUser` | false | Whether the shooter's own bodies are hit. |
| `DamageDoors` | false | Damage doors even though doors are not "damaged by projectiles". |
| `DeactivationTime` | 0 | Seconds after launch the projectile stops dealing damage (physical only). |
| `IgnoreProjectilesWhileActive` | false | Don't collide with projectiles while active. |
| `IgnoreProjectilesOfSameTypeWhileActive` | false | Ignore projectiles of the same prefab. |
| `characterusable` (generic) | — | Vanilla rounds set false: only weapons launch them. |

Child `<Attack>` (case-insensitive name): the projectile's attack
(`attacks-and-explosions.md` §2); the last one wins if several. Status effects:
`OnUse` (launch), `OnActive` (while active), `OnImpact`, `OnSuccess`/`OnFailure`
(impact skill roll, §8.6), plus generic ones. Client: `<ParticleEmitter>` children
(tracer points default on, §9.6).

Constants (all "Matches original behaviour"):

| Name | Value |
|---|---|
| Water drag coefficient while launched | 0.1 (item default 5) |
| Bullet-flag speed threshold | 5 m/s |
| Hitscan absolute max range | 50 000 px |
| Hitscan hit list cap | 50 (furthest dropped) |
| Launch speed cap | 0.95 × 64 = 60.8 m/s |
| Target speed cap after impact impulse | 0.5 × 64 = 32 m/s |
| Prismatic stick joint | motor on, max motor force 30, limits on |
| Weld stick joint | 10 Hz, damping ratio 0.5 |
| Absolute translation check for stuck projectiles | 100 m |
| Remove-on-hit delay | 0.5 s |
| Server position-update delay after launch | 1 s |

## 3. Load-time setup

- **Damage range default**: if the attack's damage range ≤ 0, it becomes the body's
  size in pixels: circle → radius; capsule → height ÷ 2 + radius; rectangle → half the
  diagonal (√((w/2)² + (h/2)²)). Sim → display × 100. It decides which wall sections a
  hit damages (`attacks-and-explosions.md` §6.3).
- The body's original collision categories and mask are stored (restored on
  deactivation, §6).
- **Spread index**: every projectile component takes the current value of a global
  byte counter at construction and increments it (wrapping at 256). The counter is reset
  to 0 whenever all entities are removed (end of round). The spread pool is 256 floats in
  [−0.5, 0.5) from a Mersenne Twister seeded 0 (`random.md` §6.2). Reading the pool uses
  the index modulo 256; each launch/ray advances the index by one.

## 4. Launch paths

### 4.1 Handheld weapons: "shoot"

Inputs: user, weapon position (the user's aim source, sim), barrel position (sim),
rotation, list of bodies to ignore, damage multiplier, extra impulse.
1. Ignored bodies := the given list.
2. Spawn := barrel position if a ray from the weapon position to the barrel hits nothing
   of category Wall, Level or ItemBlocking (ignoring the ignored bodies); otherwise, if
   the two points differ by more than 0.01 m, the spawn is placed max(body max extent,
   0.1 m) **behind the weapon position** (away from the barrel), if that is a valid
   number.
3. Internal launch (§4.2) at the spawn.
4. **[server]** with "create network event": remember the rotation and queue a launch
   event with the spread index − 1 (§12).

### 4.2 Internal launch

Reset the body dynamics; set the transform (position, rotation); set the attack's damage
multiplier and the damage multiplier of every OnImpact explosion's attack (note: the
explosion resets its own multiplier when it explodes, `attacks-and-explosions.md` §9.2);
user := the given user (so hitscan hits are credited); run "use" (§4.3) with no
character and the extra impulse; user := the given user again; stop if the item was
removed; record launch position and launch submarine; set the final body rotation again
via the launch-rotation rule (§4.4) without re-finding the hull.

### 4.3 "Use" (common to all launches)

Refused when a character is given and the component is not character-usable, when there
is no body, or when the projectile is already stuck or active.
1. A throwable whose current thrower is set: the thrower becomes the character and all
   the thrower's limb bodies are added to the ignored bodies.
2. **[server]** Move the user's limbs to their lag-compensated positions.
3. Initial angle := body rotation; if the body direction is negative and the item's
   parent inventory is **not** an item container (i.e. it is not launched from a gun or
   loader), subtract π.
4. For each of `HitScanCount` iterations i:
   - launch angle := initial + (i − (count − 1)/2) × `Spread` degrees with static
     spread — computed as radians(index offset) × spread, in that order (matters for
     float parity) — else initial + radians(`Spread` × pool value);
   - advance the spread index;
   - set the body angle to the launch angle (position unchanged, ignoring contacts);
     force the item's submarine back to the initial one (each ray starts in the same
     space);
   - hitscan: run §9 with the direction (cos, sin) of the launch angle; between rays,
     put the item back to the previous position;
   - physical: impulse := (`LaunchImpulse` + extra impulse) × (1 + `Range(−ImpulseSpread,
     ImpulseSpread)` on the **unsynced** stream); run §5 with direction × impulse; then set
     the body rotation by the launch-rotation rule (§4.4).
5. User := the character; apply **OnUse** effects (dt 1, with the user).
6. **[server]** Delay the item's network position updates by 1 s (avoids rubber-banding
   against client prediction).

So a physical projectile with `HitScanCount` > 1 is launched several times in a row;
only the last launch survives (derived; no vanilla physical projectile does this).

### 4.4 Launch rotation rule

Final body angle := angle + body direction × radians(`LaunchRotation`), minus π when the
direction is negative.

### 4.5 Other launchers

- Turrets: set the transform and launcher/attacker/user/damage multiplier, then call
  §4.3 directly with the turret's impulse as the extra impulse (`turrets.md` §8).
- Status effects (`SpawnItem` with aim spread, e.g. flak shrapnel, railgun "reduced
  damage" shells) spawn items that are launched by the spawn logic (status effect spec;
  the launch uses §4.3).
- **[client]** Server launch event: with a known user, "shoot" from the received position
  to itself with the user's bodies ignored unless `DamageUser`, then set the submarine;
  without a user, internal launch only.

## 5. Physical launch

1. Clear the hit set; the item's AI target sight and sound ranges := their maxima.
2. **[server]** If the item was in an inventory, schedule that inventory's network event
   half a correction delay later (in case a client failed to launch it).
3. Drop the item without a network event; water drag coefficient := 0.1; launch
   position and submarine := current; enable the body.
4. Velocity:
   - kinematic body: velocity := the impulse vector (no mass scaling, no cap);
   - otherwise, if |impulse|² > 0.001: apply impulse × mass with a velocity cap of
     60.8 m/s (the resulting velocity is clamped to that length; `physics.md` §6.6). The
     body was reset before launching from a weapon, so the launch speed is
     min(|impulse|, 60.8) m/s **independent of the mass**;
   - otherwise keep the velocity it had before (lets thrown items act as projectiles).
5. Subscribe to the body's collision callback; set the **bullet** flag; enable projectile
   collisions (§6); set active; deactivation timer := `DeactivationTime` if > 0.
6. If a stick joint still exists: clear the stick target and remove the joint.

Launch speed never scales the attack's damage: afflictions, structure and item damage
come only from the attack × damage multiplier. Speed matters for damage only through the
momentum push on the target (§8.4 step 8: contact velocity × projectile mass), the
attack impulse direction, and whether the round reaches the target at all (§7.1).
Example: a coilgun bolt at 60.8 m/s and the same bolt at 20 m/s deal the same 20
structure damage; the momentum push is 0.85 × 60.8 = 51.68 vs 17 N·s.

## 6. Collision categories

| State | Categories | Collides with |
|---|---|---|
| Active, body had categories | Projectile | Character, Wall, Level, ItemBlocking (+ Projectile if the prefab is damaged by projectiles and not ignoring projectiles) |
| Active, body had no categories | unchanged None, but Character if the prefab is damaged by projectiles and not ignoring projectiles | + Projectile in that case |
| Deactivated, original categories and mask both non-empty | original | original |
| Deactivated, otherwise, damageable (by projectiles or melee) with condition > 0 | Character | Wall, Level, Platform, Projectile |
| Deactivated, otherwise | Item | Wall, Level |

Deactivating also unsubscribes the collision callback and, except for hitscan rays
before the last one, clears the ignored bodies.

"Projectile active" (readable by status effects, settable: setting it true makes the
component active and enables projectile collisions; false disables them).

## 7. Flight

- Bodies move in the `Physics` step (dt 1/60 s, no time-of-impact pass).
- Water: items use their own drag (`Item` water forces): drag force = speed² × water drag
  coefficient × volume × 10 at the item's front, **× 0.1 while the bullet flag is set**;
  with the launched coefficient 0.1 this is 1 % of a normal item's drag. Buoyancy and
  angular drag as for items. Item bodies are clamped to 64 m/s in the item update.
- **Update** (component active), in order: count the deactivation timer down (below 0 →
  disable projectile collisions); drain the impact queue (§8); unless removal is
  pending, apply **OnActive** effects (use target = the last hit limb's character or the
  last hit entity; user). The last hit is remembered for the life of the component: a new
  launch does not clear it, so a spear shot again acts on its previous victim until it hits
  something else (derived from the source; certain). Then: if dynamic and the bullet flag is set and speed < 5 m/s, clear
  the bullet flag; if not stuck and not bullet: become inactive (and disable projectile
  collisions if a deactivation timer was still running); then the stick logic (§10).
- So a projectile stays "active" while it moves faster than 5 m/s or is stuck.
- **Position**: an item with a body is where its body is: its status effects, explosions,
  contents, sensors, hull lookup and reach all use the body's place, in flight and while it is
  stuck. The item rectangle follows the body in the item update. An item whose centre is outside
  every hull belongs to no submarine. Below the level's lowest entity depth it is removed.
- **Child components** (a flak bolt's motion sensor) have the projectile's active state: they
  sleep until the launch and after the flight.

### 7.1 Tunnelling without continuous collision

Continuous collision is off (`physics.md` §1.3); the bullet flag has no solver effect.
What keeps fast projectiles from passing through targets:
1. **Speed cap**: physical launches are capped at 60.8 m/s = 1.013 m per tick.
2. **Long bodies**: vanilla turret rounds are long rectangles aligned with their
   velocity, so successive positions overlap or leave short gaps (table below).
3. **Hitscan** for fast small rounds (all handheld bullets, shotgun pellets, pulse laser).
4. **Submarine hull lookup**: a hit on a submarine's world body is turned into a ray cast
   ±1 m along the velocity in the sub's own space to find the wall (§8.2), so walls are
   found even when the round is already past the outer fixture.

| Round | Body (m, after scale) | Speed (m/s) | Travel/tick (m) | Gap between ticks (m) |
|---|---|---|---|---|
| `coilgunbolt` | 0.85 × 0.05 | 60.8 | 1.013 | 0.163 |
| `chaingunbolt` | 0.51 × 0.03 | 60.8 | 1.013 | 0.503 |
| `railgunshell` | 1.075 × 0.15 | 60.8 | 1.013 | none |
| `flakbolt` | 1.70 × 0.10 | 60.8 | 1.013 | none |
| `spear` (harpoon gun) | 0.80 × 0.05 | 25 | 0.417 | none |
| `40mmgrenade` | 0.19 × 0.075 | 20 | 0.333 | 0.143 |
| `depthchargeshell` | 0.512 × 0.34 | 8 | 0.133 | none |

Body sizes are the XML `width`/`height` × the item's `scale` (spear 160 × 10 px × 0.5,
40 mm grenade 38 × 15 px × 0.5). Derived consequence: chaingun bolts can skip targets
thinner than ~0.5 m along their path (e.g. a limb hit edge-on), 40 mm grenades ~0.14 m. UNVERIFIED in the running game; verify with a test level that
fires chaingun bolts at a thin static item row and counts hits.

## 8. Hits

### 8.1 Contact filter (collision callback, inside the step)

Returning "ignore" disables the contact for physics; returning "collide" lets the solver
resolve it. In order:
1. The user was removed → clear the user, ignore.
2. The other body is in the ignored bodies → ignore.
3. The body's original categories and mask are both None → ignore.
4. A character's **collider** (not a limb) → ignore unless that character is in simple
   physics (projectiles hit limbs).
5. `GoThroughLightTargets` and the other body's mass < light threshold → ignore.
6. Sensor fixture → ignore. Body already hit by this projectile → ignore.
7. Submarine body → §8.2 (may ignore, or replace the target with a wall fixture).
8. Limb: severed → push it (impulse = projectile velocity × projectile mass × 0.1 at the
   projectile position) and ignore; if the character is "attached" to this projectile
   (the controller user of a boarding pod) or friendly fire is off and the character is
   friendly to the user → ignore.
9. Item (body user data or a trigger component's item): same prefab while ignoring the
   same type → ignore; condition ≤ 0 → ignore; not damaged by projectiles and not a door
   → ignore.
10. A holdable that cannot push → ignore.
11. Otherwise: add the body to the hit set; queue an impact (fixture, the contact
    manifold's local normal, the projectile's current velocity); set active; with
    `RemoveOnHit`, reset the projectile's dynamics now; if the max targets are reached
    (§8.3) or the body is a level cell → disable projectile collisions and **collide**;
    else **ignore** (the projectile passes through and keeps flying).

### 8.2 Hitting a submarine's outer body

Only while the projectile is in the Projectile category (a merely dropped item is not
filtered). For a submarine body:
- If the fixture belongs to an item of another submarine than the launcher's → not
  ignored (handled as that item).
- Direction := normalized velocity, or the contact normal when nearly still.
- Cast a ray in the submarine's space from (projectile − sub position − direction) to
  (… + direction), category Wall, ignoring the ignored bodies.
- If it hits a body with fixtures whose owner is a structure or an item, **and** the hit
  is ahead of the launch position (dot((position + velocity direction) − launch position
  in the same space, direction) > 0; a launch position recorded inside a sub is moved to
  world space when the projectile is now outside), the target becomes that wall's first
  fixture (ignored if already hit). Otherwise the contact is ignored.

So rounds fired from inside a sub do not hit their own hull "behind" the turret, and
rounds from outside hit the wall they reached.

### 8.3 Max targets

Reached when: characters hit (limbs or colliders) ≥ `MaxCharactersToHit` (if > 0), or
walls/doors hit ≥ `MaxStructuresToHit` (if > 0), or all hits ≥ `MaxTargetsToHit`.

### 8.4 Impact handling (next tick, item update)

For each queued impact, in order:
1. User removed → clear it. Ignored body → skip. Character collider not in simple
   physics → skip. Remember the target fixture as the last target.
2. remaining := max(`MaxTargetsToHit` − hits so far, 0) (for physical projectiles the
   current hit is already counted); speed factor := min(0.4 + 0.1 × remaining, 1);
   deflected factor := 0.1.
3. By target:
   - **Submarine body, fixture not an item** (hitscan rays in world space): move the item
     into that sub's space (position − sub position, submarine := sub) and return "hit"
     only for non-hitscan (hitscan: not a hit; the in-sub ray finds the wall, §9).
   - **Limb**: piercing rounds (`MaxTargetsToHit` > 1) keep full speed (factor 1,
     deflected 0.8). Skip severed limbs, missing/removed characters, attached or friendly
     (as §8.1). Last damage source := the item; attack the limb
     (`attacks-and-explosions.md` §5.2) with the user (or the attacker if no user) at the
     projectile's world position, dt 1. The attack carries the damage multiplier set at
     launch (§4.2) and penetration = round + launcher's ranged weapon. Its impulse
     direction is the projectile body's velocity **when the impact is processed** (after
     the physics step that may already have changed it), falling back to the body's
     facing when that velocity is zero (`attacks-and-explosions.md` §5.1 step 4); hitscan
     rays carry the unit ray direction as velocity (§9 step 1).
   - **Item** (body, component or fixture owner): skip removed; skip an item's external
     fixture on the launcher's own sub; if the attack exists and the item is damaged by
     projectiles (or is a door with `DamageDoors`) and condition > 0 → attack the item.
     **[client]** health bar for the local shooter.
   - **Other damageable** (structures, level objects…): if the projectile is outside any
     sub, the target is a structure of a sub and farther than 10 000 px, the item's
     submarine := that sub (keeps coordinates consistent); attack it at the projectile's
     world position.
   - **Level cell**: if destructible and the attack's level wall damage ≠ 0, attack the
     matching destructible level wall.
4. Last damage source of a hit character := the item.
5. **Skill roll**: OnSuccess, unless there is a user and `Range(0, 0.5)` (unsynced) >
   the projectile's degree of success for that user → OnFailure. The degree of success
   uses the projectile component's own required skills; with none (every vanilla round)
   it is 1, so the roll never fails (the draw is still taken).
6. **[client]** conditional sound and OnImpact sound.
7. **[authority]** Status effects: on a limb: the conditional type and **OnImpact** with
   the character and limb as targets and the character as use target; then the OnImpact
   effects defined in the **hit limb's own attack** (targets: This → user; Character or
   UseTarget → the hit character; Limb → the limb; nearby items/characters around the
   limb). Otherwise the conditional type and OnImpact with the hit entity as use target.
   **[server]** an "apply status effect" event per type with the world position.
8. **Impulse on the target body**: velocity at contact time (queued with the impact) ×
   projectile mass, applied at the body's centre with no per-impulse cap (zero for
   hitscan), then the target's speed is clamped to 32 m/s. This is applied for every
   target that reaches this step (limbs, items, structures and level cells; the
   submarine-body case of step 3 has already returned), in addition to the attack's own
   target impulse (`attacks-and-explosions.md` §6.1), and is not scaled by the damage
   multiplier. Worked example: harpoon spear (0.48 kg, 25 m/s at contact) into a limb →
   momentum 12 N·s on the limb, plus the attack's 20 N·s target force along the spear's
   velocity (hit limb capped at 32 m/s, main limb at 64 m/s); a revolver round → 0 N·s
   momentum, 10 N·s target force.
9. If max targets are reached or the last hit was a level cell → disable projectile
   collisions.
10. **Deflection**: if any damage modifier applied by the attack deflects projectiles and
    sticking to deflective targets is off → velocity × deflected factor (no sticking this
    impact). "Applied" = collected on the limb for an affliction that passed its matching
    modifier's probability and armour sector (`character-health.md` §5.5 step 3), even if
    penetration raised it to 1. Example: a coilgun bolt (max targets 1) hitting a torso in
    body armour (gunshot/lacerations modifier deflects) → velocity × 0.1; a railgun shell
    (max targets 20) → × 0.8.
11. **Sticking** (§10) when either
    (a) no remaining hits, not already stuck, `StickToStructures` and the target is a
    structure, **or**
    (b) (`StickToLightTargets` or the target's mass ≥ threshold) and (`DoesStick`, or
    `StickToCharacters` with a limb/character, or an item: doors need `StickToDoors`,
    other items `StickToItems`).
    Note the grouping: condition (b) does not require "no remaining hits" or "not already
    stuck" (the joint creation itself refuses a second joint). **[authority]** stick to
    the structure's **submarine body** when the structure belongs to another sub than the
    projectile, else to the target body, along the projectile's current facing (cos, sin
    of its rotation). **[server]** stick event. Velocity × speed factor. Return "hit" for
    hitscan only (stops further rays) — physical projectiles return "not hit" here.
12. Otherwise velocity × speed factor.
13. Items contained in the projectile are moved to its position.
14. `RemoveOnHit`: removal pending; hide the item; disable its body; queue its removal
    0.5 s later (unless already removed). Return "hit".

### 8.5 Worked example: coilgun bolt on a wall

Bolt 0.85 × 0.05 m → damage range = √(0.425² + 0.025²) × 100 = 42.57 px. Fired from a
coilgun (damage multiplier 1): attack structure damage 20 → every wall section whose
rectangle intersects the circle of 42.57 px around the bolt takes 20 damage
(`attacks-and-explosions.md` §6.3); items take 10 (× the item's `ItemDamageMultiplier`).
On a human limb (penetration 0.1 + 0 from the turret; no armour): lacerations 15 × 0.5 =
7.5, bleeding 1 × 0.75 = 0.75, stun 0.025; with the turret's damage multiplier m these
become 7.5·m and 0.75·m (stun is also affected by attack multipliers: 0.025·m); target
impulse 0. Speed factor with one target:
remaining 0 → 0.4. OnImpact: particles and `<Remove/>` (the bolt is removed by its status
effect, not by `RemoveOnHit`). Unused bolts remove themselves 3 s after leaving the
container (`OnNotContained` delay 3).

### 8.6 Worked example: railgun shell piercing

`maxtargetstohit` 20: each contact is accepted without physical response until 20 hits.
Limb hits keep full speed (factor 1); a wall hit after 3 earlier hits: remaining =
20 − 4 = 16 → factor min(0.4 + 1.6, 1) = 1. The shell's OnImpact effects decide the rest
(explosion when condition ≥ 99, condition −5 per impact, a spawned "reduced damage" shell
when hitting a structure with health ≥ 75 that sets its own condition to 0, removal on
break).

## 9. Hitscan

Run per ray at launch (§4.3):
1. Drop the item without a network event; water drag 0.1; enable the body; velocity :=
   the unit direction (so the impact code knows the direction); set active.
2. Ray length := min(`HitScanMaxRange`, 50 000) px; start = item sim position; end =
   start + direction × length. **[client]** a visual end point at most one screen width
   away (1000 px on the server).
3. Ray casts (each returns a list of hits with fixture, point, normal, fraction, sub):
   - in the item's current space (its submarine if any);
   - if the item is in a sub: also in world space (start/end + sub position), and in
     every other sub's space;
   - if not: in every other sub's space.
   Hits in other subs' spaces are converted back to world points (submarine none).
4. One ray cast in a given space:
   - First an AABB query of ±0.001 m around the start: fixtures that contain the start
     point count as a hit at fraction 0 with normal −direction, after the filter below
     (plus: level objects that don't take level wall damage, vine tiles, sensors,
     non-colliding fixtures, ruin rooms and hulls are skipped; in a sub space anything not
     belonging to that sub and level cells are skipped; level cells are skipped when
     either the item or the space is a sub; items: skip itself, broken items, items not
     damaged by projectiles unless doors; gaps' outside blockers; holdables that can't
     push; non-items must be Character, Wall or Level category).
   - Then the world ray cast over categories Character, Wall, Level, ItemBlocking,
     Projectile and LagCompensation, with similar filters (non-colliding fixtures are
     skipped except lag-compensation bodies; in a sub space: other subs' entities, limbs
     of characters in other subs and the level top/bottom barriers are skipped; level
     cells are skipped when the hit point lies inside a hull and the item is in a sub).
     Every accepted fixture is recorded (the cast continues through it); when more than
     50 are recorded, the furthest one is dropped first.
5. Sort all hits by fraction (stable). For each hit: put the item at the hit point
   (submarine := the hit's sub), refresh its transform, run §8.4 with zero velocity; if
   it counts as a hit, add the body to the hit set and stop when max targets are reached
   or this was the last hit (client tracer from the ray start to the item).
6. If max targets were **not** reached: restore the rotation, tracer to the visual end
   point, and the projectile is lost: removed directly when there is no spawner, else
   **[authority]** queued for removal; **[client]** hidden until the server removes it
   (shown again after 1 s if not).

Note: fractions from different spaces are compared directly; all rays have the same
length, so fractions are comparable.

### 9.1 Worked example: shotgun shell

`shotgunshell`: hitscan, 8 rays, spread 15°, random (not static) → each ray deviates by
15° × pool value ∈ [−7.5°, 7.5°) from the weapon direction (plus the weapon's own spread,
`handheld-weapons.md` §3.4), consuming 8 consecutive pool entries. Every pellet damages
the first target it accepts. The hit set is **not** cleared between rays of one shot
(only a physical launch clears it, §5), but the hitscan hit test does not consult it, so
a body already hit by an earlier pellet **can be hit again** by later pellets: eight
pellets into one limb deal eight times the damage. The shared set has three effects
(derived from the source; certain):
- after the first pellet that hits, max targets (1) is already reached, so every later
  pellet still stops at its first accepted hit (no change);
- a later pellet that hits nothing does **not** take the "lost projectile" branch (§9
  step 6), because max targets count as reached; only misses before the first hit queue
  the removal (the shell's remaining pellets still fire, since removal is deferred);
- the impact speed factor uses remaining hits = max(max targets − hits so far, 0), so
  from the second recorded hit on it is 0.4 instead of 0.5 (it only matters for
  sticking and deflection, not for hitscan damage).

Damage per pellet is a full, independent attack: on an unarmoured human limb each pellet
gives gunshot wound 8 × 0.5 = 4, bleeding 6 × 0.75 = 4.5, stun 0.1, a 4 N·s target
impulse and its own severance attempt (p 0.5); eight pellets into one limb → 32 gunshot
wound, 36 bleeding (before stacking rules), 8 impulses. Each pellet also rolls its own
probability draws on the limb.

### 9.2 Tracer and particles (client hook)

Launch particles are emitted at the item position (converted to world coordinates) with
the projectile's angle and tracer points (start, end) for emitters that use them.

## 10. Sticking

- **Create** (refused if a joint exists): reset the projectile's dynamics; joint between
  the target body (body A) and the projectile (body B) at the projectile position, world
  coordinates:
  - prismatic along the axis (projectile facing): motor on with speed 0 (never set), max
    motor force 30; limits on with lower = upper = 0 (never set, library defaults), so the
    slide is **locked** (equal-limits state); break point `JointBreakPoint`. Max translation (pixels): if not yet set and the
    item has a sprite and the attribute is < 0, half the sprite width × item scale; then
    capped at 1000; stored in sim units once per component.
  - weld: frequency 10 Hz, damping ratio 0.5.
  Stick timer := `StickDuration`; stick target := the body; add the joint to the world;
  set active; a limb target registers the projectile on its character's attached list.
- **Each update while stuck**: if a stick duration was set and its timer > 0, count down
  and stop; if the target is a limb in another submarine than the projectile, or a
  prismatic joint has translated more than 100 m, refresh the item's transform (moves it
  into the right space). **[authority]** Unstick when the target was removed (limb →
  character removed; entity → removed), a prismatic joint has slid farther than the max
  translation, or the joint is disabled (broken); **[server]** stick event.
- **Why a reeled target stays stuck** (settled 2026-12-21):
  - A **break** happens when the joint's reaction force exceeds `JointBreakPoint`. The
    reaction force is the accumulated linear, limit and motor impulse × 1/dt. It is checked
    after each velocity solve (`physics.md` D31). Handheld spears use the default 1000 N; the
    coilgun harpoon uses 20000.
  - The joint carries only what keeps the projectile with its target. A rope's target pull
    acts on the stuck limb (`ropes.md` §5.8), not on the spear. The only rope force through
    the joint is the projectile pull (spear 5 N, `ropes.md` §5.5). Breaking at 1000 N needs an
    impulse of more than 16.7 N·s in one tick, about 35 m/s of sudden velocity change for a
    0.48 kg spear. Collisions or teleports can cause that; steady reeling cannot.
  - The **slide** rule fires only on solver drift beyond the max translation (spear: sprite
    width 168 × scale 0.5 / 2 = 42 px = 0.42 m), because the limits lock the slide.
  - So a stuck spear normally stays stuck until the target is removed or a rope snap rule
    (`ropes.md` §5.3, §7) cuts the rope. A rope snap does **not** unstick the projectile;
    only unsticking snaps the rope.
- **Unstick**: clear the target, remove the joint (if still in the world); if the bullet
  flag is clear, become inactive (and disable projectile collisions if the deactivation
  timer still runs); snap a rope; remove from the character's attached list.
- Dropping the item by a character disables projectile collisions and unsticks. Putting an item
  into an inventory drops it from where it was first, so picking up a stuck spear (possible
  like any other item, where it is seen) unsticks it and snaps its rope.
- A projectile stuck to a limb follows the limb's character through an opening into the other
  submarine space. One stuck to a submarine's outer body belongs to no submarine.
  Removing the component unsticks.

## 11. Thrown items as projectiles

A throwable with a projectile component (e.g. none in vanilla handheld ammo) is launched
with the thrower's limbs ignored (§4.3 step 1). Without an impulse it keeps the thrown
velocity (§5 step 4).

## 12. Network hooks (for the network spec)

Server → client projectile event (only when event data is present; a leading flag
says so): launch flag; if launch: user entity id (u16, null id if none), launch position
x and y (f32, sim), launch rotation (f32), spread counter (u8, the index **before** the
launch), launch submarine id (u16); then a "stuck" flag (stuck target set, item and
target not removed); if stuck: submarine id, hull id (u16), sim position x, y (f32),
joint axis x, y (f32), a target type byte (structure 0, limb 1, character 2, item 3,
submarine 4, level wall 5, unknown 6) and per type: structure id + body index (byte, 0 if
not found); item id; sub id; character id + limb index (byte); level cell index (i32 in
the level's cell list); character id. Client: launch as §4.5 with the spread index set
from the message; stuck: recreate the joint. Byte parity belongs to the network spec.

## 13. Vanilla values

| Round | Launcher impulse + own | Hitscan | Attack (structure / item / afflictions) | Notes |
|---|---|---|---|---|
| `coilgunbolt` | 80 + 0 | no | 20 / 10 / lacerations 15, bleeding 1, stun 0.025; penetration 0.1; sever 0.25 | doors damaged; removed on impact and 3 s after leaving the box |
| `coilgunboltexplosive` | 80 + 0 | no | 10 / 10 / explosiondamage 10 … | OnImpact explosion range 300 |
| `chaingunbolt` | 100 + 0 | no | 8 / 12 / lacerations 12, bleeding 2, stun 0.025 (+0.025 at p 0.5); penetration 0.1; sever 0.1 | spread 9.5°, remove on hit, lifetime 2 s |
| `railgunshell` | 80 + 0 | no | 75 / 50 / explosiondamage 100, bleeding 10, stun 3; penetration 0.5; target force 350; sever 2.5 | max targets 20 |
| `pulselaserbolt` | — | yes | 5 / 25 / explosiondamage 40, stun 0.5; penetration 0.5; target force 100; sever 1 (a `penetration` attribute on the `<Projectile>` element itself is not a projectile property and is ignored) | remove on hit; OnImpact explosion range 150 |
| `flakbolt` | 70 + 0 | no | 30 / 15 / level walls 100 / explosiondamage 70, bleeding 20, stun 4; penetration 0.1; sever 1 | breaks after 0.25 s or on impact → 22 shrapnel (impulse 22, spread 0.2, damage user) + small explosion |
| `depthchargeshell` | 0 + 8 | no | none (no attack) | impact → condition 0 → the shell's own OnBroken explosion (range 700, `attacks-and-explosions.md` §11 item 6) and `<Use/>` of the contained explosive |
| `spear` | 20 + 5 (harpoon gun) | no | 15 / 15 / lacerations 35, bleeding 35, stun 0.5; target force 20; sever 0.1 | sticks to characters, items, structures, deflective and light targets, not doors |
| `revolverround` | — | yes | 10 / 10 / gunshotwound 24, bleeding 16, stun 0.3; penetration 0.1; target force 10; sever 0.2 | remove on hit |
| `smground` | — | yes | 4 / 4 / gunshotwound 12.5, bleeding 12.5, stun 0.2 at **p 0.1**; target force 5; sever 0.1 | remove on hit; SMG adds penetration 0.15 and multiplier 1.3 |
| `shotgunshell` | — | yes, 8 rays | 1 / 2 / gunshotwound 8, bleeding 6, stun 0.1; target force 4; sever 0.5 | spread 15°; remove on hit |
| `riflebullet` | −10 + 35 (no effect: hitscan) | yes | 15 / 15 / gunshotwound 55, bleeding 33, stun 0.6; penetration 0.6; target force 12; sever 0.5 | remove on hit |
| `40mmgrenade` | 0 + 20 | no | 40 / — / explosiondamage 50; penetration 1; sever 5 | OnImpact explosion range 300 |

Masses (density × area, area = XML size × item scale): coilgun bolt 0.85 kg, chaingun
bolt 0.153 kg, railgun shell 4.8375 kg, flak bolt 3.4 kg, spear 0.48 kg (12 × 0.8 × 0.05),
40 mm grenade 0.4275 kg, depth charge 3.4816 kg.

## 14. Edge cases and errors

- No body → error at construction; never launched, never found by turrets.
- Already active or stuck → "use" refuses (a second trigger cannot relaunch a flying
  round).
- `LightTargetMassThreshold` < 0 → half the projectile mass.
- Kinematic projectiles ignore the speed cap.
- Hitscan with no hit → removed (authority) / hidden (client).
- A user removed mid-flight is cleared at the next contact or impact.
- NaN spawn positions in "shoot" are ignored (the weapon position is used).

## 15. What Abyssal must reproduce exactly vs. may change

Exact: spread pool indexing and counter (multiplayer clients recompute spread from the
index), launch speed cap, collision category switching, contact filter order, the
next-tick impact processing, the speed factors, sticking conditions including the
operator grouping, hitscan space handling and the 50-hit cap, the 0.5 s removal delay.
May change: tracer drawing, hiding timings on clients.

## 16. Test plan

Hand-written fixtures: a rectangle-body bolt item with a projectile and an attack
(structure damage 20), a static wall structure, a limb-like dynamic body tagged as a
character limb, a hitscan round, a sticking spear.

1. **Damage range default**: rectangle 85 × 5 px → 42.57 px; circle r → r; capsule.
2. **Launch speed**: impulse 80 on masses 0.153, 0.85 and 4.84 kg → all 60.8 m/s.
   Impulse 20 → 20 m/s. Kinematic → velocity = impulse.
3. **Next-tick impact**: contact in tick N's physics step → damage applied in tick N+1's
   item stage, velocity taken at contact time.
4. **Pass-through**: max targets 3 → first two contacts ignored by the solver, third
   collides; speed factors 0.6, 0.5, 0.4 (physical counting) applied in order.
5. **Sub hull**: bolt from outside hits the sub body; in-sub ray finds the wall within
   ±1 m; a hit behind the launch point is ignored.
6. **Hitscan**: two walls on the ray → the nearer one is hit, the far one not; start
   inside a fixture → hit at fraction 0; 60 thin bodies → only the 50 nearest recorded.
7. **Static spread**: 3 rays, spread 10 → −10°, 0°, +10°, computed as radians(−1) × 10
   etc. (bit-exact float32).
8. **Spread pool**: projectile created as the 3rd since reset → first pool value index 2;
   compare with `random.md` §6.2 values.
9. **Sticking**: spear into a structure → prismatic joint, max translation = half sprite
   width × scale; break when slid farther; unstick on target removal.
10. **Deactivation**: deactivation time 0.5 s → no damage after 30 ticks.
10a. **Impact damage hand-off**: §8.4 step 8 spear momentum 12 N·s + target force 20;
    hitscan momentum 0; deflection factors 0.1 / 0.8; skill roll always OnSuccess without
    required skills; shotgun pellets 8 × 4 gunshot wound on one limb (§9.1); §8.5 bolt on
    a limb (7.5, 0.75, 0.025).
11. **Parity (install, `#[ignore]`)**: load vanilla ammo XML and check §13; trace a
    coilgun shot against a wall in the original and compare impact tick and damaged
    sections.

## Open questions / UNVERIFIED

- Chaingun tunnelling (§7.1).
- Resolved from the source: shotgun pellets share the hit set but may hit the same body
  again (§9.1); the launcher damage multiplier given to OnImpact explosions is discarded
  by the reset at explode time (`attacks-and-explosions.md` §9.2).
- The status-effect launch path (`SpawnItem` aim spread) is specified by the status
  effect spec; here only the projectile side.
- Client prediction of hitscan hits (hide/show) is visual; verify timings with a
  listen server.

## Ledger notes (to apply)

- `S/Items/Components/Projectile.cs` — studying, reference: "Projectile data, spread
  pool index, shoot/launch/use paths, capped physical launch, collision categories, no-CCD
  flight, contact filter incl. sub hull lookup, next-tick impact handling, speed factors,
  deflection, sticking joints, hitscan ray casts in all spaces. (spec:
  docs/specs/projectiles.md §2–§11)"
- `C/Items/Components/Projectile.cs` — studying, reference: "Launch/stick event read,
  tracer particle emitters. (spec: docs/specs/projectiles.md §9.2, §12)"
- `V/Items/Components/Projectile.cs` — studying, reference: "Launch/stick event write
  fields and stick target types. (spec: docs/specs/projectiles.md §12)"
- `S/Items/Item.cs` — add to notes: "Water drag ×0.1 for bullet bodies, launched drag
  coefficient 0.1. (spec: docs/specs/projectiles.md §7)"
- `S/Map/Submarine.cs` — add to notes: "PickBody nearest-hit ray with start-inside
  query, used by launches. (spec: docs/specs/projectiles.md §4.1, §8.2; turrets.md §8)"

## Implementation status (Abyssal)

Implemented (2026-12-20) from this spec only in `crates/abyssal-sim/src/sim/weapons/`
(`projectile.rs`, `contacts.rs`, `spawn.rs`); data in
`crates/abyssal-content/src/prefabs/weapons.rs` (`ProjectileDef`).

- §3: spread index from the global byte counter (`SpreadCounter`, taken when the item's
  weapon state is created: at load in item order, then at runtime spawns), the spread pool
  (`spread_pool`, MT seeded 0, float subtraction), damage range default from the body
  (× prefab scale), original categories.
- §4: shoot (wall ray weapon → barrel, spawn behind the weapon), internal launch, use
  (static/random spread per ray, unsynced impulse spread, OnUse), launch-rotation rule
  via the body angle; status-effect spawns launch through §4.3 (`launch_spawned`).
- §5: physical launch with its own body (`OwnBody`, created at runtime; speed =
  min(|impulse|, 60.8) after the reset, kinematic: velocity = impulse), bullet flag,
  projectile collisions, deactivation timer.
- §6: category switching (active/deactivated rows).
- §7: update (deactivation, impacts, bullet below 5 m/s, inactive when slow and not stuck).
- §8.1–§8.2: the contact filter inside the step (wraps the character handler: both run,
  results AND-ed), including the submarine-hull ray ±1 m in the sub's space and the
  "ahead of the launch position" test; severed limbs pushed after the step.
- §8.3–§8.4: max targets, next-tick impacts: attack per target (limb, collider in simple
  physics, item damaged by projectiles or door with `DamageDoors`, wall), skill roll
  (OnSuccess/OnFailure), OnImpact with the use target, impulse on the target (clamp 32
  m/s), speed factors, sticking with the operator grouping, remove on hit after 0.5 s.
- §9: hitscan rays in the item's space, world space and the other subs' spaces, start-
  inside AABB query, 50-hit cap, sorted hits, the lost-projectile removal, tracer event.
- §10: prismatic (motor 30, limits 0 and 0: the slide is locked; ± max translation until
  2026-12-21) and weld (10 Hz, 0.5) stick
  joints with the break point; unstick on target removal, slide beyond the max or a broken
  joint.

Spaces: a projectile launched inside a hull lives in that sub's hidden space; a spawn
outside every hull (turrets) is in world space. Since 2026-12-20 a flying projectile whose
position leaves every hull of its sub moves to world space (body moved by the sub's offset,
velocity unchanged, `physics.md` §6.5 item rule), and one entering a hull moves into that
sub's hidden space (`projectile::update_space`).

Runtime bodies (2026-12-20, `sim/item_bodies.rs`): items spawned loose in a sub get a free
physics-scene body; items dropped without one (spawned into an inventory, loaded in a
container, attached) get one at the drop position; a projectile or thrown item that comes to
rest unstuck hands its weapon-owned body over to a free body (same transform and velocity),
so spears and darts can be picked up again; launching removes the free body again. Items
outside every sub have no free body yet (the scene keeps item bodies per sub).

Parity audit package S1 (2026-12-22): items are where their own body is
(`weapons::own_body_pose`, used by the effects' positions, containers, reach and focus;
`item_bodies::follow_flights` moves the rectangle); a shot outside belongs to no submarine; water
forces on shots and thrown items (`physics.md` §6.6, 0.1 × 0.1 as a bullet, thrown 0.5); level walls stop every shot (§8.1
step 11) and destructible ones take the level wall damage at the touched point; devices on the outside of
another submarine stop a shot (§8.2), also hitscan rays; deflected rounds bounce and never stick (§8.4
step 10); a foreign wall's spear is joined to the submarine's hull (§8.4 step 11, `Stick::entity` none);
stuck projectiles follow their limb between spaces and can be picked up (`projectile::picked_up`);
OnActive effects with the last hit as use target (`projectile::active_args`), and the character property `Mass`
(whole ragdoll) their conditions ask for (spears drag on targets below 30 kg); child components follow the
active state; `FriendlyFire`, the passenger of a boarding pod; the momentum push acts at the target's centre;
used-up rounds are hidden until their removal. Tests: `tests/weapons_parity.rs`, install tests
`vanilla_flak_bursts_next_to_a_monster`, `vanilla_spear_drags_on_its_target`.

Not yet (hooks): network events and lag compensation, the hit limb's own attack effects (monster
limbs). Direct hits on level objects that take wall damage: hitscan rays stop at the trigger of such an object
(cave crystals and plants have no other body) and break it; a flying round passes it, because vanilla's triggers
react to people only (2026-12-22, `a_ray_breaks_a_crystal`). `LaunchRotation` (§4.4): `a_dart_flies_point_first`. Tests: `tests/weapons.rs::landed_dart_can_be_picked_up_again`,
`dart_leaving_the_hull_moves_to_world_space`, `spawned_loose_item_has_a_body_and_falls`,
`dropped_item_gets_a_body_at_the_hand`.

Tests: unit tests (`projectile.rs`: speed factors §16.4, launch speeds §16.2, static
spread §16.7, damage range §16.1), fixture tests `tests/weapons.rs` (hitscan wall hit,
spear flight speed and next-tick wall damage), install test `tests/weapons_install.rs`
(§13 values, revolver rounds hit a crawler in Humpback, coilgun bolts launched).

Client drawing (2026-12-20): flying and stuck projectiles with a body (`Simulation::projectiles`)
are drawn as items at their body pose (position and angle) by the per-frame item drawing
(`crates/abyssal/src/view/items/`), with their own sprites and depths, instead of the earlier
UI marks; items whose draw state reports a body use that. Hitscan tracers are the projectile's
particle emitters with tracer points (§9.2, `view/weapons.rs`).

# Wall damage, breach gaps and holes (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original damages
structures ("walls"): how a wall is split into sections, what health a section has, every
way damage reaches a section, the per-section rule that turns damage into a **breach gap**
(an opening through which water and air flow) and, at full damage, into a **hole** (the
wall's physics body is cut there), how repair removes both, and what is saved and sent over
the network. Water flow through the gaps is owned by `hull-water.md`; this spec owns when a
wall gap exists, its rectangle, orientation and open amount.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§16 says how). Callers
(explosions, weapons, monsters, repair tools, impacts) appear only as **hooks**: what they
pass in. Their own formulas belong to their specs.

Related: `hull-water.md` (§4.1 gap state, §4.3 linking, §4.4 re-linking, §4.6 open setter,
§4.7 overlaps, §5.2 outside collider), `submarine-format.md` (§3.2 `Structure` loading,
§4.4 ids taken and freed at once, §2.3 scale/rotation/flips), `map-entity-prefabs.md`
(§3.1 prefab attributes, §3.5 orientation and sections), `physics.md` (§2 categories, §3.3
submarine body, §3.4 interior structure bodies, §6.3 impacts and character entry),
`world-rendering.md` (§8.1 damage shader, §4.7 convex hulls), `game-loop.md` (§3 item 2
structure update, §5.1 submarine body update), `random.md` (streams).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`, `X/` = `Libraries/XNATypes/`.

## Sources

- `S/Map/Structure.cs` (wall section type; constants; orientation; `CreateSections`,
  `UpdateSections`, `CreateRectBody`, merged rects; section queries; both `AddDamage`
  forms; `SetDamage`; breach explosion; `FindSectionIndex`, `SectionPosition`, direction
  unit, body rotation/offset/size; load, save, `OnMapLoaded`; `Update`; removal; flips;
  upgrades hook; `SetDisabled`)
- `C/Map/Structure.cs` (impact sound, damage particles and sounds, network read, damage
  shader parameters, convex hulls: only what they read or trigger)
- `V/Map/Structure.cs` (network write, karma hook)
- `S/Map/StructurePrefab.cs` (`Body`, `BodyWidth/Height/Rotation/Offset`, `Platform`,
  `Health`, `MinHealth`, `IndestructibleInOutposts`, `DamageSound`, `DamageParticle`,
  `ishorizontal`)
- `S/Map/MapEntity.cs` (`Position`, base scale, `MapLoaded` order, rotation fields)
- `S/Map/Gap.cs` (constructor, removal, `FindAdjacent`: only as used here)
- `S/Map/Entity.cs` (`FreeID`)
- `S/Map/Explosion.cs` (`Explode` → `RangedStructureDamage`, cover check: hooks)
- `S/Map/SubmarineBody.cs` (sub body fixtures, `ApplyImpact`, level-wall touch damage,
  depth damage, character entry check: hooks)
- `S/Map/Submarine.cs` (`GodMode`, outpost indestructibility, crush depth, `PickBody`
  disabled-wall filter: hooks)
- `S/Characters/Attack.cs` (`StructureDamage`, `DamageRange`, `GetStructureDamage`,
  `DoDamage`, wall-damage flags), `S/Characters/Limb.cs` (attack execution),
  `S/Items/Components/Holdable/MeleeWeapon.cs`, `S/Items/Components/Projectile.cs`
  (hit handling), `S/Items/Components/Holdable/RepairTool.cs` (`FixBody`) — hooks
- `S/GameSession/GameModes/CampaignMode.cs` (hull repair purchase, repair cost),
  `S/Map/LinkedSubmarine.cs` (lost shuttle repair), `S/Networking/RespawnManager.cs`
  (respawn shuttle repair), `S/DebugConsole.cs` (`fixwalls`), `S/Map/Levels/Level.cs`
  (`DamageBeaconStationWalls`), `S/Events/EventActions/DamageBeaconStationAction.cs`,
  `C/GameSession/GameModes/Tutorials/Tutorial.cs` — hooks
- `S/Characters/AI/EnemyAIController.cs`, `S/Characters/AI/LatchOntoAI.cs`,
  `S/Items/Components/ElectricalDischarger.cs` (readers of section state only)
- `S/Networking/Primitives/Message/Message.cs`, `Libraries/Lidgren.Network/NetBuffer.Read.cs`
  (ranged float encoding)
- `V/Networking/NetEntityEvent/ServerEntityEventManager.cs`,
  `S/Networking/NetEntityEvent/NetEntityEvent.cs` (unique events for mid-round joiners)
- `S/Physics/Physics.cs` (collision categories, default item mask), `S/Items/Item.cs`
  (item body mask, item collision handler, `Use`), `S/Characters/Character.cs` (held item
  use per update), `C/Screens/SubEditorScreen.cs` (test mode selects the game screen),
  `S/Screens/Screen.cs`, `C/Screens/EditorScreen.cs` (editor flag) — readers and hooks
- `L/Utils/MathUtils.cs` (`NearlyEqual`, `InverseLerp`, `WrapAngleTwoPi`,
  `PositiveModulo`, `CircleIntersectsRectangle`, `RotatePoint`, `RotatePointAroundTarget`),
  `X/MathHelper.cs` (`Clamp`, `Lerp`, `WrapAngle`, `ToRadians`, π constants),
  `X/Rectangle.cs` (`Center`, `Intersects`), `X/Point.cs` (integer division)
- Install data: `Content/Map/StructurePrefabs.xml`, `Content/Map/Pirates/PirateStructures.xml`,
  `Content/Map/Thalamus/thalamusstructures.xml`, `Content/Map/Outposts/OutpostStructurePrefabs.xml`,
  `Content/Items/Shipwrecks/StructurePrefabsWrecked.xml`,
  `DLC/Home & Harbor/Content/Structures/StructurePrefabs.xml`,
  `Content/Upgrades/UpgradeModules.xml`, `Content/SkillSettings.xml`,
  `Content/Items/Tools/tools.xml`, `Content/Items/Weapons/explosives.xml`, creature
  ragdolls, and the 301 `.sub` files (measured, §3.4).

## 1. Units, coordinates, arithmetic

- Lengths are display units (pixels at zoom 1); 100 display units = 1 sim unit. **Y points
  up.**
- A rect is `(X, Y, W, H)` with `Y` the **top** edge; bottom = `Y − H`. Structure, section
  and gap rects are in the submarine's **hidden** coordinates (`submarine-format.md` §7.1);
  world = hidden + the submarine's `Position`. A structure without a submarine uses world
  coordinates directly.
- **Structure position** = rect centre as floats: `(X + W/2.0, Y − H/2.0)`.
- **Rect "centre X"** (used in several formulas) is the integer `X + W/2` with integer
  division. The library's integer centre Y is `Y + H/2` (a Y-down convention); no rule here
  uses it.
- All arithmetic is 32-bit float (`f32`) unless marked; "(int)" = integer division of
  integers, or a float-to-int cast that **truncates toward zero**. Products such as
  `bodyWidth × (sectionWidth / rectWidth)` are evaluated in f32 in that order and can land
  just below an integer (§14.4); Abyssal must evaluate them the same way.
- `lerp(a, b, t) = a + (b − a)·t`. `invlerp(a, b, v)` = `(v − a)/(b − a)` clamped to [0, 1]
  (when `b = a`: 1 if `v ≥ b`, else 0). `clamp(v, lo, hi)` applies the upper bound first,
  then the lower, so `hi < lo` yields `lo`.
- "Nearly equal" (`≈`) = the relative test of `hull-water.md` §4.6 with ε = 10⁻⁴ (absolute
  when either side is 0).
- Angles: degrees → radians by multiplying the f32 value (as a double) by π/180 and rounding
  to f32. `wrap(a)` maps to (−π, π]; `wrap2π(a)` = positive modulo 2π using
  `((a mod 2π) + 2π) mod 2π` in f32 (NaN/∞ → 0). π, π/2, π/4, 2π are the f32 roundings of
  the exact values.

### 1.1 Constants

| Name | Value | Meaning |
|---|---|---|
| Section size | 96 px | length of one wall section along the wall |
| Leak threshold | 0.1 | damage ≥ 0.1 × max health → section has a gap |
| Big-gap threshold | 0.7 | damage ratio where the open amount switches curve |
| Small-gap openness | 0.35 | open amount at ratio 0.7 |
| Large-gap openness | 0.75 | open amount at ratio 1.0 (maximum) |
| Gap padding | 10 px | added on every side of a breach gap rect |
| Breach explosion trigger | 0.25 | open amount must jump by more than this |
| Breach explosion range | 500 px | × open amount; also the nearby-gap reduction radius |
| Breach explosion force | 5 | |
| Breach explosion affliction | lacerations 5 | fallback: internal damage 5 |
| Breach explosion camera shake | 25 | range 500 × open |
| Breach explosion stun | clamp(strength, 0.5, 1) | |
| Gap re-orientation rotation band | §6.3 | derived from rotation − 45° |
| Diagonal gap sector | (30°, 60°) | open interval, of body rotation mod 90° |
| Rotated-gap threshold | 0.01 rad | `|body rotation|` above this → rotated gap placement |
| Default max health | 100 | property default when the attribute is absent |
| Prefab health default | 100 | `health` attribute default; never below `minhealth` |
| Prefab min health default | 0 | |
| Network precision | 8 bits | damage ratio per section, truncated |
| Repair neighbour length | < 28.8 px | 0.3 × section size (§4.5) |
| Wall AI target sight | 1000 → 4000 | lerp by sub speed / 10 (§9) |
| Limb impact sound | impact > 10 | impact = closing speed × mass × 0.1; limbs < 100 mass ignored |
| Client damage particles | 0 → 25 | over 0 → 100 damage (§12) |

All "Matches original behaviour" constants; Abyssal reproduces them exactly. Caller
constants (impacts, depth damage, campaign, repair tools) are in §4.

## 2. Which structures take damage

- The **wall list** holds every structure whose prefab has `body="true"` (also when the
  instance disables collision), in creation order. Damage passes over it in that order.
- A structure **has a body** when the prefab has `body`, the instance's `DisableCollision`
  is false and the structure is not disabled (`IsDisabled`). Only structures with a body
  are split into real sections, own physics bodies and take damage. Others have one
  pseudo-section covering the rect (§3.2) and ignore all damage.
- **Platforms** (`platform="true"`) and **stairs** never take damage (stairs have no
  sections; platforms are rejected by every damage entry point).
- **Indestructible** (`Indestructible`, saved per instance): if the attribute is absent in
  the file, the prefab element's `indestructible` attribute (default false) is used. The
  two `AddDamage` forms ignore indestructible walls; `SetDamage` itself does **not** stop
  them in any vanilla call path (§5 step 1), so repairs by `SetDamage`, load-time gaps and
  network updates still apply to indestructible walls.
- **God mode** of the wall's submarine (debug command, tutorials, character editor)
  blocks the attack form of `AddDamage` and every `SetDamage` (so also repairs).
- **Outposts** (when an outpost submarine finishes loading, after the entities' map-loaded
  steps): the outpost is "indestructible" when the game is multiplayer **and** the server
  setting `DestructibleOutposts` is off **and** the outpost is not the player team's own
  outpost **and** no active mission forces destructible outposts **and** the outpost
  generation parameters do not say "always destructible". Then every structure of the
  outpost (and its docked subs) whose prefab has `IndestructibleInOutposts` (default
  **true**) becomes Indestructible. In single player outposts are therefore **not** made
  indestructible by this rule (only by saved/prefab flags). A player-team outpost resets
  the flag of such structures to the prefab element's `indestructible` value (old-save
  fix). Vanilla: only the four ice walls set `indestructibleinoutposts="false"`.
- **Tutorials** (client): the tutorial sets its main submarine to god mode and makes walls
  indestructible.
- Install survey (301 `.sub` files under `Content/` and `DLC/`, every `<Structure>` element
  including those embedded in `<LinkedSubmarine>`, prefabs from every structure prefab
  file): 11 407 instances of body prefabs that are not platforms, of which 93 have
  `DisableCollision="True"`, leaving **11 314 body walls**. 1 068 are saved
  `Indestructible="True"` (by submarine type: 886 outpost modules, 176 outposts, 4 beacon
  stations, 1 wreck, 1 player sub). No prefab sets `indestructible="true"`.

## 3. Wall sections

### 3.1 Orientation

As `map-entity-prefabs.md` §3.5, decided **once** when the structure is constructed:
prefab `ishorizontal` if present; else horizontal if only `resizehorizontal`, vertical if
only `resizevertical`; else horizontal iff body width > body height (equal → vertical).
Body width = prefab `bodywidth × scale` if `bodywidth > 0`, else the rect width (likewise
height); both are therefore always > 0 and the last rule always decides. At that moment
`scale` is the **prefab's** scale: the base entity constructor assigns the prefab scale
before the orientation is decided, and the instance `Scale` attribute is applied later,
when the saved properties are read, without re-deciding the orientation (confirmed in the
source). The rect is the instance rect from the file. Rotation and flips never change the
orientation.

### 3.2 Splitting into sections

For a structure with a body (rebuilt whenever the rect, scale, rotation or flips change, at
construction and at load):

- Count: horizontal → `ceil(W / 96)` computed as `(W + 95) / 96` (int); vertical → the same
  with `H`. Each section spans the full other dimension.
- Unflipped: section `k` starts at `X + 96k` (horizontal) or has top `Y − 96k` (vertical);
  the last one is clipped to the rect, so only the last section can be shorter.
- Flipped on the split axis (horizontal + `flippedx`, vertical + `flippedy`): sections are
  laid out from the opposite end and indexed in reverse, so section 0 is still the
  left/top one and the **shortened** section is section 0 (`map-entity-prefabs.md` §3.5).
  Flips on the other axis do not change the layout.
- Re-splitting keeps each section's damage **by index** only if the section count did not
  change; otherwise all damage is lost (editor resize). Gaps are not touched by
  re-splitting (§13 item 9).
- Structures without a body (and stairs) have exactly one section equal to the rect.

Install survey (11 314 body walls, §2): 7 162 horizontal, 4 152 vertical; 2 761 have
1 section, 2 859 have 2, 2 280 have 3, the rest more; the longest is a 59 072-px
`endruinwallheavyhorizontal` with 616 sections (§11). 983 walls have a full-length last
section; the most common last-section lengths are 48, 89, 64, 32, 80, 16.

### 3.3 Section state

| Field | Initial | Notes |
|---|---|---|
| rect | §3.2 | hidden coordinates; moves with the structure (integer move) |
| damage | 0 | `0 ≤ damage ≤ max health` after any `SetDamage`; load assigns raw (§10.1) |
| gap | none | the breach gap of this section (§6) |
| no physics body | false | recomputed by every body rebuild (§7.2); such a section ignores `SetDamage` |
| ordered to be ignored | false | AI "ignore" order for this leak; saved (§10.2) |

Derived per section (queries other systems use):

- **leaking** ⇔ `damage ≥ maxHealth × 0.1` (f32 product); "leaking from outside" = leaking
  and the gap links exactly one hull (room-to-outside).
- **hole** ("body disabled") ⇔ `damage ≥ maxHealth`. Out-of-range indices: not leaking, no
  hole, damage 0, length 0.
- **all holes** ⇔ every section is a hole (used by character entry, §7.3).
- **length** = section width (horizontal) or height (vertical).
- **has damage** (structure) = any section damage > 0; refreshed only by `SetDamage`
  (drawing reads it, `world-rendering.md` §8.1).

### 3.4 Health

- **Max health** (`MaxHealth`, saved per instance). The constructor first sets it to the
  prefab `health`, but loading then resets every serializable property to its declared
  default (100) and applies the file's attributes (`submarine-format.md` §2.4), so a
  `<Structure>` without a `MaxHealth` attribute ends up with **100**, not the prefab
  health. Vanilla files always save it: every one of the 11 407 body-prefab instances in
  the install (§2) has `MaxHealth`, and 4 254 of them differ from their prefab's `health`
  (e.g. `ff_x_wall`, prefab 75, saved as 1000 in 1 437 walls). The saved value wins.
- Upgrades (`increasewallhealth`: `maxhealth="+20%"` per level, max level 6 in vanilla)
  change max health through the upgrade system (later spec). Adding an upgrade rebuilds the
  bodies (§7.2) but does **not** rescale existing section damage.
- **Prefab health**: attribute `health`, default 100, raised to `minhealth` if lower.
- **Min health** (prefab `minhealth`, default 0): damage is capped at
  `maxHealth − minHealth`. A wall with min health > 0 can never reach a hole. Vanilla: only
  `icewall` / `icewall90` (`health 350`, `minhealth 200`, so damage ≤ 150, ratio ≤ 0.43).
- Vanilla prefab `health` values (install, 322 body prefabs that are not platforms):
  100 (121 prefabs, including those without the attribute: small shells, windows, outpost
  walls), 200 (103: exterior shells, bumpers, heavy walls, pirate hulls), 400 (28: sub
  fronts), 50 (20: glass, thalamus walls), 5000 (16), 75 (15: interior `ff_*` / `inwall*` /
  `y_wallwpipes`), 10000 (4), 55 (3: `leftwall`, `rightwall`, `topwall`), 1 000 000, 7000
  (ruin walls), 600, 300 (weakened ruin walls), 350, 125 (ice walls), 2 each. Saved
  `MaxHealth` values seen: 1000 (2 783 instances), 100 (1 928), 75 (1 365), 10000 (1 323),
  200 (1 309), 5000 (1 309), 800, 300, 400, 50, 55, 1 000 000 (65), 7000, 600, …

### 3.5 Lookups other rules use

- **Body width / height**: prefab `bodywidth × scale` / `bodyheight × scale` when > 0,
  else the rect width / height. Hence both are always > 0 for a valid rect.
- **Body rotation** (radians): prefab `bodyrotation` (degrees → radians) + the structure's
  rotation; then for a horizontal wall `flippedx` maps `r → −π − r` and `flippedy` maps
  `r → −r`; for a vertical wall `flippedx` maps `r → −r` and `flippedy` maps `r → −π − r`;
  finally `wrap`. So an unrotated horizontal wall flipped in X (or vertical flipped in Y)
  has body rotation **π**, and counts as rotated in every "rotation ≈ 0" test below.
  Flips (at load or at runtime) only toggle the flip flags; they never change the stored
  instance rotation. The physics body angle is `−bodyRotation` (§7.2), so with `B` = prefab
  body rotation and `R` = instance rotation: unflipped or flipped on both axes the angle is
  ≡ `−(B + R)`, flipped on exactly one axis it is ≡ `B + R` (mod π, a rectangle is
  symmetric under π) — the whole rotation is mirrored, not only `B`.
- **Body offset**: prefab `bodyoffset`, rotated by `−rotation` when the structure rotation
  ≠ 0 (rotation by angle `a`: `x' = cos a·x − sin a·y`, `y' = sin a·x + cos a·y`, computed in
  double, stored f32), then X negated if `flippedx`, Y negated if `flippedy`. Formulas
  multiply it by `scale`.
- **Direction unit**: angle = `−bodyRotation` (horizontal) or `−π/2 − bodyRotation`
  (vertical), plus π when horizontal and flipped in X or vertical and flipped in Y;
  unit vector `(cos, sin)`. Points from section 0 toward the last section (left→right,
  top→bottom for unrotated walls).
- **Section position** (centre): if body rotation ≈ 0, the section rect centre
  `(X + W/2.0, Y − H/2.0)`; otherwise structure position + direction unit × `d`, where
  `d = (sectionCentreX − rectCentreX) / rectW × bodyWidth` (horizontal, integer centres)
  or `d = −((secY − secH/2) − (rectY − rectH/2)) / rectH × bodyHeight` (vertical, (int)
  halves). World = + submarine position.
- **Find section index** of a point (local, or world minus the submarine position): if
  section 0 is shorter than 96 along the wall, first shift the point by
  `(96 − section0Length)` along the direction unit; `index = floor(dot(dir, p − start) / 96)`
  where `start` = structure position − dir × (rect length along the wall)/2. Out of range →
  −1, or clamped to `[0, count − 1]` when the caller asks for clamping.

## 4. Damage entry points

### 4.1 Per-section form: `AddDamage(section, amount, attacker?, emitParticles = true, createWallDamageProjectiles = false)`

1. Return if the structure has no body, is a platform, or is Indestructible.
2. Return if the section index is out of range.
3. If the game is single player or this machine is the server: run `SetDamage(section,
   currentDamage + amount, attacker, createWallDamageProjectiles = flag)` with the other
   flags at their defaults (§5). Multiplayer clients never change damage here.
4. Client: if `amount > 0` and `emitParticles`, emit damage particles (§12).

Negative amounts repair. The god-mode check happens inside `SetDamage`.

### 4.2 Attack form: `AddDamage(attacker?, worldPosition, attack, impulseDirection, deltaTime, playSound)`

Used by everything that resolves an `Attack` against a structure (`Attack.DoDamage`).

1. Return "0 damage" if the submarine is in god mode, the structure has no body, is a
   platform, or is Indestructible.
2. Transform the point: subtract the submarine position; if body rotation ≉ 0, rotate the
   point around the rect centre `(X + W/2.0, Y − H/2.0)` by `bodyRotation` (plus π when
   horizontal + flipped X or vertical + flipped Y), using the rotation of §3.5 in double.
3. For each section in index order: if a **circle** of radius `attack.DamageRange` at the
   point intersects the section rect (box test with integer half sizes, edges inclusive:
   reject if the centre distance on an axis exceeds half size + radius; accept if within
   the half size on either axis; else corner distance ≤ radius), apply
   `attack structure damage` to that section through §4.1 (attacker,
   `createWallDamageProjectiles` = the attack's flag). Every intersecting section gets the
   **full** amount (no falloff). Client: a `dustcloud` particle at the section position
   (local coordinates, as the original passes them) if the attack emits structure damage
   particles.
4. Client: if `playSound` and the last applied amount > 0, play the prefab's
   `damagesound`, or the attack's structure sound type if that is empty, scaled by the
   amount, at the hit point.
5. If the structure has a submarine, damage > 0 and an attacker exists: every character
   runs its "after submarine attacked" talent checks.
6. Result: the amount of the **last** intersecting section (not the sum), 0 if none.

**Attack structure damage** = the attack's `structuredamage` × its damage multiplier, and
× `deltaTime` if the attack's `duration` ≠ 0. Every vanilla caller passes `deltaTime = 1`,
so it is the plain multiplied value. `DamageRange` = `damagerange` × range multiplier.

### 4.3 Direct form: `SetDamage(section, damage, attacker?, createNetworkEvent = true, isNetworkEvent = true, createExplosionEffect = true, createWallDamageProjectiles = false)`

Sets the absolute damage; rules in §5. Called by §4.1, at load (§10.3), by network reads
(§11), and by campaign/shuttle repairs (§4.5).

### 4.4 Ranged structure damage (explosions and impacts)

`RangedStructureDamage(worldPos, range, damage, levelWallDamage, attacker?, ignoredSubs?,
emitParticles = true, createProjectiles = false, distanceFalloff = true)`:

- For each wall in wall-list order, skipping walls of ignored submarines: if it has a body,
  is not a platform and its position (world) is closer than **3 × range** to `worldPos`:
  for each section, `factor = 1 − distance(section world position, worldPos) / range`
  (or 1 without falloff); skip if `factor ≤ 0`; else §4.1 with `damage × factor` (attacker,
  emit flag, projectile flag). Indestructible walls reject the damage in §4.1 but are still
  counted in the returned per-structure totals (used only for sounds).
- Level walls and level objects (only when `levelWallDamage` ≉ 0 and a level is loaded;
  level spec): level objects whose prefab takes level wall damage get `levelWallDamage ×
  (1 − distance/range)` (always with falloff, skipped when ≤ 0); each destructible level
  wall gets the **full** `levelWallDamage` (no falloff) once if the point lies inside one
  of its cells or within `range` of any cell edge.
- Every `f32` step as written: `factor = 1 − (distance / range)` with the `f32` distance,
  then `damage × factor` (worked examples §14.5, §14.7).

### 4.5 Callers (hooks)

| Caller | When | What it passes |
|---|---|---|
| Explosion (`Explosion.Explode`) | effective range ≥ 0.1 and structure or level-wall damage ≉ 0 | §4.4 with range = the **effective** range (attack `range` × (1 + `ExplosionRadius` quality of the source item and of its launcher) × (1 + attacker stat `ExplosionRadiusMultiplier`)), damage = `structuredamage` × the explosion's damage multiplier (reset to 1, then × (1 + `ExplosionDamage` quality of item and launcher) × (1 + attacker stat `ExplosionDamageMultiplier`)), the same for `levelwalldamage`, dt 1 (`attacks-and-explosions.md` §9.2); the explosion's attacker, ignored subs, particle/projectile flags and distance falloff. Vanilla UEX: range 500, `structuredamage 150` (quality 3: ≈ 650 and ≈ 195; exact `f32` depends on the quality modifier, `attacks-and-explosions.md` §9.2) |
| Monster attack (limb) | attack hits a structure | §4.2 via the attack, point = limb world position, `deltaTime 1`, sound throttled by the limb. Vanilla: crawler 35 (range 50), hammerhead 90 (range 150) |
| Melee weapon | swing hits a structure body | §4.2, point = weapon world position, `deltaTime 1`, multiplier set by the weapon |
| Projectile | hits a body whose owner is a structure | §4.2, point = projectile world position, `deltaTime 1`. Hitting the submarine's outer body only moves the projectile into the sub's frame; it then hits the interior wall bodies |
| Submarine impact | `ApplyImpact(impact, direction, pos, applyDamage)`, impact ≥ 3 | §4.4 at the impact point, range `impact × 50`, damage = `impact × 3` if `applyDamage` else 0 (same for level walls). The **unclamped** impact is used (only the knockback impulse is capped). Only limb impacts pass `applyDamage = false` (the limb's own impact and its pinned-against-the-level impacts, `physics.md` §6.7.6); level and sub–sub impacts pass `true`. One full pass **per call**: a level or sub impact calls `ApplyImpact` on the sub and on each docked sub with the same point, so the walls there are damaged k + 1 times (`physics.md` §6.8.1). Impact formulas in `physics.md` §6.3, §6.8.1 (level wall: closing speed ≥ 3 m/s, then × 3). Example §14.7 |
| Destructible level wall touched | level impact (after the 10 s rule and the ≥ 3 threshold) whose touched cell is destructible and whose extra wall has damage on touch > 0 (vanilla: spires, 50) | §4.4 at the impact point, range 500, damage = the wall's damage-on-touch, no level damage, no attacker; once per impact (not per docked sub); its own `StructureSlash` sound (`physics.md` §6.8.1 step 6, §6.8.7) |
| Depth damage | submarine body update (`game-loop.md` §5.1; exact: `physics.md` §6.8.5), not in test mode, needs a level, sub at cosmetic damage depth (timers frozen otherwise); damage timer starts at **10** s, then every U(5, 10) s (unsynced, redrawn after the wall pass); the pass runs only when there is no session or the round time is > 60 s — while gated the timer is not reset, so the pass runs at the first update after 60 s. The pressure sound has its own timer (also starting at 10) and is not gated | per wall of the sub (wall-list order: every structure whose prefab has a body, also indestructible or collision-disabled ones): `ratio = clamp((depth − wallCrushDepth)/500, 0, 1)` in real-world metres; one unsynced draw per wall, skipped if `rand(0,1) > lerp(0.1, 1, ratio)`; if past crush depth (> 0): §4.4 at the wall's world position, range 100, damage `lerp(50, 500, ratio)`, no level damage, no attacker, then a `StructureBlunt` U(0, 100) sound; every wall that passed the draw (also with past ≤ 0) shakes the camera `lerp(10, 50, ratio)`. With range 100 and falloff only sections whose centre is < 100 px from the **wall's centre** are hit (any wall, also of other subs, near that point); the ends of long walls never take depth damage. Example §14.8. Depth formulas: submarine/level spec |
| Level trigger with an attack | trigger fires | §4.4 at the trigger point, range = attack damage range, damage = attack structure damage |
| Repair tool (welder, plasma cutter, alien tools) | every use call that hits a structure section (not platforms, filtered by the tool's fixable/non-fixable lists) | §4.1 with `−fixAmount × degreeOfSuccess` (attacker = user), where `fixAmount` = tool `structurefixamount` × ammo multiplier × (1 + user stat) × (1 + quality modifier) (repair or damage stats chosen by the sign). Section from the picked point (local, not clamped; −1 → no effect). Then also each neighbour `section ± 1` with the same amount but **no attacker** when: the neighbour is section 0 and the target is section 1, or the neighbour is the last and the target is the second-to-last, or the neighbour's length is in (0, 28.8). Not multiplied by the tick length: vanilla welder `2.0`, plasma cutter `−0.5` per call. A held tool is used once per character update, i.e. once per tick while the use input is held (no cooldown); a call is skipped when its skill roll fails (`rand(0, 0.5) > degreeOfSuccess`), the environment is wrong (air/water), or the required contained item (fuel tank) is missing. So a welder at degree of success 1 repairs 120 per second at 60 ticks/s. Talent "repaired outside leak" when the section stops leaking from outside |
| Campaign hull repair (bought) | round start in campaign | `SetDamage(i, 0, no network event, no explosion)` for every section of every wall of player submarines that are the main sub or docked to it |
| Lost shuttle repair (bought) | linked shuttle load in campaign | `SetDamage(i, 0, no network event, no explosion)` for its walls |
| Respawn shuttle | respawn reset | §4.1 with −100 000 for every section (indestructible walls skipped by §4.1) |
| Debug `fixwalls` / `fixhulls` | console | §4.1 with −100 000 for every section of every wall |
| Beacon station event | event action with a probability | per wall of the beacon station (unless the station disallows damaged walls): with that probability (unsynced) pick section `rand int [0, count − 1)` (section 0 for a 1-section wall) and §4.1 with `rand(0.2, 1.0) × maxHealth` (unsynced) |
| Network | client receives a structure event | §11 |

Readers only (no writes): enemy AI wall targeting (reads section damage), latching AI
(section index), electrical discharger arcs (section positions), explosion cover (§7.3),
submarine ray casts that skip holes (§7.3), campaign repair cost (§8).

## 5. The `SetDamage` rule

Inputs: section index `i`, new damage `D`, optional attacker, the four flags of §4.3.
Steps in order (no step reorders):

1. Return if the submarine is in god mode, or if the wall is Indestructible **and**
   `isNetworkEvent` is false (never in vanilla: every caller leaves it true).
2. Return if the structure has no body.
3. Return if `D` is NaN or infinite.
4. `D = clamp(D, 0, maxHealth − minHealth)`.
5. Return if section `i` has "no physics body" (§7.2). (An out-of-range `i` is never
   passed by vanilla callers.)
6. **Server only**: if `createNetworkEvent` and `D` differs from the stored damage, queue a
   structure network event (§11). Also note whether any **other** section is leaking (for
   the log lines below).
7. **Gap rule**:
   - If `D < maxHealth × 0.1`: if the section has a gap — server log "Inner/Outer wall
     repaired by <attacker>" when no other section leaks and an attacker exists ("Inner" if
     the gap is room-to-room) — set the gap's open amount to 0 (this marks overlapping gaps
     dirty, `hull-water.md` §4.6), remove the gap (§6.5) and clear the reference.
   - Else, **unless the current screen is an editor** (sub editor, …): remember the gap's
     current open amount (0 if none); if the section has no gap, create one (§6.1–6.4; server
     log "Inner/Outer wall breached by <attacker>" when no other section leaks and an
     attacker exists); set the gap's open amount from `D` (§6.6); if the open amount rose by
     more than 0.25 over the remembered value, `createExplosionEffect` is set and the gap is
     **not** room-to-room, run the breach effect (§6.7).
8. `diff = D − storedDamage`; remember whether the section was a hole; store
   `clamp(D, 0, maxHealth)`; refresh "has damage" (§3.3).
9. If `diff ≠ 0`: notify every mission of the session (structure damaged: wall, diff,
   attacker); raise the structure's health-changed event; if an attacker exists: human AI
   reaction to structure damage, server karma hook, and — unless this is a multiplayer
   client — when `diff < 0` the attacker gains mechanical skill `−diff × 0.1`
   (`SkillIncreasePerRepairedStructureDamage`, install `SkillSettings.xml`).
10. If the hole state changed (was a hole ≠ is a hole): rebuild the bodies (§7.2).

Consequences:
- A section has a gap **iff** `damage ≥ 0.1 × maxHealth`, except in editors (no gaps) and
  on clients that have not received the state yet.
- The gap rule runs on every call, even when `D` equals the stored damage (load, §10.3).
- Order within a call: gap first, then stored damage, then body rebuild. The gap is linked
  (`hull-water.md` §4.3) before the wall body changes.

## 6. Breach gaps

### 6.1 Creation condition

A gap is created in step 7 of §5 when the section has none, `D ≥ 0.1 × maxHealth` and the
screen is not an editor. There is at most one gap per section.

### 6.2 Base rect (before rotation)

Start from the section rect `(sx, sy, sw, sh)`. Let `R = (rx, ry, rw, rh)` be the structure
rect, `BW`/`BH` the body width/height (§3.5, always > 0), `O = (ox, oy)` the body offset
(§3.5) and `s` the scale.

- **Horizontal wall**:
  - `d = (centreX(section) − centreX(R)) / rw × BW` (integer centres, f32 division);
    negated if flipped in X.
  - width = `(int)(BW × (sw / rw))` (f32, truncated); X stays `sx`.
  - Y = `(sy − sh/2) + (int)(BH/2 + oy × s)` ((int) half; the float sum truncated);
    height = `(int)BH`.
- **Vertical wall**:
  - `d = ((sy − sh/2) − (ry − rh/2)) / rh × BH` ((int) halves); negated if flipped in Y.
  - X = `centreX(section) + (int)(−BW/2 + ox × s)`; width = `(int)BW`.
  - height = `(int)(BH × (sh / rh))`; Y stays `sy`.

So the gap covers the wall's **body** (not the sprite) across its thickness, and along the
wall the section's share of the body length — but keeps the section's start, so a body
shorter than the rect does not shift the gap (derived; reproduce).

### 6.3 Rotated placement, padding, re-orientation

1. **Rotated walls** — if `|bodyRotation| > 0.01` (this includes unrotated horizontal walls
   flipped in X and vertical walls flipped in Y, §3.5): centre =
   `structurePosition + (cos φ, sin φ) × d + O × s`, with `φ = −bodyRotation` (horizontal)
   or `π/2 − bodyRotation` (vertical), cos/sin in double; the rect becomes
   `X = (int)(cx − width/2)`, `Y = (int)(cy + height/2)` ((int) halves of the integer
   size, then the float truncated), same width/height. This replaces the X **and** Y of
   §6.2.
2. **Padding**: `X −= 10`, `Y += 10`, `W += 20`, `H += 20`.
3. **Re-orientation by structure rotation**: let `a = wrap2π(rotation − π/4)` (rotation =
   the structure's own rotation in radians, without prefab body rotation or flips); the
   gap is "turned" iff `a mod π < π/2` (f32). The stored rotation is always in (−π, π]:
   assigning the `Rotation` attribute (degrees) converts it to radians (f32 degrees
   widened to double, × π/180, cast to f32) and wraps it with `WrapAngle` (f32 `%` by 2π,
   then ± 2π). Flips never change it (§3.5). `wrap2π(x)` is `((x % 2π) + 2π) % 2π` in f32;
   π, π/2, π/4 and 2π are the f32 casts of the double constants. In exact maths "turned"
   is rotation ∈ [45°, 135°) ∪ [−135°, −45°); in f32 the boundaries come out as follows,
   for the **attribute value** in the file: 45° turned, 135° not, −45° **turned**,
   −135° turned, 225° **not** (it wraps to a different f32 value than −135°), 315° turned
   (wraps to the −45° case), 90° and −90° turned, 0° and 180° not. Abyssal must convert,
   wrap and test in f32 exactly as described; testing an unwrapped 315° gives "not turned",
   which is wrong. No install wall has a rotation outside (−180°, 180°]; 133 are at 45°,
   76 at −45°, none at ±135°. A turned gap swaps width and height around its centre: with integer
   halves `w2 = W/2`, `h2 = H/2`, the new rect is
   `(X + w2 − h2, Y − h2 + w2, H, W)`.
4. **Orientation**: horizontal gap (flow left/right, `hull-water.md` §4.2) = the wall is
   horizontal if turned, else the wall is vertical. A horizontal wall's gap is therefore
   vertical (water passes up/down) unless the wall is turned ~90°.
5. **Diagonal**: only if body rotation ≉ 0: `sector = wrap2π(bodyRotation) mod π/2`; the
   gap is diagonal iff `π/6 < sector < π/3`. A diagonal gap's orientation is overridden:
   horizontal iff `(Y − H/2) < structurePosition.Y` (final rect, (int) half), inverted if
   flipped in Y (gaps on the lower half of a sloped wall flow sideways, upper half
   vertically). Diagonal only affects character passage tests (§7.3) and drawing; water uses
   the horizontal flag (`hull-water.md` §4.1).

### 6.4 Identity, linking and lifetime

- The gap is constructed with that rect, orientation, diagonal flag and the wall's
  submarine; open = 1.0 initially. Construction links it immediately
  (`hull-water.md` §4.3, one or two hulls or none), appends it to the global gap list and
  entity list, and creates its disabled outside collider (`hull-water.md` §5.2).
- It takes an entity id like any new entity and **frees it at once** (`submarine-format.md`
  §4.4): breach gaps are never looked up by id, never sent over the network and do not
  consume ids. It is marked **not saved** and remembers its wall ("connected wall").
- Creating a breach gap does **not** trigger the global re-link of other gaps
  (`hull-water.md` §4.4). It is re-linked later only by global re-links (hull changes,
  flips, end of loading when created at load).
- The gap's flow, throttling, overlap reduction with door gaps and the shuffled update are
  those of every gap (`hull-water.md` §4.7, §5). A breach gap usually overlaps nothing; a
  breach in a wall next to a door can overlap the door gap.

### 6.5 Removal (repair below the leak threshold)

Open amount set to 0 first, then the gap is removed: taken out of the gap and entity lists,
out of **every** hull's connected-gap list, and its outside collider destroyed. Other gaps
are not re-linked. The structure's own removal (and its lightweight "shallow" removal)
also removes all its section gaps.

### 6.6 Open amount from damage

`ratio = D / maxHealth` (0 if `maxHealth ≤ 0`), with `D` the clamped value of §5 step 4:

| ratio | open |
|---|---|
| ≤ 0.1 | 0 |
| (0.1, 0.7] | `lerp(0, 0.35, invlerp(0.1, 0.7, ratio))` |
| > 0.7 | `lerp(0.35, 0.75, invlerp(0.7, 1.0, ratio))` |

The comparisons are strict (`ratio > 0.7`, `ratio > 0.1`). Maximum 0.75 at a hole. A gap
created at exactly `D = 0.1 × maxHealth` exists with open 0. The value goes through the
gap's open setter (`hull-water.md` §4.6: opened timer restarts only when the value grows
past the current one; the initial 1.0 means the first assignment never restarts it).

### 6.7 Breach effect (hook)

Runs when §5 step 7 says so (open jumped by > 0.25, not room-to-room, effect allowed):

1. `strength = open`. If the gap has a first linked hull: for each other gap in that hull's
   connected-gap list that is not this gap, not room-to-room and has open ≥ 0.25:
   `strength −= max(0, 500 − distance(world positions)) / 500`; if `strength ≤ 0`, stop the
   whole effect (no explosion, no projectiles, no client effects).
2. Explosion at the gap's world position (explosion spec): range = camera-shake range =
   `500 × open`, force 5, no damage, no structure or item damage, affliction lacerations
   strength 5 (internal damage 5 if lacerations is not defined; the original also sets
   a damage multiplier `strength`, but exploding resets it to 1, so the strength only
   decides whether the blast happens and how long it stuns), stun `clamp(strength, 0.5, 1)`, camera shake 25, only inside, no distance
   falloff, cover is considered except **this wall** (ignored cover), plays damage
   sounds, no particles, an attacker controlled by enemy AI is ignored as a target, the
   attacker is credited. Because structure damage is 0, the explosion does not damage
   walls itself.
3. If the attacker's attack set "create wall damage projectiles" and the gap has a linked
   hull: queue a spawn of item `walldamageprojectile` at the gap's world position, rotated
   toward the hull (horizontal gap: angle π if the hull's world X is less than the gap's,
   else 0; vertical gap: −π/2 if the hull is lower, else π/2), and fire it on spawn.
4. Client: sound `Ricochet` at the gap; Steam timeline "hull breached" marker; 51 pairs of
   particles (`shrapnel` at speed rand(100, 3000), `whitespark` at rand(1000, 3000)) at
   random points of the gap's world rect, emitted along the gap's normal toward the first
   hull with ±0.2 random spread per axis (unsynced), stopping early if the particle pool is
   full.

The explosion object is shared by all walls and reconfigured on each use (only matters for
debugging; Abyssal may build a fresh one).

## 7. Holes (full damage)

### 7.1 Condition

A section is a hole iff its stored damage ≥ max health. Possible only when min health ≤ 0.
Becoming or ceasing to be a hole rebuilds all bodies of the wall (§5 step 10).

### 7.2 Body rebuild

Bodies live in the submarine's hidden space (`physics.md` §3.4, §6.5). A rebuild:

1. Destroys every body of the wall and (client) its convex hulls.
2. Walks the sections in index order, collecting runs of non-hole sections. A hole closes the
   current run (if any) and emits a body for it; the run after the last hole is emitted at
   the end. The run's **merged rect** is: X = smallest section X, Y = largest section top,
   length = sum of the run's lengths, thickness = the first section's.
3. Each run body (category Wall, or Platform for platforms; static; density 1.5; friction
   0.5; wall collision handler; owner = the structure; created without searching for new
   contacts):
   - horizontal: `d = (centreX(run) − centreX(R)) / rw × BW`, negated if flipped in X;
     width = `max(round(BW × (runW / rw)), 1)` (round half to even, on the f32 product),
     height = `(int)BH`;
   - vertical: `d = ((runY − runH/2) − (ry − rh/2)) / rh × BH`, negated if flipped in Y;
     width = `(int)BW`; height = `max(round(BH × (runH / rh)), 1)`;
   - position: if body rotation ≈ 0: structure position + `d` along +X (horizontal) or +Y
     (vertical) + `O × s`, rotation unchanged (0); else structure position + `O × s` +
     `(cos φ, sin φ) × d` (φ as §6.3) with rotation `−bodyRotation`. Bodies are positioned
     ignoring contacts.
   - client, if the wall casts shadows: convex hull(s) for the body rect
     (`world-rendering.md` §4.7).
4. If there was at least one hole, or no run body exists: one more body covering the whole
   structure rect, built the same way (no convex hull), with category **RepairableWall**
   (`physics.md` §2.1). It is not a sensor fixture; its purpose is to let repair tools hit
   the wall across holes.
5. For every section: "no physics body" = it intersects none of the wall's bodies, where a
   body's rect is the axis-aligned box of its unrotated size around its position (display
   units, corner truncated to integers) and the section rect is taken bottom-up; overlap is
   strict (touching edges do not count). With a RepairableWall body present this is false
   for every section it covers. Without holes, sections outside the single body (prefabs
   whose body is shorter than the rect, e.g. offset shell pieces) are "no physics body"
   and silently ignore all damage (§5 step 5; confirmed in the source: the skip comes right
   after the clamp, before any event, gap or hook).

An undamaged wall is one run covering every section, so its only body is built by the same
rules: length along the wall `max(round(BW), 1)` (half to even), thickness `(int)` of the
body size, angle `−bodyRotation` (§3.5). This is the interior body of `physics.md` §3.4;
it is not the exact float body size.

The rebuild also runs at construction, when rect/scale/rotation/flips change, when an
upgrade is added, when a disabled wall is re-enabled for the first time, and at load if the
file had any section damage (§10.1). Rebuilding changes body creation order (`physics.md`
§3.4).

### 7.3 What holes change for other systems (hooks)

- **Characters** collide only with Wall/Level categories (`physics.md` §2.3), so they pass
  through a hole; they do not collide with the RepairableWall body.
- **Items** collide with RepairableWall by default, so a damaged wall's full-rect body
  blocks items even over holes (confirmed in the source: the default item mask includes
  RepairableWall, the body keeps the default "collide with everything" mask, and neither
  the wall's nor the item's collision handler rejects the contact).
- **Projectiles** (masks Character/Wall/Level/ItemBlocking) fly through holes.
- **Submarine ray casts** that ask to ignore disabled walls skip a wall fixture when the hit
  point's section is a hole.
- **Explosion cover**: between an explosion and a target, a wall body reduces damage ×0.01
  if the section (found by the explosion position, clamped) is intact, ×0.1 if it is
  leaking, and not at all if it is a hole; walls in the explosion's ignored-cover list are
  skipped.
- **Entering the submarine from outside** (`physics.md` §6.3): a character touching the
  sub body passes in only near a gap (`FindAdjacent`, within 200 px) — but a breach gap
  counts only while its section is a **hole** (found from the gap's local position) — or
  when the touched wall fixture belongs to a wall whose sections are **all** holes.
  Door gaps count whenever open.
- **Repair tools** skip RepairableWall fixtures when they are allowed to repair through
  holes, otherwise they hit them (tool spec).

### 7.4 The submarine body is not changed

The centre of a wall's fixture in it is X + W div 2, Y − H div 2 in whole pixels, plus the body offset
*without* the structure's scale (`physics.md` §3.3); the wall's own body inside the submarine (§7.2)
uses the scaled offset.

The submarine's outer collision body (`physics.md` §3.3) gets one fixture per wall at load
(full body size, density 50) and is **never** updated for damage: holes and gaps do not
change its shape, mass or collisions with the level, other subs or creatures.

### 7.5 Drawing (hooks)

`world-rendering.md` §8.1: walls with a body that are not platforms are drawn per section
through the damage shader with `cutoff = lerp(0, 0.65, damage / maxHealth)`; a wall without
damage ("has damage" false) is drawn in one piece. The editor's debug overlay prints
"Damage: <int percent>%" per damaged section. Convex hulls follow the body runs (§7.2 step 3).

## 8. Side effects summary (hooks)

On a damage change (`diff ≠ 0`, §5 step 9): missions, health-changed listeners, human AI
reaction, server karma (`V/Map/Structure.cs`), mechanical skill gain on repair. On a
breach/repair with an attacker and no other leaking section: server log lines. Campaign hull
repair cost = `min(total damage of the player sub and its docked subs × 0.1, 600)`, as an
integer (truncated).

## 9. Per-tick update

Structures run in `TickSet::Structures` (`game-loop.md` §3 item 2), in list order, and
there they only refresh their **AI target's sight range**: walls get an AI target at
construction when they have a body, the tag `wall`, a submarine that is not a wreck and
`NoAITarget` is false (min sight 1000, max 4000, sound range 0); each tick sight =
`lerp(1000, 4000, |submarine velocity| / 10)` (min sight when there is no submarine).

There is **no** damage over time, regeneration, gap update or body change in the structure
tick. All damage is event-driven (§4); depth damage runs from the submarine body update.

## 10. Loading, round start, saving

### 10.1 Loading (`submarine-format.md` §3.2)

1. Construct the structure (orientation, sections, bodies), apply properties
   (`MaxHealth` default 100, `Indestructible` fallback to the prefab element).
2. For each `section` child (name case-insensitive): `i` (default −1; −1 → skipped;
   out of range → console error "Section damage index out of bounds", skipped); store
   `damage` (default 0) **as is** (no clamp, no validity check) and `OrderedToBeIgnored`.
   Upgrades are applied (they rebuild bodies).
3. Apply `flippedx` / `flippedy` (re-splitting keeps damage by index).
4. If any loaded damage > 0 and the wall is not disabled: rebuild bodies (§7.2), so holes
   exist from the start. No gaps yet; "has damage" is not refreshed yet.

### 10.2 Saving

`<section i="<index>" damage="<float>"/>` for every section whose damage ≠ 0 or that is
ordered to be ignored (then also `OrderedToBeIgnored="true"`); written after `rect`,
flips, before links and properties. Floats use the shortest round-trip form. `MaxHealth`
is saved with the other properties (its current value). Breach gaps are never saved; they
are rebuilt from damage at load (§10.3). Abyssal keeps unknown attributes/children
(`AGENTS.md` §5.1).

### 10.3 Map loaded (start of the round, after a load)

In the map-loaded pass (`submarine-format.md` §6.2; entity map-loaded steps in entity
order, then the global gap re-link), each structure runs `SetDamage(i, storedDamage,
createNetworkEvent = false, createExplosionEffect = false)` for every section in index
order. This clamps the loaded damage, creates the breach gaps (not in editors), sets their
open amounts and refreshes "has damage"; the end-of-load global re-link then re-links them
with all hulls in place. Disabled walls (no body) and "no physics body" sections are
skipped and keep their raw loaded damage. Indestructible walls still get their gaps
(§2). The outpost indestructibility rule (§2) runs after this pass.

In the sub editor no breach gaps are created at load or by damage; they appear when a round
starts. The editor's **test mode** switches to the ordinary game screen, which is not an
editor screen, so damage during a test run creates breach gaps like a normal round.

## 11. Network

- **Server → clients**: a structure entity event carries the full wall state: one byte =
  section count, then for each section the ratio `damage / maxHealth` as an 8-bit ranged
  float over [0, 1]: `code = (uint)(255 × ratio)` (truncated). Events are queued by
  `SetDamage` when the clamped value differs from the stored one and `createNetworkEvent`
  is set (§5 step 6); load-time, campaign and shuttle repairs do not create events.
- **Client read**: read the count; if it differs from the local section count, report an
  analytics error and **throw** (the message read fails; networking spec decides the
  consequence). Otherwise for each section `damage = code / 255 × localMaxHealth` and run
  `SetDamage(i, damage, isNetworkEvent = true)` with all other flags default — so clients
  create and remove gaps, rebuild bodies and play breach effects locally; their
  `createNetworkEvent` has no effect.
- Client-side damage calls (§4.1) never change damage; the server is authoritative.
- **Clients joining mid-round**: besides the normal event list the server keeps one
  "unique" event per entity and payload; a structure event has no payload, so there is one
  unique event per structure that queued any event this round. A mid-round client is sent
  those, written at send time, so it receives the **current** state of every wall that
  changed during the round. Walls that never changed this round send nothing; the client
  has their state from the submarine file it loaded.
- Wire-format byte layout and event ordering: networking spec (parity tests there).

## 12. Client-only effects (hooks)

- **Damage particles** (§4.1 step 4): `dmg = min(newDamage − previousDamage, amount)`;
  count = `lerp(0, 25, invlerp(0, 100, dmg × rand(0.75, 1.25)))`; if count < 1, a 10 %
  chance of 1. For `k = 1 … count`: a random point in the section's world rect (relative to
  its centre, rotated by the body rotation) offset from the section's world position; prefab
  `damageparticle` (default `shrapnel`), velocity `random direction × rand(1, 50)`,
  collisions ignored for 1 s; stop when the pool is full. Unsynced randoms. On multiplayer
  clients the damage has not changed at that point, so `dmg = 0` and only the 10 % single
  particle appears (derived quirk).
- **Impact sound**: wall bodies' collision handler: platforms let characters through when
  they ignore platforms (no contact); a limb contact with mass < 100 or while the character
  ignores impact damage is accepted silently; otherwise (client, not platform, not stairs)
  find the section at the other body's position; if found, `impact = dot(velocity,
  −normal) × mass × 0.1`; if > 10 play `StructureBlunt` scaled by impact at the section's
  world position. The handler always keeps the contact; it never damages.
- **Damage sounds** of §4.2 step 4, breach effects of §6.7 step 4.
- **No durability bar.** Damage through any entry point of §4 (attacks, explosions,
  projectiles, impacts, depth, `SetDamage`, network updates) shows no HUD bar; the only
  wall bar is the repair tool's per-section bar (`repair-tool.md` §9.1,
  `character-hud.md` §10.4 "Walls"), requested by the tool, not by this system. Damage is
  visible only through the damage look (§7.5), particles and sounds above. Debug draw only:
  a yellow `Damage: N%` (N = int(section damage / max health × 100)) at each damaged
  section's position while `debugdraw` is on and the zoom > 0.5.

## 13. Edge cases

1. `maxHealth = 0`: leak threshold 0, so every call with `D ≥ 0` creates a gap with open 0
   (ratio forced to 0); every section is a hole (`0 ≥ 0`). Network ratio NaN (derived;
   never in vanilla).
2. `maxHealth < minHealth`: damage clamps to 0; no gaps.
3. Loaded damage above max health or NaN on a "no physics body" section stays unclamped
   (§10.3). A NaN loaded damage elsewhere is kept (step 3 returns) and draws/sends as NaN
   (derived; not in vanilla).
4. Damage exactly `0.1 × maxHealth`: gap exists, open 0. Clients receiving the truncated
   ratio may compute slightly less and have **no** gap (§14.6).
5. A section whose gap links no hull: an unlinked gap (no flow, `hull-water.md` §4.3);
   still drives drawing/AI; the breach effect still runs (room-to-room is false) but skips
   the strength reduction and projectiles.
6. A breach in an internal wall between two hulls: room-to-room gap, no breach effect, no
   outside water; "leaking from outside" is false (repair talent, AI).
7. Walls with more than 255 sections: the count byte wraps and clients would throw. Only
   seven install walls exceed 255 sections (heavy ruin walls in the end-level outposts, all
   saved Indestructible, so they never change and never send events).
8. Overlapping walls: each wall has its own gaps; two breach gaps at the same spot overlap
   and reduce each other's flow (`hull-water.md` §4.7).
9. Resizing, rotating or flipping a wall re-splits it into **new** section objects: damage
   is copied by index (only if the count is unchanged) but the gap references are **not**.
   Existing breach gaps stay in the world, keep simulating water, are no longer owned by
   the wall (not removed on repair or with the wall), and the next `SetDamage` on that
   section creates a second gap. After an editor resize or rotation they keep their old
   rects. A **submarine flip** mirrors them like every other entity of the sub (a gap is a
   map entity with no flip logic of its own), so the orphan stays at the mirrored breach
   and the second gap is created on top of it. This happens only if a submarine with
   breach gaps is flipped after its map-loaded pass (combat and encounter mission subs,
   ruins, respawn shuttle); no vanilla sub file carries damaged sections that would make
   it happen at load (3 `section` children in the whole install).
10. Repairing a hole by one step: the hole closes as soon as damage < max health (rebuild),
    the gap stays until damage < 10 %.
11. Repair tool neighbour rule: targeting section 1 always repairs section 0 too, and
    targeting the second-to-last section always repairs the last one, whatever their
    lengths. On a 2-section wall either target repairs both; on a 3-section wall targeting
    the middle repairs all three, targeting an end repairs only that end. The "< 28.8 px"
    clause is redundant for walls split by §3.2 (only section 0 or the last section can be
    short, and both are already covered by the index clauses); keep it anyway.
12. Negative damage into an undamaged section: clamped to 0, no change, no event.
13. God mode toggled on: repairs via `SetDamage` are also blocked.
14. `DisableCollision` walls: in the wall list (drawn as walls) but never damaged.

## 14. Worked examples

All values derived by hand from the rules (f32 where it matters).

### 14.1 Horizontal shell wall (Humpback)

`shella0deg` (prefab: `resizehorizontal`, `bodyheight 72`, `bodyoffset 0,-12`, health 200),
instance `rect = -352,-454,1091,96`, scale 1, `MaxHealth 200`, `flippedy`.

- Horizontal; sections `(1091 + 95) / 96 = 12`: section k at `X = -352 + 96k`, the last
  (k = 11) 35 px wide (`-352 + 1056 = 704 … 739`). Body rotation = −0 ≈ 0 (flip Y on a
  horizontal wall negates 0). Body offset = (0, +12) (Y negated by the flip). `BW = 1091`
  (rect), `BH = 72`.
- Leak at damage ≥ 20; open curve switches at 140; hole at 200.
- Hammerhead bite (`structuredamage 90`, range 150) at section 3's centre (−16, −502):
  sections 1–5 intersect the 150-px circle (nearest edges 144, 48, 0, 48, 144 px away; sections
  0 and 6 are 240 px away); each gets the full 90 → ratio 0.45 → open
  `0.35 × (0.35/0.6) = 0.2042`. Jump 0.204 ≤ 0.25: no breach effect.
- Gap of section 3 (rect `-64,-454,96,96`): width `(int)(1091 × (96/1091)) = 96`;
  `Y = (-454 − 48) + (int)(36 + 12) = -454`; height 72 → `(-64, -454, 96, 72)`; not rotated;
  padded → **`(-74, -444, 116, 92)`**; rotation 0 → not turned → wall horizontal →
  **vertical gap** (water flows up/down).
- Second bite: 180 → ratio 0.9 → open `0.35 + 0.4 × (0.2/0.3) = 0.6167`; jump 0.4125 > 0.25
  for each of sections 1–5. If the gaps are room-to-outside and link the same hull:
  section 1 (first in index order) gets the breach effect with strength 0.6167 (explosion
  range 308.3, stun 0.6167, lacerations × 0.6167); for section 2 the already-open gap of
  section 1, 96 px away, subtracts `(500 − 96)/500 = 0.808` → strength < 0 → no effect;
  likewise for sections 3–5. One breach effect per bite.
- Third bite: 270 → clamp 200 → ratio 1 → open 0.75 (jump 0.133: no effect); sections 1–5
  become holes. The first section to become a hole (section 1, index order) rebuilds the
  bodies, and so does each following one. Final bodies: runs {0} and {6…11} plus the
  RepairableWall body:
  - run {0}: merged `(-352, -454, 96, 96)`, centreX −304, wall centreX `−352 + 545 = 193`
    → `d = −497`, width `round(1091 × 96/1091) = 96`, height 72, position
    `(193.5 − 497, −502 + 12) = (−303.5, −490)`;
  - run {6…11}: merged `(224, -454, 515, 96)` (5 × 96 + 35), centreX `224 + 257 = 481` →
    `d = 288`, width 515, position `(481.5, −490)`;
  - RepairableWall body: whole rect, `d = 0`, 1091 × 72 at `(193.5, −490)`.
  The half-pixel offsets come from the integer centres; reproduce them.

### 14.2 Vertical interior wall, welding repair

`ff_y_wall` (`resizevertical`, health 75), instance `rect = -720,-104,48,240`, scale 0.5,
`MaxHealth 75` (this sub saves the prefab value).

- Vertical; 3 sections: tops −104, −200, −296; heights 96, 96, 48.
- Gap of section 2 (`-720,-296,48,48`): `X = (−720 + 24) + (int)(−24 + 0) = −720`, width 48,
  height `(int)(240 × (48/240)) = 48`, Y −296 → padded **`(−730, −286, 68, 68)`**; wall
  vertical, not turned → **horizontal gap**.
- All three sections holes (damage 75), a welder (`structurefixamount 2.0`, degree of
  success 1, no stat bonuses) targeting section 1 (first tick: only the RepairableWall
  body exists; afterwards one run body, so one fix per tick, cf. `repair-tool.md` §17
  item 3): section 1 −2, and both neighbours −2 (section 0: target is section 1;
  section 2: target is the second-to-last). Per call each section loses 2: after 1 call
  damage 73 → not a hole (rebuild), open `lerp(0.35, 0.75, (0.9733 − 0.7)/0.3) = 0.7144`;
  after 12 calls 51 → ratio 0.68 → open `0.35 × (0.58/0.6) = 0.3383`; the gap is removed
  when damage < 7.5 → after 34 calls (damage 7). At one call per tick (§4.5) that is
  34/60 ≈ 0.57 s. The user gains `0.1 × 2 × 34 = 6.8` mechanical skill points for the
  target section only (neighbours have no attacker).

### 14.3 Rotated and flipped shell piece

`shella16deg` (`bodywidth 266`, `bodyheight 60`, `bodyoffset 0,-10`, `bodyrotation -16`,
no resize flags), instance `rect = 964,461,256,160`, scale 1, `Rotation -4`, `flippedx`,
`MaxHealth 200`.

- Orientation: 266 > 60 → horizontal. Sections: 3; flipped X → laid out from the right:
  section 2 = `1124…1220`, section 1 = `1028…1124`, section 0 = `964…1028` (64 px, short).
- Body rotation: `−16° + −4° = −20°`; horizontal + flip X → `−180° + 20° = −160°`
  (−2.792527). Body offset: (0, −10) rotated by +4° → (0.6976, −9.9756), X negated →
  (−0.6976, −9.9756).
- Gap of section 1: `d = ((1028 + 48) − (964 + 128)) / 256 × 266 = −16.625`, negated (flip X)
  → 16.625; width `(int)(266 × 96/256) = (int)99.75 = 99`; height 60. Rotated (|−2.79| >
  0.01): `φ = 2.792527`, centre = `(1092, 381) + (−0.93969, 0.34202) × 16.625 + (−0.6976,
  −9.9756) = (1075.680, 376.710)` → rect `((int)(1075.68 − 49), (int)(376.71 + 30), 99, 60)
  = (1026, 406, 99, 60)` → padded **`(1016, 416, 119, 80)`**.
- Turned? `a = wrap2π(−0.0698 − 0.7854) = 5.4280`, `a mod π = 2.2864 ≥ π/2` → no → wall
  horizontal → **vertical gap**. Diagonal? `wrap2π(−2.7925) mod π/2 = 0.3491` (20°) → no.

### 14.4 f32 truncation of the gap width

For a horizontal wall 148 px wide without `bodywidth`: section 0 (96 px) gets
`(int)(148 × (96/148))`; in f32 `96/148 = 0.64864865…` and the product is `95.99999`, so
the gap is **95** px wide before padding (115 after). Other affected rect widths up to
766 include 149, 158, 183, 191, 296, 298, 316, … (measured with f32 arithmetic). Body run
widths use rounding (§7.2) and are not affected.

### 14.5 UEX next to a wall

UEX explosion (`range 500`, `structuredamage 150`) 120 px from the centre of a section of a
`MaxHealth 200` wall: factor `1 − 120/500 = 0.76` → 114 damage → ratio 0.57 → open
`0.35 × (0.47/0.6) = 0.2742` > 0.25 → breach effect (outside gap): range 137.1, stun 0.5,
lacerations × 0.2742. Sections farther than 500 px take nothing; the wall is considered at
all only if its centre is within 1500 px.

A jump from 0 triggers the breach effect iff the open amount exceeds 0.25, i.e. ratio >
`0.1 + 0.6 × (0.25/0.35) = 0.5286`.

### 14.6 Network quantisation

Server damage 114 / 200 → `255 × 0.57 = 145.35` → code 145 → client damage
`145/255 × 200 = 113.73`. Server damage exactly 20 / 200 (gap, open 0): code
`(uint)25.5 = 25` → client 19.61 < 20 → the client has **no** gap. Full damage → code 255 →
exactly max health → the client has the hole too.

### 14.7 Submarine against a level wall

Closing speed along the contact normal 4 m/s (`physics.md` §6.3): 4 ≥ 3 → wall impact
`4 × 3 = 12` → `ApplyImpact(12)` with damage on: range `12 × 50 = 600` px, damage
`12 × 3 = 36` (level wall damage 36 too). A section whose centre is exactly 200 px from
the impact point: `36 × (1 − 200/600)` = **23.999998** (`f32`); on a `MaxHealth 200` wall
→ ratio 0.11999999 → a gap with open **0.01166666**, no breach effect. Sections ≥ 600 px
away take nothing; walls are tested only if their centre is < 1800 px away. Closing speed
2.9 m/s → no impact at all (the 3 threshold is checked before the × 3).

### 14.8 Depth damage

A wall with crush depth 3000 m on a sub at 3250 m (past by 250): ratio 0.5 → the wall
is hit when its draw ≤ `lerp(0.1, 1, 0.5)` = 0.55; damage `lerp(50, 500, 0.5)` = 275 at
the wall's centre, range 100. Horizontal wall of three 96-px sections (288 px), centre on
the middle section: middle section factor 1 → 275 → clamped to `maxHealth − minHealth`
(200 for a `MaxHealth 200` wall) → **hole**; the outer sections (centres 96 px away):
`275 × f32(1 − 0.96)` = **11.000006**. A section centre 48 px away would get **143.0**.

## 15. What Abyssal must reproduce exactly vs. may change

Exactly (simulation, saves, multiplayer):
- Section split, indexing (including flips), section count byte, health/min health/default
  100 rules, thresholds, open curve, all gap-rect integer arithmetic in f32, re-orientation
  in f32, diagonal rule, padding, the `SetDamage` step order (gap before stored damage before
  body rebuild), the "no physics body" skip, id taken-and-freed for gaps, no saving of gaps,
  section save format, 8-bit truncated network ratio, which callers create network events.
- Body rebuild geometry (run merging, rounding, positions, RepairableWall body) — it changes
  physics contacts (`AGENTS.md` §5.3).
- Indestructible/god-mode/outpost rules and the order of the load-time `SetDamage` pass.

May change (no observable simulation effect):
- How sections/gaps are stored (ECS components, entity per gap), the shared explosion
  object, debug log lines (keep server log text for admins if a log exists), particle pool
  details.

## 16. Test plan

Unit tests (hand-written fixtures, `crates/abyssal-sim`):
- Section split: horizontal/vertical, exact multiple of 96, remainder, 1-px wall, flipped on
  the split axis (short section 0) and on the other axis (unchanged).
- Orientation: `ishorizontal`, resize flags, body dims, equal dims → vertical.
- `SetDamage`: leak boundary (`0.1 × max` exact → gap with open 0; just below → no gap),
  open curve at 0.1/0.4/0.7/0.85/1.0, min health cap, NaN ignored, god mode, editor flag
  (no gap), "no physics body" skip, hole on/off triggers exactly one rebuild, diff hooks
  called only when `diff ≠ 0`.
- Gap rect: §14.1, §14.2, §14.3, §14.4 numbers exactly; turned rotation 90°; the f32 band
  table from attribute values through the rotation setter (45° turned, 135° not, −45°
  turned, −135° turned, 225° not, 315° turned, 180° not); diagonal at 35° and 60° body
  rotation (60° → not diagonal: open interval); diagonal lower/upper half and flip Y.
- Body rebuild: §14.1 run rects, widths, positions; an undamaged wall's single body has the
  rounded length and truncated thickness of §7.2 (e.g. body width 160.5 → 160, 161.5 →
  162); a horizontal wall rotated by `R` and flipped in X has body angle ≡ `B + R`
  (mod π); RepairableWall body only with holes or no runs; all-hole wall → only the
  RepairableWall body.
- Attack form: circle hits several sections with full damage; rotated wall transform;
  result is last section's amount.
- Ranged damage: falloff factor, 3 × range broad check, no-falloff mode.
- Max health source (§3.4): a fixture wall whose `MaxHealth` attribute differs from its
  prefab `health` uses the attribute (leak threshold, open curve, holes, network ratio);
  a `<Structure>` without `MaxHealth` gets 100, not the prefab `health`.
- Repair neighbours: 2-, 3- and 5-section walls, short neighbour < 28.8. Repair amount per
  use call: a held welder (2.0, degree of success 1) repairs 2.0 per tick, 120 per second
  at 60 ticks/s.
- Save/load round trip: `section` children only for damaged/ignored sections; damage float
  text round-trips; unknown attributes kept; load → map-loaded creates gaps; editor → none.
- Network: ratio encoding/decoding (`(uint)(255 r)`), count mismatch error.

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`):
- Every body wall of the 301 subs: section count and rects; no panic; walls with
  > 255 sections are all Indestructible; count of "no physics body" sections per prefab
  (report).
- Damage every section of every wall of a vanilla sub to 15 %, 60 %, 100 %: gaps created,
  linked (`hull-water.md`), water simulation stays finite; repair to 0 removes all gaps.

Parity (`crates/abyssal-parity`, needs the original):
- Damage a known wall section in the original (debug console damage command or a Lua/C#
  probe) at 15 %, 60 %, 100 %, dump gap rects/orientation/open and body rects (debug draw);
  compare with Abyssal for a horizontal, a vertical, a 45°, a −45° and a flipped-X wall.
- Save the damaged sub from the original, load in Abyssal and vice versa; compare section
  damage and the recreated gaps.
- Multiplayer: original server damages a wall; Abyssal client reproduces gaps from the
  8-bit values (and the reverse). A client joining mid-round receives one event per
  structure that changed this round, carrying the current state (§11).
- Timing: weld a known wall section in the original and compare the damage drop per second
  with §4.5 (per call, one call per tick).

## 17. Open questions / UNVERIFIED

Still open:

- **UNVERIFIED** the shipped 1.15.40.0 build is identical to the reference commit for these
  files. Verify with the parity probes of §16 (or by comparing the shipped assembly's
  methods named in Sources, if a difference shows up).
- Nothing in this spec has been compared with the running game yet; §16 lists the parity
  checks. The points below were open in the first version and are now settled by reading
  the source more closely; the parity checks still cover them.

Settled from the source (kept here so readers of the first version see what changed):

- Repair tools: one use call per tick while the use input is held, fix amount per call
  (§4.5). The in-game timing is a parity check (§16), not an open question.
- Items collide with the RepairableWall body over holes (§7.3).
- Orientation uses the prefab scale (§3.1); `map-entity-prefabs.md` §3.5 should say so.
- Re-orientation band: the rotation is always the wrapped f32 value; the table in §6.3 is
  for attribute values passed through the setter (315° turned, 225° not).
- "No physics body" sections ignore all damage (§7.2 step 5).
- The sub editor's test mode is not an editor screen: breach gaps are created (§10.3).
- Multiplayer clients emit damage particles only through the 10 % single-particle case
  (§12).
- Orphaned breach gaps after a runtime flip are mirrored with the sub (§13 item 9).
- Mid-round joiners get the current state of every wall that changed this round (§11).

Belongs to other specs: depth/crush-depth formulas, explosion behaviour, upgrades, attack
resolution, repair tool aiming and skills, mission hooks.

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Map/Structure.cs` (map.toml): "Wall damage:
  96-px sections, max/min health (absent attribute → 100), indestructible and god-mode
  checks, both AddDamage forms, SetDamage step order, leak 0.1 / big gap 0.7 / open 0.35–0.75,
  breach gap rect (body-based, rotated placement, 10-px padding, f32 re-orientation band,
  diagonal 30–60°), id freed and not saved, removal on repair, breach explosion
  parameters, hole body rebuild with RepairableWall body and no-physics-body sections,
  section save format, map-loaded SetDamage pass, AI sight update. (spec:
  docs/specs/wall-damage.md §2–§10, §12–§13)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Structure.cs` (map.toml): "Wall damage
  client side: network read (count check throws, ratio × local max health → SetDamage),
  limb impact sound (mass ≥ 100, impact > 10), damage particles only as hooks. (spec:
  docs/specs/wall-damage.md §11, §12)"
- `Barotrauma/BarotraumaServer/ServerSource/Map/Structure.cs` (map.toml): "Structure event:
  section count byte + 8-bit truncated damage ratio per section; karma hook on health
  change. (spec: docs/specs/wall-damage.md §8, §11)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/StructurePrefab.cs` (map.toml): "Damage
  attributes: health (default 100, ≥ minhealth), minhealth, indestructibleinoutposts
  (default true), damagesound, damageparticle (default shrapnel), body size/offset/rotation
  as used by sections and gaps. (spec: docs/specs/wall-damage.md §2, §3.4, §3.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Explosion.cs` (map.toml): "RangedStructureDamage
  (3 × range broad check, per-section linear falloff, wall-list order) and wall cover
  factors 0.01 / 0.1 / none by section state, as hooks. (spec: docs/specs/wall-damage.md
  §4.4, §7.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/SubmarineBody.cs` (map.toml): "Wall damage
  hooks: ApplyImpact ranged damage (range impact × 50, damage impact × 3), destructible
  level wall touch (range 500), depth damage (5–10 s, 60 s grace, 50–500, range 100),
  character entry needs a hole or an all-holes wall; sub body fixtures never change with
  damage. (spec: docs/specs/wall-damage.md §4.5, §7.3, §7.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Gap.cs` (map.toml): "Breach gaps: created
  by walls with ids freed, not saved, connected wall; FindAdjacent ignores wall gaps whose
  section is not a hole. (spec: docs/specs/wall-damage.md §6.4, §7.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs` (map.toml): "Outpost
  indestructibility rule (multiplayer, server setting, missions, generation params,
  IndestructibleInOutposts), god mode, ray casts skipping hole sections. (spec:
  docs/specs/wall-damage.md §2, §7.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Level.cs` (map.toml): "Beacon station
  wall damage: per wall probability, section [0, count − 1), 0.2–1.0 × max health,
  unsynced. (spec: docs/specs/wall-damage.md §4.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/LinkedSubmarine.cs` (map.toml): "Bought lost
  shuttle repair sets all wall damage to 0 without events. (spec:
  docs/specs/wall-damage.md §4.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/RepairTool.cs`
  (items.toml): "Structure fixing: −fixAmount × degree of success per use call (not × dt),
  one call per tick while held, stat/quality/ammo multipliers, neighbour rule (ends,
  < 28.8 px), outside-leak talent. (spec: docs/specs/wall-damage.md §4.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Projectile.cs` (items.toml):
  "Structure hits go through Attack.DoDamage with deltaTime 1; sub body hit only moves the
  projectile into the sub. (spec: docs/specs/wall-damage.md §4.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/MeleeWeapon.cs`
  (items.toml): "Structure hits go through Attack.DoDamage with deltaTime 1. (spec:
  docs/specs/wall-damage.md §4.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Attack.cs` (characters.toml):
  "Structure damage = structuredamage × damage multiplier (× dt if duration ≠ 0), damage
  range × range multiplier, wall-damage projectile and particle flags. (spec:
  docs/specs/wall-damage.md §4.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Limb.cs` (characters.toml): "Limb
  attacks on structures call Attack.DoDamage with deltaTime 1. (spec:
  docs/specs/wall-damage.md §4.5)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/CampaignMode.cs`
  (gamesession.toml): "Bought hull repair sets wall damage of the main and docked player
  subs to 0 without events; repair cost min(damage × 0.1, 600). (spec:
  docs/specs/wall-damage.md §4.5, §8)"
- `Barotrauma/BarotraumaShared/SharedSource/Networking/RespawnManager.cs` (networking.toml):
  "Respawn shuttle walls repaired by −100000 per section (indestructible skipped). (spec:
  docs/specs/wall-damage.md §4.5)"
- `Barotrauma/BarotraumaShared/SharedSource/DebugConsole.cs` (root.toml): "fixwalls/fixhulls:
  −100000 per section of every wall. (spec: docs/specs/wall-damage.md §4.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Events/EventActions/DamageBeaconStationAction.cs`
  (events.toml): "Calls beacon station wall damage with its probability. (spec:
  docs/specs/wall-damage.md §4.5)"
- `Barotrauma/BarotraumaServer/ServerSource/Networking/NetEntityEvent/ServerEntityEventManager.cs`
  (networking.toml): "Mid-round joiners: one unique event per entity and payload, written
  at send time; structures get their current wall state. (spec: docs/specs/wall-damage.md
  §11)"
- `Barotrauma/BarotraumaClient/ClientSource/Screens/SubEditorScreen.cs` (screens.toml):
  "Test mode selects the game screen (not an editor), so wall damage creates breach gaps.
  (spec: docs/specs/wall-damage.md §10.3)"
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/Tutorials/Tutorial.cs`
  (gamesession.toml): "Tutorial sub in god mode, walls indestructible. (spec:
  docs/specs/wall-damage.md §2)"

## Implementation status (Abyssal)

Implemented from this spec only (no reference source read) in
`crates/abyssal-sim/src/sim/walls.rs`, with small hooks in `sim/water.rs` (`link_gap`,
`remove_gap`), `physics.rs` (`rebuild_wall_bodies`, `wall_bodies`, load-time bodies of
damaged walls), `sim/mod.rs` (component, resources, map-loaded pass, snapshot) and the
loaders (`StructurePrefab`: `health`, `minhealth`, `indestructible`,
`indestructibleinoutposts`; `Structure`: `MaxHealth` default 100, `Indestructible` with the
prefab fallback, `DisableCollision`).

Done:
- §2–§3: `WallState` on every structure whose prefab has a body (platforms and
  `DisableCollision`/disabled walls included, the latter with one pseudo-section); orientation
  with the prefab scale; 96-px split with flips; body size/offset/rotation, direction unit,
  section position, section lookup; leaking/hole/all-holes queries.
- §4: per-section `AddDamage`, attack form (rotated point, circle test, full amount per
  section, result = last section), ranged damage (3 × range broad check, falloff, ignored
  subs, per-structure totals), repair tool neighbour rule (`repair_wall_at`), `fixwalls`
  (`fix_all_walls`), direct `SetDamage` with all four flags (`set_wall_damage`).
- §5: every step in order. Single player / server authority is assumed (clients never call
  it yet). God mode per submarine and the editor flag live in the `WallConfig` resource.
- §6: breach gap rect (f32 truncations, rotated placement, padding, f32 turned test,
  diagonal sector), id taken and freed at once (`take_first_free(1)` + `free`; the gap keeps
  it as its `GameId` but is not in the id index, so snapshots, `flow_view` and the gap
  particles list breaches; 2026-12-21), glow phase drawn from the unsynced stream
  (`hull-water.md` §11), linked alone without a global re-link, open from the damage curve,
  removal (open 0, out of the gap list and every hull's list, despawned). Breach effect:
  strength reduction by nearby open gaps of the first hull, then a `WallEvent::Breach`
  request (range, stun, strength, attacker, projectile angle) in the `WallEvents` outbox.
- §7.2: run bodies, RepairableWall body, "no physics body" flags; bodies rebuilt in the
  physics scene when the hole state changes, and built with holes at load (§10.1 step 4).
- §3.5, §6.3 step 3, §7.2 for every wall: the loader keeps the `Rotation` attribute as
  written (`Structure::rotation`, degrees) and `rotation_from_degrees` converts and wraps it
  in f32 radians as the setter does (225° stays distinct from −135°, 315° is the −45°
  case). Undamaged walls get their single run body from the same §7.2 code
  (`WallGeometry::whole_body`, `loaded_bodies`): rounded length, truncated thickness,
  angle `−bodyRotation` (a one-axis flip mirrors the whole rotation). The renderer's
  shadow rectangle (`physics::structure_body_rect`) is that body; the submarine-body
  fixture (§7.4) keeps the float body size with the same centre and angle
  (`WallGeometry::submarine_fixture`). Tests: `rotation_wraps_in_radians`, the full band
  table in `turned_band_in_f32`, `undamaged_body_rounds_length_and_truncates_thickness`,
  `one_axis_flip_mirrors_the_whole_angle`, and the loader test
  `structure_rotation_is_wrapped_in_radians`.
- §9: AI target sight range per tick in `TickSet::Structures` (`|sub body velocity| / 10`).
- §10.1, §10.3: raw loaded damage (out-of-range index → error log, skipped), then the
  map-loaded `SetDamage` pass before the end-of-load gap re-link.
- Hooks recorded as `WallEvent`s: network state (§5 step 6), damage changed (§5 step 9:
  missions, AI, karma, skill `−diff × 0.1`), breached/repaired log lines, breach effect.
- `SimSnapshot::walls`: per damaged wall, `(section, damage ÷ max health)` of damaged
  sections, for the damage shader (§7.5).
- Tests: `walls.rs` unit tests (§14.1–§14.4 numbers, band table, diagonal, split, find,
  bodies, no-body), `crates/abyssal-sim/tests/walls.rs` (§14.1 bites, §14.2 welding,
  §14.5 explosion, leak boundary, min health, NaN, god mode, indestructible, platforms,
  editor, no-body skip, load with damage, snapshot, ids), and the install test
  `every_install_sub_breaches_walls` (301 subs: 11 314 body walls including linked subs,
  55 752 sections, 473 "no physics body" sections; damaging 5 walls per sub created
  6 521 breach gaps: 4 581 room-to-outside, 1 462 room-to-room, 478 unlinked; the 7 walls
  with more than 255 sections are all Indestructible; water stays finite; repair removes
  every breach gap).

**Depth damage and submarine impacts (2026-12-21)**, `crates/abyssal-sim/src/sim/sub_level.rs`
(rules in this spec §4.5 and `physics.md` §6.3, §6.7.8):
- Depth damage per dynamic sub with a body, after its impacts: skipped in the test mode,
  without a level, and while a session's round time ≤ 60 s; only at the cosmetic depth
  (deeper than both the level's and the sub's crush depth − 500 m; sub crush depth = the
  smallest `CrushDepth` of its body walls that are not indestructible, with upgrades); a
  per-sub timer, starting at 0, counts down by the tick length and on expiry is reset to
  U(5, 10) (unsynced). Then (Abyssal's draw order, all unsynced): the `Pressure` sound with
  its random offset, then per wall of the sub in wall-list order one draw against
  lerp(0.1, 1, ratio) and, past the wall's crush depth, §4.4 at the wall's world position,
  range 100, damage lerp(50, 500, ratio), no attacker, no level damage, plus the wall strain
  sound U(0, 100). The timer start value and the draw order are assumptions (unsynced).
- Submarine impact against the level: §4.4 at the impact point, range impact × 50, damage
  impact × 3, the same amount as level-wall damage (destructible level walls hit in full
  when the point is inside one of their cells or within the range of a cell edge,
  `level-generation.md` §24.2), once per `ApplyImpact` call (this sub and each docked one);
  a damage-on-touch level wall adds §4.4 with range 500 and its touch damage.
- Tests: `crates/abyssal-sim/tests/sub_level.rs` (§14.8 numbers, 5–10 s cadence, cosmetic
  depth, 60 s grace, test mode, §14.7 impact), unit tests `depth_damage_ratio`,
  `level_impact_threshold_and_factor`; install test `humpback_deep_in_a_level_loses_wall_health`.

Added 2026-12-22 (parity audit W1–W9): the breach's explosion, fragment and sound (§6.7
steps 2–4, `walls.rs` `breach`), particles and sounds of struck walls and the thud of heavy
bodies (§12; `WallEvent`, `view/wall_effects.rs`, `view/audio/mod.rs`), rays through holed
sections (§7.3, `interaction/reach.rs`), the mechanical skill for mending. Tests:
`tests/submarine_parity.rs`. The dust cloud of §12 is not drawn: the original creates it at
the wall's position inside the submarine's own space, far from where it is seen.

Not done (other specs or later work): talents
after a submarine attack (§4.2 step 5), network
read/write (§11), saving (§10.2; `OrderedToBeIgnored` is not parsed yet), upgrades,
the outpost indestructibility rule (multiplayer only), structure removal (§6.5 last
sentence), runtime flips/resizes (§13 item 9), `NoAITarget` (assumed false).

Durability bar (§12, 2026-12-21): this system needs **no** change — it must not request a
bar on damage. The welder/cutter bar is the repair tool's (`repair-tool.md` §9.1); the
client fixes that make it visible in game are listed in `character-hud.md` §24 (§10.4
item). Debug: the `Damage: N%` text of §12 is drawn under the console's `debugdraw` (yellow,
`SmallFont`, zoom > 0.5, at each damaged section's centre on the wall's centre line; Fluent
key `console-debug-wall-damage`; `crates/abyssal/src/view/debug_draw.rs`, 2026-12-21).

Assumptions (flag if wrong):
- "≈ 0" is `|x| < 10⁻⁴`.
- A new breach gap starts with the opened timer and overlap-dirty flag of a loaded gap.
- Removing a gap marks every gap of its linked hulls overlap-dirty (a superset of "its
  known overlapping gaps").
- The nearby-gap reduction (§6.7 step 1) reads the other gaps' open amount as others read
  it (0 when disabled).
- `DisableCollision` walls get no interior body (§2) and no fixture of the submarine body
  (`physics.md` §3.3).

Questions, answered from the source (spec updated in the same change):
- 315° in the band table: the table is for the attribute value after the `Rotation`
  setter, which always wraps (§6.3 step 3); the original never tests an unwrapped angle.
  315° → −45° case → turned; 225° wraps to an f32 value just past −135° and is **not**
  turned, unlike −135°. Abyssal's loader must convert and wrap exactly as §6.3 describes
  (f32 `%`, then ± 2π) so that 225° keeps its own f32 value.
- Body angle and size: this spec is right; `physics.md` §3.11 is wrong on both points.
  Flips never change the instance rotation; the angle is `−bodyRotation` with the whole
  rotation mirrored (§3.5): ≡ `B + R` (mod π) when flipped on exactly one axis. Every wall
  body, damaged or not, is built by §7.2: length rounded half to even (min 1), thickness
  truncated. So the undamaged interior body should use the §7.2 geometry too.
- Survey scope: the first survey's prefab table missed the outpost, ruin and DLC prefab
  files. With every prefab file the 301 files give 11 314 body walls (plus 93
  `DisableCollision`), matching the install test; §2, §3.2 and §3.4 now use the full
  numbers. Linked subs are embedded in the files and already counted.
- `fixwalls`: correct as implemented. Each call subtracts 100 000 from every section of
  every non-indestructible wall, clamped at 0; a section with more damage than that needs
  several calls. The 65 install walls saved with `MaxHealth` 1 000 000 are not
  Indestructible, so this case is reachable; a full repair of such a wall needs repeated
  calls or the campaign `SetDamage(0)`.

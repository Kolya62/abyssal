# Attacks and explosions (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the attack object of
the original as weapons use it (data, multipliers, applying it to characters, limbs,
items, structures and level walls, status effects of an attack, impulses), the
explosion (data, falloff, cover, damage to structures, characters, items, ballast flora
and level walls, EMP, item repair, fire effects, forces) and the visual/audio hooks of
an explosion. Monster attack AI (cooldowns, contexts, after-attack behaviour) is
summarised only where it shares data. What afflictions do once applied is in
`afflictions.md` / `character-health.md`; how a wall section takes damage is in
`wall-damage.md`; fires are in `fire.md`.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§13 says how).

Related: `projectiles.md` (§8 impacts), `turrets.md`, `handheld-weapons.md`, `power.md`
(§11 EMP hook, §6 batteries), `fire.md` (§3.2 callers: explosions create no fire
sources), `afflictions.md` (§10 afflictions inside attacks, divide-by-limb-count
default), `physics.md` (§1.1 units, §6.6 capped impulses), `game-loop.md` (§3.6 status
effect timing), `random.md`.

Path abbreviations as in `turrets.md`.

## Sources

- `S/Characters/Attack.cs` (attack data, multipliers, XML loading, `DoDamage`,
  `DoDamageToLimb`, status effects of an attack, impulse direction, AI timers, result)
- `C/Characters/Attack.cs` (damage particles, structure sound type; hook only)
- `S/Map/Explosion.cs` (explosion data, `Explode`, character damage, ranged structure
  damage, ballast flora damage, obstacle multiplier, EMP, item repair)
- `C/Map/Explosion.cs` (particles, flash light, tinnitus; hooks)
- `S/Characters/Character.cs` (`AddDamage` / `ApplyAttack` entry: impulses, severance
  attempt; the health side belongs to `character-health.md`)
- `S/Items/Item.cs` (`AddDamage` for items, condition setter for doors)
- `S/Map/Structure.cs` (`AddDamage` with the attack's damage range circle)
- `S/Map/Levels/DestructibleLevelWall.cs`, `S/Map/Levels/LevelObjects/LevelObject.cs`
  (level wall damage entries)
- `S/StatusEffects/StatusEffect.cs` (`<Explosion>` and `<Fire>` children; where
  explosions are triggered)
- `S/Characters/Health/Afflictions/Affliction.cs` (divide by limb count, multiplied copies)
- Install data: `Content/Items/Weapons/{coilgun,railgun,chaingun,pulselaser,flakcannon,depthcharge,weapons,explosives}.xml`,
  `Content/Items/Tools/tools.xml`, `Content/Afflictions.xml`

## 1. Overview and tick stages

An **attack** is a bundle of afflictions plus structure, item and level wall damage and
forces, applied once per hit by projectiles, melee weapons and monster limbs. An
**explosion** is an attack applied over a radius, triggered by a status effect
(`<Explosion>` child) or by code (e.g. impact explosions created in code with the
legacy constructor).

| Part | Tick stage (`TickSet`) |
|---|---|
| Projectile and melee hits | `Items` (next tick after the contact) |
| Hitscan hits | stage of the launch |
| Monster limb attacks | `Animation`/`Characters` (character and ragdoll update; AI spec) |
| Explosions | the stage of the status effect that triggers them: `Items` for OnImpact/OnBroken/OnUse of items, `StatusEffects` for delayed effects, `Characters` for character effects |
| Item spawns from explosions' sibling effects | `SpawnQueue` |
| Impulses | applied immediately, solved in the next `Physics` step |
| Particles, flash, sounds, camera shake | client, at the moment of the explosion |

## 2. Attack data (`<Attack>`)

Weapon-relevant attributes (all saved as serialisable properties of the attack):

| Attribute | Default | Meaning |
|---|---|---|
| `StructureDamage` | 0 | Damage to each wall section in range (§7.3). Read × damage multiplier. |
| `LevelWallDamage` | = structure damage when absent | Damage to destructible level walls and level objects. × damage multiplier. |
| `ItemDamage` | 0 | Condition loss of items. × damage multiplier. |
| `Penetration` | 0 | Fraction of armour mitigation ignored (0…1), passed to limb damage. |
| `DamageRange` | 0 | Pixels; radius for structure sections; × range multiplier. Projectiles and melee weapons fill a default (§3). |
| `Range` | 0 | Pixels; AI attack range; × range multiplier. |
| `Duration` | 0.25 | Seconds; AI attack window; also selects per-dt damage (§3.3). |
| `SeverLimbsProbability` | 0 | Chance factor to sever the hit limb's joints. |
| `TargetImpulse` | 0 | Impulse along the hit direction (§6.1). |
| `TargetForce` | 0 | Added to the impulse (same treatment, §6.1). |
| `TargetImpulseWorld`, `TargetForceWorld` | 0,0 | World-space impulse on the hit limb and the main limb; x mirrored by the attacker's facing. |
| `Stun` | 0 | Legacy stun seconds (explosions apply it once, scaled). |
| `OnlyHumans` | false | Only human targets take the attack. |
| `TargetType` | Any | Flags Character, Structure, Item (AI selection; `Structure` also accepts hulls and items). |
| `CreateWallDamageProjectiles` | false | Wall damage may spawn wall shrapnel (`wall-damage.md`). |
| `EmitStructureDamageParticles` | true | Dust particles on structure hits (client). |
| `StructureSoundType` | — | Client damage sound class (e.g. `StructureSlash`). |
| `Force`, `Torque`, `RootForceWorld{Start,Middle,End}`, `RootTransitionEasing`, `ApplyForceOnLimbs`, `ApplyForcesOnlyOnce` | 0 | Forces on the **attacking** limb (monster attacks; ragdoll spec). |
| `SubmarineImpactMultiplier` | 1 | Monster limb vs submarine impacts. |
| AI fields | — | `Context`, `TargetLimbType`, `HitDetectionType` (Distance/Contact/None), `AfterAttack*`, `Reverse`, `Retreat`, `SnapRopeOnNewAttack`, `MinRange`, `MinPreferredRange` (100), `CoolDown` (5), `SecondaryCoolDown`, `CoolDownRandomFactor`, `FullSpeedAfterAttack`, `Ranged`, `AvoidFriendlyFire`, `RequiredAngle` (20), `RequiredAngleToShoot`, `AimRotationTorque`, `AimWithLimbs`, `SwayAmount`, `SwayFrequency` (5), `Priority`, `PriorityIgnoresDistance`, `Blink` — AI spec. |

Children:
- `<Affliction identifier=… strength=… probability=… dividebylimbcount=…>`: a template
  affliction (`afflictions.md` §10; divide-by-limb-count defaults to **true** here). An
  identifier that does not exist is a content error (reported, skipped). A legacy `name`
  attribute is an error but still looked up by name.
- `<StatusEffect>`: effects applied on hits (§5.3).
- `<Conditional>`: property conditionals (melee weapons check them, `handheld-weapons.md`).
- Legacy attack attributes `damage`, `bluntdamage`, `burndamage`, `bleedingdamage` are
  reported as content errors (afflictions must be used); legacy `RotationLimbIndex` is
  added to the aim limbs (warning if both are set).
- A secondary cooldown longer than the cooldown is a warning.

## 3. Multipliers and scaling

### 3.1 Damage multiplier

Each attack has a damage multiplier, initially 1. The **first** time it is set, the value
also becomes its "initial" value (the value restored by a reset). Structure, item and
level wall damage are always read multiplied by it. Afflictions are multiplied by it at
application time when the affliction prefab is affected by attack multipliers
(`afflictions.md` §2.2). Who sets it: turrets (§`turrets.md` §8: turret multiplier + 0.2 ×
tinkering), handheld weapons (`handheld-weapons.md`: quality, talents, weapon modifier),
melee weapons, explosions (reset to 1 at every explosion, §9.2).

### 3.2 Range multiplier and impact multiplier

Range and damage range are read × the range multiplier (1 unless code changes it); the
impact multiplier scales impulses (1 by default).

### 3.3 Per-dt damage

Structure, level wall and item damage of one application = the value when `Duration` is
exactly 0, else value × dt. Weapons always apply with dt = 1, so the default duration
(0.25) has no effect for them; monster attacks with contact hit detection apply every
tick with the step as dt (AI spec).

### 3.4 Nominal character damage

Sum over the template afflictions of their vitality decrease (with no character),
× damage multiplier for those affected by attack multipliers. Used by AI and UI.

## 4. Attack result

Damage = sum of vitality decreases of the afflictions actually applied (copied), or a
plain number for items and structures; plus the hit limb and the damage modifiers that
were applied (armour; a modifier may **deflect projectiles**, `projectiles.md` §8.4).
Karma: total = damage + flat penalty − Σ (affliction karma change on applied × strength)
(campaign/karma spec).

## 5. Applying an attack

### 5.1 To a damageable target (character, item, structure, level wall, level object)

1. `OnlyHumans` and a non-human character target → empty result.
2. Set the attacker as user of the attack's status effects.
3. **[client]** damage particles at the position (dt-scaled).
4. **Impulse direction**: target world position − hit position; replaced by the source
   item's velocity when the source item (the projectile or melee weapon) has an enabled
   moving body; otherwise, if the source item is a projectile, by the direction of its
   rotation (cos, sin). Normalized when longer than 0.01.
5. The target takes the attack (§6, §7) → result.
6. Conditional type: OnSuccess if result damage > 0, else OnFailure. Additional type:
   OnUse, or **OnEating** when the target character is dead (then the conditional type is
   not applied).
7. Status effects of the attack, per declared target type:

| Target type | Targets | Applied types |
|---|---|---|
| This, Character | the attacking limb if any, else the attacker | conditional + additional |
| Parent | the attacker | conditional + additional |
| Limb (character targets) | the hit limb | conditional + additional |
| AllLimbs (character targets) | all limbs of the target | conditional + additional |
| NearbyItems/NearbyCharacters (entity targets) | targets near the hit position | conditional + additional |
| UseTarget (entity targets) | the target entity | conditional + additional |
| Contained | every item in the attacker's inventory | conditional + additional |

(Conditional type is skipped wherever the additional type is OnEating.)

### 5.2 To a specific limb (projectiles, melee)

1. Empty target limb or `OnlyHumans` with a non-human → empty result.
2. Set user; **[client]** particles.
3. **Penetration** := attack penetration + the `Penetration` of the ranged weapon that is
   the source item, or the launcher of the source projectile (if it has a ranged weapon
   component). Turrets add nothing.
4. Impulse direction as §5.1 (target = the limb).
5. The limb's character applies the attack to that limb (§6.1) with the penetration.
6. Status effects: as the table above with OnUse as the additional type (never
   OnEating), where UseTarget is the hit character and This/Character the attacking limb
   or attacker; Contained = attacker's inventory.

## 6. Targets

### 6.1 Characters (entry point; the health side is `character-health.md`)

- A removed character → error logged, empty result.
- Impulse magnitude := (target impulse + target force) × impact multiplier × dt (target
  force is **not** treated as a force; it is part of the same impulse); if non-zero, the
  impulse vector := direction (unit x when the direction is zero) × magnitude.
- Talents may add afflictions, a damage multiplier, penetration and "should implode"
  (ability spec). Damage multiplier := attack multiplier × talent multiplier.
- No target limb: the character picks the limb closest to the hit position and damages
  it (health spec); with a target limb: damage that limb (with penetration).
- Attacker and target talent hooks on the result.
- No limb hit → empty result.
- World impulse (target impulse world + target force world) × impact multiplier, x × the
  attacker's facing direction, × dt, applied to the hit limb and, if different, to the
  main limb, each capped at 64 m/s.
- **[server]** attack log line for player attackers.
- **Severance attempt** with the attack's sever probability (beheading allowed unless the
  attacker is a non-human non-player): only when the result did damage that survives
  resistances and is at least the limb's minimum severance damage; probability per joint
  (× the joint's severance modifier while alive); one random value per attempt compared
  with every joint's probability; severed limbs push the other side; authority only
  (`character-health.md`/ragdoll spec).

### 6.2 Items

Indestructible or invulnerable items take nothing (result 0). Otherwise condition −=
item damage × the prefab's `ItemDamageMultiplier` (per-dt rule §3.3); if that amount ≥
the prefab's on-damaged threshold, the item's **OnDamaged** effects run. Doors that are
welded shut lose weld first (condition setter; `doors.md`). Result = the amount.

### 6.3 Structures

Nothing for god-mode subs, structures without a body, platforms or indestructible ones.
The hit position is moved into the sub's space and, for rotated walls, rotated about the
wall's centre (plus π when flipped along the wall's axis). **Every section** whose
rectangle intersects the circle of radius `DamageRange` around that point takes the
structure damage (per-dt rule) through the structure's section damage (`wall-damage.md`,
with "create wall damage projectiles" from the attack). **[client]** a dust cloud per hit
section when particles are on; the damage sound once (the structure's own sound or the
attack's sound type). Talent hook "after submarine attacked" for every character when
damage > 0 with an attacker. Result = the last section's damage.

### 6.4 Level walls and level objects

- Destructible level wall: adds the attack's **level wall damage** to its damage
  (authority; network update flagged when non-zero); destroyed with fragments when the
  damage reaches max health. Result = structure damage (not the level wall damage).
- Level object (direct attack): contribution := the attack's level wall damage when the
  object takes level wall damage, else 0; damage := **max(health, contribution)** — the
  max is applied in both cases, so any direct attack that reaches a level object
  destroys it outright (derived from the source; certain; looks like an original slip;
  reproduce). In practice only objects that take level wall damage are reached:
  others do not collide with projectiles and hitscan rays skip them. Explosions damage level objects by the scaled
  amount directly (§9.5).

## 7. Explosion data (`<Explosion>`)

The element is also an attack (`<Attack>` attributes and children on the same element).

| Attribute | Default | Meaning |
|---|---|---|
| `range` (attack `Range`) | 0 | Pixels; radius. |
| `force` | 0 | Impulse on limbs and items (§9.4). |
| `showeffects` | true | Default for the visual flags (inverse of legacy `abilityexplosion`). |
| `sparks`, `shockwave`, `flames`, `underwaterbubble`, `smoke` | show effects | Client particles. |
| `debris` | false | Client debris particles. |
| `flash` | show effects | Client light flash. |
| `flashduration` | 0.05 s | |
| `flashrange` | (absent → 2 × range) | |
| `flashcolor` | light yellow | |
| `playtinnitus` | show effects | Client tinnitus for the controlled character. |
| `applyfireeffects` | flames and show effects | Run items' OnFire effects within half range (§9.5). |
| `ignorefireeffectsfortags` | — | Items with these tags are spared. |
| `ignorecover` | false | No cover reduction for characters. |
| `onlyinside` / `onlyoutside` | false | Characters inside/outside subs only. |
| `ignoreuser` | false | The attacker is not damaged. |
| `DistanceFalloff` | true | Linear falloff; off = full effect in range. |
| `PlayDamageSounds` | false | Damage sound on the closest limb. |
| `empstrength` | 0 | §9.6. |
| `ballastfloradamage` | 0 | §9.7. |
| `itemrepairstrength` | 0 | Condition added to repairable items in range. |
| `decal`, `decalsize` (1) | — | Hull decal at the centre. |
| `camerashake` | show effects ? 0.1 × range : 0 | |
| `camerashakerange` | show effects ? range : 0 | |
| `screencolor` | transparent | Client screen fade colour. |
| `screencolorrange` | show effects ? 0.1 × range : 0 | |
| `screencolorduration` | 0.1 s | |

Code-built explosions (legacy constructor: range, force, damage, structure damage, item
damage, EMP, ballast flora): internal damage affliction of the given strength, structure
= level wall damage, range = min(range, 1 000 000), sever probability 1, all particles on.

## 8. Where explosions come from

A status effect with `<Explosion>` children explodes each of them at the effect's
position with the effect's entity as **damage source** and its user as **attacker**, at
the moment the effect is applied (including delayed effects when they run). A `<Fire
size=…>` child (default size 10) of a status effect creates a fire source at the
position (with the user as source character) — that is how weapons start fires; an
explosion itself never creates one (`fire.md` §3.2).

## 9. Exploding

### 9.1 Order

1. Find the hull at the position; **[client]** particles, flash, sounds (§10); add the
   decal to the hull if any.
2. Multipliers (§9.2); camera shake (§10); **[client]** screen colour, sonar registers
   the explosion.
3. Stop if the effective range < 0.1.
4. Structure and level wall damage if either is non-zero (§9.5).
5. Ballast flora damage if > 0 (§9.7).
6. EMP if > 0 (§9.6).
7. Item repair if > 0.
8. Stop if the attack has no afflictions, |force| ≤ 0.01, no stun, no item damage and no
   structure damage.
9. Characters (§9.3).
10. **[authority]** Items (§9.5).

### 9.2 Effective range and multipliers

The attack's damage multiplier is reset to **1** at every explosion. A projectile's
launch copies the launcher's damage multiplier into its own attack **and** into the
attacks of its OnImpact explosions, but the reset at explode time discards it, so
weapon damage modifiers never scale explosive rounds (derived from the source; certain).
Only the quality and attacker-stat factors below apply. Then, when the damage source is an item:
effective range := range × (1 + source item quality "explosion radius" + its launcher's
(if a projectile) quality modifier), damage multiplier × (1 + the two items'
"explosion damage" quality modifiers), and the attack's source item := the damage source
if not set. With an attacker: range × (1 + `ExplosionRadiusMultiplier` stat), damage
multiplier × (1 + `ExplosionDamageMultiplier` stat). The effective range applies to
everything below except the client particles and default flash range, which use the
plain range.

### 9.3 Characters

The attacker defaults to the user of the source item's projectile or melee weapon.
Nested explosions (an explosion caused while another one is being processed) use fresh
scratch collections.

For each character in the character list:
1. Skip: `OnlyHumans` and not human; explicitly ignored characters; the attacker when
   ignoring the user; disabled; farther than max(10 × range, 10 000) px on either axis;
   outside a sub with `onlyinside`; inside a sub with `onlyoutside`.
2. Explosion position in the character's sub space; underwater := no hull there or the
   position is below that hull's surface.
3. Per limb (skip severed limbs and limbs ignoring collisions; outside simple physics,
   skip disabled limb bodies): distance := max(0, |limb − centre| − limb max extent in
   px); skip if > range; factor := 1 − distance ÷ range (1 without falloff); unless
   ignoring cover, × the obstacle multiplier from the limb to the explosion (§9.8); keep
   limbs with factor > 0 and remember the closest (highest factor).
4. Per kept limb:
   - each template affliction × factor, ÷ the number of kept limbs when it divides by
     limb count (the count is capped at **15** when the affliction is limb-specific and of
     the damage type);
   - talent afflictions are added; if the attack has afflictions or stun (and the human
     rule passes): damage the character at a point 0.01 px from the limb towards the
     centre (random direction when they coincide), stun × factor, damage sound only on
     the closest limb when enabled, damage multiplier × talent multiplier; remember the
     result per limb. Note: this character damage call has no penetration input, so
     `penetration` on explosions has no effect on characters (derived from the source;
     certain);
   - attack status effects (with the attacker as user): targets the character
     (Character) and/or the limb (Limb); applied as OnUse, Always and InWater or
     NotInWater (by the underwater test), damage source as the entity;
   - force: if the limb is not exactly at the centre, impulse := unit(limb − centre)
     (random unit when invalid) × factor × force at the limb's surface point towards the
     centre, capped at 0.2 × 64 = 12.8 m/s.
5. **[client]** tinnitus when this is the controlled character, alive, tinnitus on, and
   its head took damage: volume = the head's factor.
6. Severance: if sever probability > 0, for each non-severed limb (alive characters:
   only limbs severable alive) with a factor and a result: attempt with probability ×
   factor, beheading allowed (§6.1).

### 9.4 Items (forces and damage), authority only

For each item with condition > 0:
1. Distance := max(0, |item − centre| − body max extent in px (0 without body)); skip if
   > range.
2. Distance < range ÷ 2, fire effects on, item not fireproof and not tagged with an
   ignored tag, and no container up its chain is fireproof: run the item's **OnFire**
   effects (dt 1); **[server]** an event if that broke the item.
3. Not indestructible: factor := 1 − distance ÷ range (1 without falloff).
   - Damage when the prefab is damaged by explosions, or by contained-item explosions and
     the damage source is directly inside it: item damage × the prefab's
     `ExplosionDamageMultiplier` (per-dt rule, dt 1) × obstacle multiplier (explosion
     position in the item's sub space, §9.8; cover is applied to items **even** with
     `ignorecover` — derived) × factor, subtracted from condition.
   - Active projectiles get no force (the recoil explosions of weapons would otherwise
     knock their own shots off course).
   - Force when the body is enabled and force ≠ 0: impulse := unit(item − centre) ×
     factor × force at the body's surface towards the centre, capped at 12.8 m/s.

### 9.5 Structures and level walls (ranged structure damage)

For every wall structure (skipping ignored submarines) with a body, not a platform, whose
centre is within 3 × range: every section gets damage × (1 − |section centre − centre|
÷ range) (1 without falloff) when that factor is > 0, through the section damage
(particles and wall shrapnel flags passed on). No cover reduction. The total per
structure is returned (used by callers such as wall damage projectiles).

If there is a level and the level wall damage ≠ 0:
- level objects within the range that take level wall damage: damage × (1 − distance ÷
  range) (falloff **always** on here), dt 1, no attacker;
- destructible level walls (iterated from last to first): in range when the centre lies
  inside one of its cells or within range of any cell edge; then the **full** level wall
  damage (no falloff).

### 9.6 EMP

For each item within range (centre distance, no extent): factor := 1 − distance ÷ range
(1 without falloff); only items with a powered component vulnerable to EMP:
- if the item has any repairable component: condition −= max condition × EMP strength ×
  factor;
- light components: temporary flicker timer := min(EMP × factor × 10, 10) s;
- batteries: charge −= effective capacity × EMP × factor.

### 9.7 Ballast flora

For each hull's ballast flora, each branch within range (centre distance): factor := 1 −
distance ÷ range (or 1) × obstacle multiplier (both positions in the flora's sub space) ×
(1 if the flora has broken through, else 1 − its explosion resistance); damage the branch
with the explosives attack type and the attacker (ballast flora spec).

### 9.8 Obstacle (cover) multiplier

All bodies of category Item, ItemBlocking or Wall on the segment from the target to the
explosion (same space) multiply the effect:

| Obstacle | Factor |
|---|---|
| Closed, unbroken door | 0.01 |
| Open or broken door, other items | 1 (no change) |
| Wall section whose body is disabled | 1 (skipped) |
| Leaking wall section | 0.1 |
| Intact wall section | 0.01 |
| Structure in the ignored cover list | 1 |
| Any other body (not item, not structure) | 0.1 |

The section tested is the one containing the **explosion position** (clamped to the
structure), not the point where the segment crosses the wall (derived from the source;
certain). Consequence: a long wall with one breached section near the blast counts as
"leaking" (0.1) for every target behind it, even far from the breach.

## 10. Visual and audio hooks (client)

- **Camera shake** (computed on every machine): distance := |camera − centre| ÷ 2; shake :=
  camera shake × max((shake range − distance) ÷ shake range, 0). Screen colour: lerp from
  transparent to the colour by max((colour range − distance) ÷ colour range, 0), faded
  over the duration.
- **Particles** (plain range): shockwave; underwater explosion sized clamp(range ÷ 150,
  0.5, 10); about range × 0.025 flame/smoke particles placed randomly within 0.3 × range
  (clamped into the hull), about range × 0.1 rising bubbles within 0.5 × range (with
  extra underwater explosions for the first range × 0.02), sparks at 800–1500 px/s,
  debris at 800–2000 px/s. All client-only, unsynced randomness; exact counts and
  prefabs: read `C/Map/Explosion.cs` when implementing the renderer (UNVERIFIED details).
- **Flash**: a light source of range = flash range (or 2 × range) and colour at the
  centre, dimmed out after the flash duration.
- **Tinnitus**: §9.3 step 5. **Decal**: §9.1. **Sounds**: explosion sounds are played by
  the status effect's sound elements, not by the explosion (item sound spec).

## 11. Worked examples

1. **Coilgun recoil explosion** (`OnUse`, range 1000, structure damage 0, camera shake
   5): no afflictions, no force, no stun, no item or structure damage → only camera shake,
   flash (range 2000, light yellow, 0.05 s) and default particles where not disabled
   (shockwave stays on). Camera 400 px away: distance 200 → shake 5 × (1000 − 200) ÷ 1000 =
   4.
2. **Frag grenade** (range 750, structure 20, level walls 140, items 500, force 5,
   explosiondamage 150 divided, bleeding 100 divided, bleeding 50 p 0.1 not divided,
   stun 7 divided): a human with 10 limbs in range, a limb at 300 px after its extent,
   no cover: factor 0.6 → explosiondamage 150 × 0.6 ÷ 10 = 9 on that limb, bleeding 6,
   the undivided bleeding 30 (when its probability passes), stun affliction 0.42;
   impulse 0.6 × 5 = 3 at the limb (≤ 12.8 m/s cap). A wall section centre 200 px away
   takes 20 × (1 − 200 ÷ 750) = 14.67. The same limb behind an intact wall: factor 0.006
   → 0.09 explosiondamage.
3. **Item damage**: frag grenade on a coilgun loader (explosion damage multiplier 0.2) at
   300 px after extent, no cover: 500 × 0.2 × 0.6 = 60 condition.
4. **EMP grenade** (empstrength 10, range 500): powered repairable item at 250 px →
   factor 0.5 → condition −5 × max (broken); a battery loses 5 × capacity (empty); lights
   flicker min(50, 10) = 10 s.
5. **Railgun shell impact** (`OnImpact` with condition ≥ 99): explosion range 150,
   structure 400 → a section centre 75 px away takes 400 × 0.5 = 200.
6. **Depth charge**: impact sets the shell's condition to 0 → OnBroken → the contained
   explosive's explosion (vanilla shell: range 700, structure 175, items 500, force 17.5,
   explosiondamage 150 divided) at the shell position.

## 12. Edge cases and errors

- Range < 0.1 after multipliers → only the camera shake/colour and client visuals.
- Explosion at exactly a limb position → random push direction.
- Nested explosions → separate scratch collections (no corruption of the outer one).
- Unknown affliction identifiers in attacks → reported, skipped.
- Explosions on clients: characters are processed (the health side ignores non-authority
  damage per its own rules), items only on the authority.
- Damage multiplier reset per explosion (§9.2).

## 13. Test plan

Hand-written fixtures: an affliction prefab of the damage type, a character fixture with
N limb bodies (capsules), a wall with three sections, a door item, items with and without
`damagedbyexplosions`, a battery, a powered repairable item, a light.

1. **Per-dt rule**: duration 0 vs 0.25 with dt 1 and dt 1/60.
2. **Structure circle**: damage range 42.57 px around a point between two sections →
   both damaged; rotated wall.
3. **Explosion falloff and division**: example 2 numbers; 20 limbs in range of a
   limb-specific damage affliction → divisor 15.
4. **Cover**: closed door 0.01, leaking section 0.1, two intact walls 0.0001.
5. **Items**: OnFire within half range only; active projectile gets no force; ignore-cover
   does not spare items.
6. **EMP and repair** numbers (example 4).
7. **Level object**: direct attack with level wall damage 1 destroys an object of health
   100 (max rule).
8. **Damage multiplier**: set once → becomes initial; reset restores it; explosion resets
   to 1.
9. **Severance**: probability, minimum damage, single random draw per attempt.
10. **Parity (install, `#[ignore]`)**: load vanilla weapon XML and check §11 inputs; in
    the original, detonate a frag grenade next to a test dummy and log per-limb damage to
    confirm the division and the missing penetration.

## Open questions / UNVERIFIED

- Resolved from the source (keep the parity checks of §13 item 10): explosion
  penetration ignored for characters (§9.3), launcher multiplier discarded (§9.2),
  cover section taken at the explosion position (§9.8), level object max rule (§6.4).
- Client particle counts (§10).
- `DestructibleLevelWall` and `LevelObject` beyond the damage entry points belong to the
  level spec.

## Ledger notes (to apply)

- `S/Characters/Attack.cs` — studying, reference: "Attack data, damage multiplier
  semantics, per-dt damage, XML loading errors, DoDamage/DoDamageToLimb with penetration
  sum and status effect target table, impulse direction. (spec:
  docs/specs/attacks-and-explosions.md §2–§5)"
- `C/Characters/Attack.cs` — studying, reference: "Damage particles and structure sound
  type (hook). (spec: docs/specs/attacks-and-explosions.md §5.1)"
- `S/Map/Explosion.cs` — studying, reference: "Explosion data, multipliers reset,
  structure/level/ballast flora/EMP/repair/character/item passes, falloff, cover
  multipliers, limb-count division with cap 15, forces. (spec:
  docs/specs/attacks-and-explosions.md §7–§9)"
- `C/Map/Explosion.cs` — studying, reference: "Particles, flash light, tinnitus hooks.
  (spec: docs/specs/attacks-and-explosions.md §10)"
- `S/Characters/Character.cs` — add to notes: "ApplyAttack entry: impulse from target
  impulse + target force × dt, world impulses, severance attempt. (spec:
  docs/specs/attacks-and-explosions.md §6.1)"
- `S/Items/Item.cs` — add to notes: "AddDamage for items with ItemDamageMultiplier and
  OnDamaged threshold. (spec: docs/specs/attacks-and-explosions.md §6.2)"
- `S/Map/Structure.cs` — add to notes: "Attack on a structure damages every section
  intersecting the damage range circle. (spec: docs/specs/attacks-and-explosions.md §6.3)"
- `S/Map/Levels/LevelObjects/LevelObject.cs` — add to notes: "Direct attack damage =
  max(health, level wall damage or 0): any direct attack destroys it. (spec:
  docs/specs/attacks-and-explosions.md §6.4)"
- `S/StatusEffects/StatusEffect.cs` — add to notes: "Explosion and Fire children
  trigger points. (spec: docs/specs/attacks-and-explosions.md §8)"

## Implementation status (Abyssal)

Implemented (2026-12-20) from this spec only in `crates/abyssal-sim/src/sim/weapons/`
(`attack.rs`, `explosion.rs`); data in `crates/abyssal-content/src/prefabs/weapons.rs`
(`AttackDef`, `ExplosionDef` with all §2/§7 attributes, legacy-attribute and
affliction-identifier errors).

- §3: per-dt rule, damage multiplier passed per hit (the "initial value" bookkeeping is
  not needed: the multiplier is a parameter, explosions use 1).
- §5–§6: attack on a limb (afflictions through `character-health.md` §5.5, impulse along
  the direction of §5.1 step 4, world impulses on the hit and main limb capped at 64 m/s),
  on a character (closest limb), on items (`ItemDamageMultiplier`, OnDamaged threshold,
  condition setter with OnBroken), on walls (sections in the damage-range circle). Attack
  status effects (§5.1 table: This/Character/Parent → attacker, Limb, AllLimbs,
  UseTarget, Contained) as the conditional type and OnUse.
- §8: `<Explosion>` children of status effects explode at the effect's position with the
  entity as damage source and its user as attacker (routed from the effect hooks);
  `Simulation::explode_at` for tests and the view's debug key.
- §9: order, range < 0.1 stop, ranged structure damage, EMP (repairable powered items,
  battery charge), item repair, characters (limb distance minus extent, falloff, cover,
  division by the limbs hit with the cap 15, legacy stun, attack effects OnUse/Always/
  InWater|NotInWater, force with the 12.8 m/s cap), items (OnFire within half range,
  explosion damage with cover, forces except on active projectiles), the cover
  multiplier of §9.8 (doors, wall sections at the explosion position, other bodies),
  nesting guard (16 levels, Abyssal's own).
- §10: an `ExplosionEvent` for the client (flash, particles flags, camera shake values).

Not yet (hooks): quality and talent multipliers (factors 1), level walls and level
objects, ballast flora, decals, EMP light flicker, tinnitus, severance (§6.1, §9.3 step
6: the limb's minimum severance damage and joint modifiers are not read), damage modifiers
and penetration (no armour in `character-health.md` yet), attack logs and karma, camera
shake and screen colour in the view.

Tests: unit tests (`explosion.rs`: §11 examples 2, 3, 5; `attack.rs`: per-dt rule, extents
of §8.5 and the crowbar), fixture test `tests/weapons.rs::explosion_falls_off_and_pushes`
(near/far falloff, division, floor damage, item damage × multiplier), install test
`vanilla_weapons_load_without_errors` (every vanilla attack and explosion parses without
errors and names known afflictions).

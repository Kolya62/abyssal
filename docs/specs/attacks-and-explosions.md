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
| `StructureDamage` | 0 | Damage to each wall section in range (§6.3; explosions §9.5). Read × damage multiplier. |
| `LevelWallDamage` | = structure damage when absent | Damage to destructible level walls and level objects. × damage multiplier. |
| `ItemDamage` | 0 | Condition loss of items. × damage multiplier. |
| `Penetration` | 0 | Armour penetration, passed to limb damage on direct limb hits only (§5.2 step 3; explosions ignore it, §9.3). It only affects damage modifiers that **deflect projectiles** and are < 1 (`character-health.md` §5.5 step 3). Not clamped at use. |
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
  affliction (`afflictions.md` §10; divide-by-limb-count defaults to **true** here, but
  only explosions read it, §9.3 step 4; a direct hit always applies the full strength). An
  identifier that does not exist is a content error (reported, skipped). A legacy `name`
  attribute is an error but still looked up by name. `probability` (default 1) is rolled
  per hit on the limb (`character-health.md` §5.5 step 3), not here.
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
melee weapons, explosions (reset to 1 at every explosion, §9.2). The multiplier never
scales impulses, ranges, severance probability or penetration.

Worked example (f32): crowbar (structure 8, item 8, blunt trauma 10) of quality 2 (striking
power 0.1 per level) with no talents: multiplier (1 + 0) × (1 + 0.2) = 1.2 → structure
8 × 1.2 = **9.6**, item **9.6**; blunt trauma enters the limb with k = 1.2 × the limb's
modifiers (§4 example). SMG round (structure 4, gunshot wound 12.5) from a quality-1 SMG:
(1 + 0.1 + 0) × 1.3 = **1.43** → structure **5.72**.

### 3.2 Range multiplier and impact multiplier

Range and damage range are read × the range multiplier (1 unless code changes it); the
impact multiplier scales impulses (1 by default).

### 3.3 Per-dt damage

Structure, level wall and item damage of one application = the value when `Duration` is
exactly 0, else value × dt. Weapons always apply with dt = 1, so the default duration
(0.25) has no effect for them; monster attacks with contact hit detection apply every
tick with the step as dt (AI spec). Exceptions that ignore the rule: a destructible level
wall always takes the full level wall damage (§6.4), and a level object's direct-hit
damage is raised to its health anyway (§6.4).

Worked example: attack with structure damage 30, item damage 12 (multiplier 1). Duration
0.25, dt 1 → 30 / 12; duration 0.25, dt = 1/60 (f32 0.016666668) → 0.5 / 0.20000002; duration 0,
dt 1/60 → 30 / 12.

### 3.4 Nominal character damage

Sum over the template afflictions of their vitality decrease (with no character, so
"× max vitality" effects use 100), × damage multiplier for those affected by attack
multipliers (default: every non-buff affliction). Used by AI and UI.

Worked example: crowbar (blunt trauma 10: effect 0…200 → vitality decrease 0…2 × max
vitality; stun 0.5: no vitality decrease) → 10 × 2 ÷ 200 × 100 = **10**; with a
+25 % melee damage talent (multiplier 1.25) → **12.5**.

## 4. Attack result

Damage = sum of vitality decreases of the afflictions actually applied (copied), or a
plain number for items and structures; plus the hit limb and the damage modifiers that
were applied (armour; a modifier may **deflect projectiles**, `projectiles.md` §8.4).
Karma: total = damage + flat penalty − Σ (affliction karma change on applied × strength)
(campaign/karma spec). The result's damage decides OnSuccess (> 0) vs OnFailure of the
attack's own effects (§5.1 step 6).

Worked example: crowbar (multiplier 1) on a human arm (own modifier blunt trauma × 0.5,
`character-health.md` §5.5.1): blunt trauma 10 × 0.5 = 5 → vitality decrease 5 × 2 ÷ 200 ×
100 = **5**; stun 0.5 (no modifier) → 0. Damage **5** → OnSuccess. A crowbar hit on a
wall: damage = 8 (structure result).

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
   component). Turrets and melee weapons add nothing; talents may add more (§6.1). The sum
   is **not clamped**. On the limb, each collected modifier with "deflect projectiles" and
   multiplier m < 1 becomes m + (1 − m) × penetration (f32 lerp); other modifiers are
   untouched (`character-health.md` §5.5 step 3). A sum above 1 therefore turns such a
   modifier into an amplifier (e.g. m 0.3, p 1.3 → 1.21; derived; no vanilla weapon + round
   pair exceeds 1: the 40 mm grenade's 1 with the grenade launcher's 0 gives exactly 1).
   Worked examples (f32, unwounded human torso, own modifier gunshot wound × 0.5 not
   deflecting, body armour gunshot wound × 0.3 deflecting):
   - revolver round (gunshot wound 24, penetration 0.1; revolver adds 0): armour 0.3 +
     0.7 × 0.1 = 0.37; k = 1 × 0.5 × 0.37 = 0.185 → **4.44** gunshot wound;
   - SMG round (12.5, penetration 0; SMG adds 0.15, multiplier 1.3): armour 0.405;
     k = 1.3 × 0.5 × 0.405 = 0.26325002 → **3.2906253**;
   - same hits without armour: 24 × 0.5 = **12**, 12.5 × 0.65 = **8.125**.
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
  impulse vector := direction (normalized when longer than 0.01, else unit x) × magnitude.
  The limb damage step applies it to the hit limb (speed capped at 32 m/s) and, if
  different, to the main limb (cap 64 m/s), both at the hit point mirrored through the
  hit limb's centre (`character-health.md` §5.5 step 2). Neither the damage multiplier
  nor the limb's damage modifiers scale it. Worked example: revolver round (target force
  10, dt 1) → impulse 10 N·s along the ray direction; spear (target force 20) → 20 N·s
  along the spear's velocity, plus the projectile's own momentum push
  (`projectiles.md` §8.4 step 8).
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
- **Severance attempt** (authority only; rules owned by `prosthetics.md` §2.1, route table
  §2.2): only when the result's damage > 0; the damage is recomputed **after
  resistances** (Σ over the result's afflictions of the vitality decrease at strength ×
  (1 − the target's resistance to it on the hit limb's type), M = 100); 0 → no attempt.
  Then the attempt on the hit limb with p = the attack's `SeverLimbsProbability` (not
  clamped; railgun shells use 4–5), d = that damage, beheading allowed unless the attacker
  is a non-human non-player character (a monster's hit on a **living** target's head then
  severs nothing at all, not even a jaw; dead targets can be beheaded by anyone), caused
  by damage. In short: d below the
  limb's `minseverancedamage` (or `minseverancedamagebelowzerovitality` while vitality < 0,
  when set) → nothing; a **single** unsynced draw r per attempt; each joint linking the hit
  limb to its parent (limb B of the joint; limb A for a head with limb id 0) breaks when
  r ≤ p (× the joint's `severanceprobabilitymodifier` while alive, with the alive
  restrictions of `prosthetics.md` §2.1); a broken joint pushes the other limb with the hit
  limb's momentum (cap 32 m/s); mechanics `ragdoll.md` §9.5.

### 6.2 Items

Indestructible or invulnerable items take nothing (result 0). Otherwise condition −=
item damage (× damage multiplier, §3.1) × the prefab's `ItemDamageMultiplier` (per-dt
rule §3.3); if that amount ≥ the prefab's on-damaged threshold, the item's **OnDamaged**
effects run. Doors that are welded shut lose weld first (condition setter; `doors.md`).
Result = the amount (even when the condition had less left). No impulse is applied to
items by an attack. Worked example: coilgun bolt (item damage 10, multiplier 1) on an
item with `ItemDamageMultiplier` 1 → condition −10, result 10; the same bolt on an item
with multiplier 0.5 → −5.

### 6.3 Structures

Nothing for god-mode subs, structures without a body, platforms or indestructible ones.
The hit position is moved into the sub's space and, for rotated walls, rotated about the
wall's centre (plus π when flipped along the wall's axis). **Every section** whose
rectangle intersects the circle of radius `DamageRange` around that point takes the
structure damage (per-dt rule) through the structure's section damage (`wall-damage.md`,
with "create wall damage projectiles" from the attack). **[client]** a dust cloud per hit
section when particles are on; the damage sound once (the structure's own sound or the
attack's sound type). Talent hook "after submarine attacked" for every character when
damage > 0 with an attacker. Result = the structure damage amount when at least one
section was hit (the same amount for each), else 0. Section rectangles are taken with
their top edge at the stored y (the rectangle extends downwards). Worked example: §8.5 of
`projectiles.md` (coilgun bolt, damage range 42.57 px, 20 per section).

### 6.4 Level walls and level objects

- Destructible level wall: adds the attack's **level wall damage** (× damage multiplier,
  **no** per-dt rule) to its damage (authority; network update flagged when non-zero);
  destroyed with fragments when the damage reaches max health. Result = structure damage
  (not the level wall damage). Worked example: flak bolt (structure 30, level walls 100)
  → wall damage +100, result 30.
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
| `applyfireeffects` | flames and show effects | Run items' OnFire effects within half range (§9.4). |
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
damage, EMP, ballast flora; used by the `explosion` console command and by structures that
explode when broken): internal damage affliction (`internaldamage`) of the given strength
(only when > 0; probability 1, and **not divided by limb count**: an affliction built in
code keeps the property's plain default, false, unlike the XML default true of §2),
structure = level wall damage, range = damage range = min(range, 1 000 000), sever
probability 1, attack duration 0 (not the XML default 0.25; irrelevant at dt 1). Sparks,
shockwave, flames, smoke, underwater bubbles **and debris** on; **flash, tinnitus and fire
effects off**; camera shake and screen colour 0; no decal; falloff on; cover on.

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
multiplier × (1 + `ExplosionDamageMultiplier` stat). A quality modifier is the stat's
value × the item's quality level. The effective range applies to everything below except
the client particles, the default flash range and the camera shake defaults, which use
the plain range.

The damage multiplier scales afflictions (those affected by attack multipliers),
structure, level wall and item damage. It does **not** scale force, stun of the legacy
attribute, EMP strength, item repair strength or ballast flora damage (those are plain
explosion fields), nor the severance probability.

Worked example (f32): frag grenade of quality 1 (explosion radius 0.1, explosion damage
0.1 per level), no attacker stats, thrown by hand (no launcher): range 750 × 1.1 =
**825**, multiplier **1.1**. Section damage base 20 × 1.1 = 22; item damage base
500 × 1.1 = 550. A human limb 300 px away (after extent, no cover, 10 limbs kept):
factor 1 − 300 ÷ 825 = 0.6363636 → explosiondamage copy 150 × (0.6363636 ÷ 10) =
9.545454, then × 1.1 on the limb → **10.5**. Ballast flora damage stays 100 (× factor).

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
4. Per kept limb (in the order the limbs were kept, i.e. limb array order):
   - each template affliction: multiplier := factor, then ÷ the number of kept limbs when
     it divides by limb count (the count is capped at **15** when the affliction is
     limb-specific and of the damage type); copy := non-clamped strength × multiplier
     (f32 order: the factor is divided first, then multiplied into the strength). The
     divisor counts every kept limb, including limbs where the copy later fails its
     probability roll;
   - if the attack has afflictions or stun (and the human rule passes), the attack data
     is built **for this limb**: building it runs the attacker's `OnAttack` and the
     target's `OnAttacked` talents (`talents/03-abilities.md` §5), so an explosion fires
     those talents **once per damaged (kept) limb**, not once per character; the talent
     afflictions it collects are appended **unscaled**; then damage the character at a point 0.01 px from the limb
     towards the centre (random unit direction when the squared distance ≤ 0.001 px²) — the
     closest-limb rule then normally picks this limb — with no attack impulse, stun ×
     factor, damage sound only on the closest limb when enabled, damage multiplier :=
     attack multiplier (§9.2) × talent multiplier (applied on the limb only to
     afflictions affected by attack multipliers, `character-health.md` §5.5 step 3);
     remember the result per limb. Note: this character damage call has no penetration input, so
     `penetration` on explosions has no effect on characters (derived from the source;
     certain);
   - **armour sectors** (`character-health.md` §5.5.1): this point is the hit point. With
     n = the unit vector from the limb towards the explosion centre, the hit point is
     H = limb (world px) + 0.01·n; the closest-limb pick and `DamageLimb` then mirror it
     (`character-health.md` §5.5 step 2), so the sector test vector w points from the limb
     **towards the explosion**: sectored modifiers apply exactly when the explosion lies
     inside the limb's armour sector, the same rule as a bullet coming from that side.
     Full-circle sectors (|b − a| ≥ 2π) apply whatever the direction. All of this is f32
     arithmetic on **world** pixel coordinates: H is rounded to the f32 grid, and w is
     recomputed as (H − limb) from those rounded values, so at large world coordinates the
     0.01 px offset is quantised (grid 2^(⌊log₂|x|⌋ − 23) px per axis: 0.0078 px from 65 536
     px, 0.0156 px from 131 072 px). A component smaller than half a grid step becomes 0,
     so the direction snaps towards the axes, and if both components vanish w = 0 and **no
     sectored modifier applies** (NaN angle). The mirrored point is then formed in sim
     units (limb sim position + w/100), which quantises w once more where the limb's sim
     coordinates are large (outside a submarine they are world px / 100). Reproduce it by
     doing the same f32 operations in the same frames, not in sub-local units throughout.
     Example (limb of `character-health.md` §5.6 E: body angle 0, facing right,
     `armorsector="0,180"`, × 0.1): explosion centre 100 px to the right of the limb → n =
     (1, 0), angle 0 < π/2 → armoured; 100 px to the left → angle π → not armoured;
     straight above → angle π/2, not < π/2 → not armoured. Facing left the first two swap;
   - attack status effects (with the attacker as user): targets the character
     (Character) and/or the limb (Limb); applied as OnUse, Always and InWater or
     NotInWater (by the underwater test), damage source as the entity. This runs **once
     per kept limb**, so a Character-targeted effect hits the same character N times;
   - force (independent of afflictions): if the limb is not exactly at the centre and
     force ≠ 0, impulse := unit(limb − centre) (random unit when invalid) × factor × force
     at the point limb centre − unit × the limb's max extent (sim), velocity capped at
     0.2 × 64 = 12.8 m/s. The factor here **includes cover**, so walls also shield
     characters from the push (items are pushed without cover, §9.4).
5. **[client]** tinnitus when this is the controlled character, alive, tinnitus on, and
   its head took damage: volume = the head's factor.
6. Severance (only when the attack's sever probability > 0): for each limb in limb array
   order (ids ascending): skip removed limbs, limbs **already severed** (also those cut off
   by an earlier limb of this loop), and — while the character is alive — limbs that cannot
   be severed alive (`prosthetics.md` §1.2, without the amputable override); skip limbs
   without a factor or without a result from step 4. Otherwise the damage-route attempt of
   §6.1 on that limb with p = sever probability × the limb's factor, d = the damage after
   resistances of **that limb's** result, beheading allowed, the attacker. Each attempt
   that passes its threshold checks draws its own unsynced value. A beheading that kills
   the character makes it dead for the remaining limbs of the loop (dead rules apply to
   them). Worked examples: §11 items 7–8.

### 9.4 Items (forces and damage), authority only

For each item with condition > 0:
1. Distance := max(0, |item − centre| − body max extent in px (0 without body)); skip if
   > range. A held or contained item still has its (disabled) body, so its extent is
   still subtracted.
2. Distance < range ÷ 2, fire effects on, item not fireproof and not tagged with an
   ignored tag, and no container up its chain is fireproof: run the item's **OnFire**
   effects (dt 1); **[server]** an event if that broke the item.
3. Not indestructible: factor := 1 − distance ÷ range (1 without falloff).
   - Damage when the prefab is damaged by explosions, or by contained-item explosions and
     the damage source is directly inside it: item damage (× damage multiplier) × the
     prefab's `ExplosionDamageMultiplier` (per-dt rule, dt 1) × obstacle multiplier
     (explosion position in the item's sub space, §9.8; cover is applied to items **even**
     with `ignorecover` — derived) × factor, subtracted from condition through the
     condition setter. Unlike a direct hit (§6.2), the prefab's `ItemDamageMultiplier` and
     the OnDamaged effects are **not** used.
   - Active projectiles get no force (the recoil explosions of weapons would otherwise
     knock their own shots off course).
   - Force when the body has physics enabled and force ≠ 0: impulse := unit(item −
     centre) (random unit when invalid) × factor × force at the point item centre − unit ×
     body max extent, velocity capped at 12.8 m/s. The factor here is distance only: cover
     does **not** reduce item pushes.
   - Worked example (f32): harpoon gun recoil explosion (`OnUse`, range 150, force 5, no
     afflictions): a loose item whose surface is 50 px from the barrel gets factor
     1 − 50 ÷ 150 = 0.6666666 → impulse 3.333333 N·s; the spear just launched is active →
     no push. The same explosion pushes the shooter's own limbs (step 4 of §9.3) unless
     the explosion ignores the user (it does not).

### 9.5 Structures and level walls (ranged structure damage)

For every wall structure (skipping ignored submarines) with a body, not a platform, whose
centre is closer than 3 × range (strict): every section gets damage × (1 − |section
centre − centre| ÷ range) (1 without falloff) when that factor is > 0, through the
section damage (particles and wall shrapnel flags passed on). No cover reduction, no
section extent (centre distance only), no per-dt rule (dt 1). The total per structure is
returned (used by callers such as wall damage projectiles). Consequence of the broad
check (derived; certain): **without falloff**, every section of a structure whose centre
is within 3 × range takes the full damage, even sections farther than the range.

Worked example: frag grenade (structure 20): sections whose centres are 200, 600 and
800 px away take 20 × (1 − 200 ÷ 750) = 14.666667, 20 × 0.19999999 = 3.9999998, and
nothing (factor < 0). Its level wall damage 140: a level object (taking level wall
damage) 300 px away loses 140 × 0.6 = 84 health; a destructible level wall with an edge
within 750 px loses the full 140.

If there is a level and the level wall damage ≠ 0:
- level objects within the range that take level wall damage: damage × (1 − distance ÷
  range) (falloff **always** on here), dt 1, no attacker;
- destructible level walls (iterated from last to first): in range when the centre lies
  inside one of its cells or the squared distance from the centre to any cell edge
  (edge points + cell translation) is < range²; that distance test truncates the edge
  end points and the centre to whole pixels (toward zero) and is computed in double
  precision; then the **full** level wall damage (no falloff).

### 9.6 EMP

For each item within range (centre distance ≤ range, no extent, no cover, any
condition): factor := 1 − distance ÷ range (1 without falloff; distance = √ of the f32
squared distance); EMP strength is not scaled by the damage multiplier (§9.2). Only the
item's **first** powered component (component order) is asked: if the item has none, or
that one has `VulnerableToEMP` false, the item gets nothing at all (vanilla `reactor1`,
whose `Reactor` comes first with `vulnerabletoemp="false"`, and `relaycomponent` are
immune; a battery is decided by its `PowerContainer`, a nav terminal by its first light).
Otherwise, in this order:
- if the item has any repairable component: condition −= (max condition × EMP strength)
  × factor, through the condition setter (no authority gate in the explosion, but the
  setter ignores the write on multiplayer clients; no OnDamaged; OnBroken at 0);
- its **first** light component: temporary flicker timer := min(EMP × factor × 10, 10) s;
- its **first** power container: charge −= (effective capacity × EMP) × factor (the
  charge setter clamps at 0).
Examples (f32): strength 0.5, range 500, junction box 250 px away → factor 0.5, −25.0
(100 → 75); same EMP 100 px from a `relaycomponent` → nothing; a full Humpback battery
(capacity 500) at 400 px → factor 0.19999999, charge −49.999996 and, the battery having a
`Repairable`, condition −9.999999.

Worked example: §11 item 4. Nuclear depth charge / nuclear railgun shell EMP (strength 2.5,
range 2000, ignore cover): a powered repairable item 1500 px away → factor 0.25 →
condition −0.625 × max (broken).

**Item repair** (step 7 of §9.1) uses the same distance test and factor: every item with a
repairable component gets condition += `itemrepairstrength` × factor (no power or cover
test, not scaled by the damage multiplier). Example: strength 50, item 250 px from a
range-500 explosion → +25.

### 9.7 Ballast flora

For each hull's ballast flora, each branch closer than the range (centre distance,
strict): factor := 1 − distance ÷ range (or 1) × obstacle multiplier (both positions in
the flora's sub space; no ignored-cover list) × (1 if the flora has broken through, else
1 − its explosion resistance); damage the branch by ballast flora damage × that (not
scaled by the damage multiplier, §9.2) with the explosives attack type and the attacker
(`ballast-flora.md` §10.1–§10.2; the flora's branches are visited over a snapshot, so a
branch removed earlier in the same pass is still damaged). Worked example: frag grenade (ballast flora damage 100), branch
375 px away, no cover, vanilla flora (explosion resistance 0.8, not broken through) →
100 × 0.5 × 0.2 = 9.999999 (f32: 1 − 0.8 = 0.19999999).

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

Worked example: a limb at factor 0.6 (distance only) behind a closed door and then one
leaking wall section → 0.6 × 0.01 × 0.1 = 0.0006 (f32: 0.01 × 0.1 multiplied into the
running multiplier from 1, then × 0.6). Bodies are multiplied in the order the segment
query returns them (order does not change the product beyond f32 rounding).

The section tested is the one containing the **explosion position** (clamped to the
structure), not the point where the segment crosses the wall (derived from the source;
certain). Consequence: a long wall with one breached section near the blast counts as
"leaking" (0.1) for every target behind it, even far from the breach.

## 10. Visual and audio hooks (client)

- **Camera shake** (computed on every machine): distance := |camera − centre| ÷ 2; shake :=
  camera shake × max((shake range − distance) ÷ shake range, 0). Screen colour: lerp from
  transparent to the colour by max((colour range − distance) ÷ colour range, 0), faded
  over the duration.
- **Particles** (plain range R, settled 2026-12-22; client-only, unsynced randomness). Under water
  = no hull, or below the hull's surface. A counter i runs from 0 while i < the limit given.
  - `shockwave` at the centre, when switched on.
  - Under water with `underwaterbubble`: one `underwaterexplosion` at the centre, size × clamp(R ÷ 150, 0.5,
    10), no start delay.
  - **Not** under water, with flames or smoke, i < R × 0.025: distance share d = 0 for the first and for
    R ≤ 100, else the square root of a uniform number (more of them far out); position = centre + R × d × 0.3 in
    a random direction, clamped into the hull less the flame's collision radius (never past
    the hull's centre). With flames an `explosionfire`: start delay d × s, size × (0.2 + 0.8 × s), s = clamp(R ÷
    1000, 0, 1). (The original means to shrink them outwards, but its upper size limit is 0 below R =
    2000 px and the lower limit wins, so all have one size; reproduce.) With smoke an `explosionsmoke` or a
    `smoke`, evenly drawn, normal size, at the same place.
  - i < R × 0.1: under water with bubbles a `risingbubbles` at a random direction and distance up to 0.5 ×
    R, and for i < R × 0.02 an `underwaterexplosion` at the same place, size × clamp(R ÷ 300, 0.5, 2) × (0.8 to
    1.2); with sparks a `spark` from the centre at 800–1500 px/s; with debris an `explosiondebris`
    at 800–2000 px/s. A frag grenade (750 px): 19 flames, 19 smoke, 75 sparks.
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
   ballast flora 100, sever 0.5, explosiondamage 150 divided, bleeding 100 divided,
   bleeding 50 p 0.1 not divided, stun affliction 7 divided; no legacy `stun`, no
   penetration): a human with 10 limbs in range, a limb at 300 px after its extent,
   no cover (all f32): factor 0.6, per-limb multiplier 0.060000002 → explosiondamage
   **9.0** on that limb (no human modifier), bleeding 6.0 × 0.75 = **4.5** (the human
   limb's own modifier, `character-health.md` §5.5.1), the undivided bleeding 30.000002 ×
   0.75 = **22.500002** (when its probability passes: u ≤ 0.1 × 1), stun affliction
   **0.42000002**; impulse 0.6 × 5 = **3.0** N·s at the limb (≤ 12.8 m/s cap). A wall
   section centre 200 px away takes **14.666667**. The same limb behind an intact wall:
   factor 0.006 → **0.09** explosiondamage, impulse **0.030000001** N·s.
3. **Item damage**: frag grenade on a coilgun loader (explosion damage multiplier 0.2) at
   300 px after extent, no cover: (500 × 1) × 0.2 = 100, × cover 1, × factor 0.6 →
   **60.000004** condition (f32). The loader's `ItemDamageMultiplier` is not used.
4. **EMP grenade** (empstrength 10, range 500): powered repairable item at 250 px →
   factor 0.5 → condition −5 × max (broken); a battery loses 5 × capacity (empty); lights
   flicker min(50, 10) = 10 s.
5. **Railgun shell impact** (`OnImpact` with condition ≥ 99): explosion range 150,
   structure 400 → a section centre 75 px away takes 400 × 0.5 = 200.
6. **Depth charge**: impact sets the shell's condition to 0 → OnBroken. The range-700
   explosion (structure 175, items 500, force 17.5, ballast flora 150, sever 0.5,
   explosiondamage 150 divided, burn 15 p 0.2 and bleeding 40 p 0.05 undivided, stun 7
   divided; its `penetration` 0.5 has no effect, §9.3) belongs to the **shell's own**
   OnBroken effect (target Contained; it runs even when nothing is contained, because an
   effect with no valid targets still executes), and its `<Use/>` additionally uses the
   contained explosive, which then explodes by its own rules. Numbers: a human with all
   15 limbs in range, a limb 350 px away (after extent), no cover → factor 0.5 →
   explosiondamage 150 × (0.5 ÷ 15) = **5.0000005** (f32); a section centre 350 px away →
   175 × 0.5 = **87.5**; a limb impulse 0.5 × 17.5 = **8.75** N·s.

7. **Explosion severing a dead human's arm** (frag grenade: explosiondamage 150, bleeding
   100 and stun 7 divided, bleeding 50 p 0.1 undivided, `severlimbsprobability` 0.5). Dead
   human at vitality −120 (threshold `minseverancedamagebelowzerovitality` 10), all 15
   limbs in range (divisor 15), no armour, no resistances; the undivided bleeding draw fails
   (u > 0.1). Right forearm (id 14):
   - factor 0.95: explosiondamage 9.5 (no human modifier matches it); bleeding 100 × 0.95 ÷
     15 = 6.333 × 0.75 = 4.75 → nominal 0.475; stun → 0. Damage after resistances 9.975 <
     10 → **no attempt, no draw**.
   - factor 1.0 (limb surface at the centre): explosiondamage 10, bleeding 5 → 0.5; 10.5 ≥
     10 → attempt with p = 0.5 × 1.0 = 0.5. Joints touching the forearm: RightElbow (arm →
     forearm, limb B = forearm) qualifies; RightWrist (forearm → hand) does not (its limb B
     is the hand). Dead: no alive checks, no modifier. One draw r: r ≤ 0.5 → the elbow
     breaks; forearm and hand are severed, the right-hand item drops, OnSevered effects run,
     the upper arm gets forearm velocity × forearm mass (≤ 32 m/s). r > 0.5 → nothing.
     Limbs 0–13 were tried earlier in the loop with their own factors and draws; if the
     upper arm (id 2, joint RightShoulder) had broken first, the forearm is already severed
     and is skipped.
   - The same blast on a **living** human: threshold 30 (vitality ≥ 0) > 10.5 → never; a
     frag grenade with all 15 limbs in range cannot sever a living human's limb (max 10 per
     limb from the divided damage). Alive but below zero vitality: threshold 10, elbow p ×
     0.1 = 0.05.
8. **Explosion severing a crawler's leg** (same grenade). Crawler (`allowseveringlegs`
   false, `canwalk` true): 14 limbs collide (jaw and the three attack limbs ignore
   collisions and are not kept), so the divisor is 14; no armour; `minseverancedamage` 3 on
   the legs, no below-zero value. Dead crawler, right thigh (id 9, joint "1–9" from the
   torso) at factor 0.6: explosiondamage 150 × 0.6 ÷ 14 = 6.4286, bleeding 4.2857 → 0.4286,
   stun → 0; damage 6.857 ≥ 3 → attempt p = 0.5 × 0.6 = 0.3. Joint 1–9 has limb B = 9 →
   qualifies; joint 9–10 (limb B = the shin) does not. r ≤ 0.3 → the thigh, shin (10) and
   claw (15) are severed. **Alive** crawler: limb 9 is skipped by the loop (a leg part of a
   walking character without `allowseveringlegs`), and its joints are `canbeseveredalive`
   false anyway. Alive tail limb 4 at the same factor: further limbs {4, 5, 6, 7} all
   severable alive, joint 3–4 modifier 0.2 → p = 0.3 × 0.2 = 0.06. Crawler head (id 0,
   head-first ragdoll): the qualifying joints are those whose limb **A** is the head —
   head–torso (dead only) and head–jaw (modifier 1, also alive).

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
9. **Severance** (fixture ragdoll with a head-first and a torso-first variant): damage
   after resistances below/at the threshold (below-zero threshold only while vitality < 0
   and when ≥ 0); one unsynced draw per attempt shared by all qualifying joints, none when
   a threshold check fails; reference limb B (A for head id 0); alive rules (limb, joint,
   further limbs, legs of walkers, modifier); explosion loop order, skip of limbs cut off
   earlier in the same loop, per-limb factor in p; monster attacker never beheads; momentum
   push of the other limb; §11 items 7–8 with fixed draws.
9a. **Penetration and multipliers** (f32): §5.2 step 3 (4.44, 3.2906253, 12, 8.125;
    p 1.3 → modifier 1.21); §3.1 (9.6, 5.72); §3.4 (10, 12.5); §4 (damage 5); §9.2 quality
    grenade (825, 10.5); explosion force not scaled by the multiplier; ballast flora, EMP
    and repair not scaled.
9b. **Explosion details**: no-falloff structure damage reaches sections beyond the range
    (within 3 × range); limb push reduced by cover, item push not; item explosion damage
    ignores `ItemDamageMultiplier` and OnDamaged; Character-targeted attack effects run
    once per kept limb; legacy constructor flags (§7).
9a. **Explosion vs armour sector** (§9.3 step 4): fixture limb with a "0,180" × 0.1
    modifier (body angle 0): explosion to the right → armoured, to the left → not, straight
    above → not; facing left swaps; a full-circle modifier always applies. Quantisation:
    the same limb placed at world x = 200 000 px with the centre at a direction whose x
    offset 0.01·n.x is below half the 0.0156 px grid → w.x = 0; with both components below
    it → no sectored modifier.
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
  impulse + target force × dt, world impulses, severance attempt (damage after
  resistances, beheading rule for monster attackers). (spec:
  docs/specs/attacks-and-explosions.md §6.1; rules docs/specs/prosthetics.md §2.1)"
- `S/Map/Explosion.cs` — append: "Severance loop: limb order, skips, per-limb factor and
  result. (spec: docs/specs/attacks-and-explosions.md §9.3 step 6, §11 items 7–8)"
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

Audit fixes (2026-12-20): §9.6 EMP asks only the item's first powered component
(component order) for `VulnerableToEMP` (reactor and relays immune), drains only the first
power container; the first light's flicker is a hook (lights have no flicker timer yet).
§9.4 step 1: held and contained items keep their body extent. Test:
`tests/machine_damage.rs` `emp_respects_vulnerability_and_drains_the_first_battery`.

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

Added (2026-12-20): penetration (§5.2 step 3: attack + launcher, unclamped, only on a
targeted limb; explosions and hits without a target limb use 0), the hit point for armour
sectors, deflection reported to projectiles, severance (§6.1: damage after resistances,
`severlimbsprobability`, beheading unless a non-human non-player attacker; §9.3 step 6: per
limb in limb order with probability × factor, skipping severed and, alive, not-severable
limbs, after all limbs took their damage), through `sim/characters/sever.rs`
(`prosthetics.md` §2.1).

Explosion armour sectors (2026-12-20, §9.3 step 4): `explosion::explosion_hit_point` makes
the hit point limb + 0.01 × unit(centre − limb) in f32 world px (random unit from the
unsynced stream within 0.001 px²); `DamageLimb` mirrors it in sim units
(`CharacterHealth::damage_limb_hit`), so sectors face the explosion and the f32 quantisation
far from the origin is reproduced (w = 0 → no sectored modifier). Test: health
`explosion_sectors_face_the_explosion` (right armoured, left/above not, quantised away at
262 144 px, kept at 65 536 px).

Parity audit package S1 (2026-12-22): the attack impulse goes to the hit limb (cap 32 m/s) and in full to the
main limb (cap 64 m/s) at the mirrored hit point (§6.1); capped impulses take the cap away before
they turn the body, spin at most 16 rad/s; attack effects run with their executing entity (attacker or victim)
and at its place for hits on a chosen limb, nearby targets included; destructible level walls take the level
wall damage (§9.5) and are heard breaking. Tests: `tests/weapons_parity.rs`.

Item quality raises radius and damage of explosions, launchers included (2026-12-22).

Speed (2026-12-22): a crushed hull breaks in many places in one tick and every breach is an explosion; that tick
worked 223 ms in the journey test (`monsters_come_on_the_way`, hydrothermal wastes), 37 ms now. The characters'
surroundings are read once per explosion (`characters::keep_env`), ragdoll parameters are shared, and items out of reach
are sorted out by the places they had at the tick's first explosion (`ItemPlaces`).

Not yet (hooks): attack logs and karma, the OnEating variant of §5.1.

Client (§10, `crates/abyssal/src/view/weapons.rs::explosion_spawns`, camera shake in
`view/camera_link.rs`): the particles of §10 exactly (2026-12-22); the flash as a per-frame light fading
linearly over its duration; camera shake per §10; the screen colour (`view/screen_flash.rs`) and the tinnitus of a hurt
head (`WeaponEvent::Tinnitus`) since 2026-12-22.

Tests: unit tests (`explosion.rs`: §11 examples 2, 3, 5; `attack.rs`: per-dt rule, extents
of §8.5 and the crowbar), fixture test `tests/weapons.rs::explosion_falls_off_and_pushes`
(near/far falloff, division, floor damage, item damage × multiplier), install test
`vanilla_weapons_load_without_errors` (every vanilla attack and explosion parses without
errors and names known afflictions).

**Spec answer (2026-12-20) to the implementation's open point; code to change:** the
explosion hit point for armour sectors is §9.3 step 4 (0.01 px from the limb towards the
centre, then mirrored by `DamageLimb`), so the sector test sees the direction **towards the
explosion** and sectored modifiers do apply to explosions. Change: pass that point (in world
px f32, as the step describes) into the limb damage instead of restricting explosions to
full-circle sectors. Test §13 9a.

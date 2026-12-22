# Handheld weapons (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the character-held
weapon components of the original: ranged weapons (reload with skill, charging, spread,
recoil, ammunition lookup, launching through the projectile), melee weapons (wind-up,
swing, contact rules, impact damage) and throwables (grenades: wind-up, throw impulse,
flight collisions), plus the parts of the generic holdable they rely on. Projectile
flight and hits are in `projectiles.md`; damage is in `attacks-and-explosions.md`.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§9 says how).

Related: `projectiles.md` (§4.1 "shoot", §4.3 spread pool use), `attacks-and-explosions.md`
(§5 applying attacks), `turrets.md` (§5.1 degree of success), `physics.md` (§2.3
categories, §6.6 capped impulses), `game-loop.md` (§3.3 item update, §4.2 character
control), `random.md` (spread pool, unsynced stream), the character/animation spec
(holding poses, aim source position).

Path abbreviations as in `turrets.md`.

## Sources

- `S/Items/Components/Holdable/RangedWeapon.cs` (data, equip, update, use, spread,
  ammunition lookup)
- `C/Items/Components/Holdable/RangedWeapon.cs` (crosshair with spread circle, charge
  particles, charge sound pitch; hooks)
- `S/Items/Components/Holdable/MeleeWeapon.cs` (data, equip delay, swing, contact rules,
  impact handling)
- `S/Items/Components/Holdable/Throwable.cs` (throw states and impulse)
- `S/Items/Components/Holdable/Holdable.cs` (aim/hold positions, swing noise, "disabled
  by a ranged weapon", holding update)
- `S/Items/Components/ItemComponent.cs` (`DegreeOfSuccess`, default `Use`)
- `S/Items/Item.cs` (`Use`: aim requirement, broken items, required contained items,
  OnUse application)
- `S/Items/Components/Projectile.cs` (spread pool read; launch)
- `S/Characters/Attack.cs` (penetration from the ranged weapon)
- `S/StatusEffects/StatusEffect.cs` (`<Use/>` child, per-second property changes,
  `disabledeltatime`; only as used by the grenade fuse)
- `S/Items/Item.cs` (condition setter: OnBroken on reaching 0; component update gating)
- Install data: `Content/Items/Weapons/{weapons,explosives}.xml`,
  `Content/Items/Tools/tools.xml`, `Content/Items/Jobgear/**/*.xml` (talent weapons)

## 1. Overview and tick stages

| Part | Tick stage (`TickSet`) |
|---|---|
| Ranged weapon use (fire, reload start, projectile launch, recoil impulse) | `Characters` (character control: use while the shoot input is held and, if required, aim) |
| Ranged weapon reload/charge countdown | `Items` (component update) |
| Melee use (start of the swing, swing impulses) | `Characters` |
| Melee wind-up and swing pose, impact handling | `Items` (next tick after the contact) |
| Melee contacts | `Physics` (collision callback) |
| Throwable wind-up and release | `Items` (component update; the release happens there) |
| Holding poses | `Items` (holdable update calls the animation controller's hold function) |
| Crosshair, charge particles, sounds | client |

Generic item use (applies to all three): the item's use is refused when the item
requires aim and the user does not hold the aim input, or when the item is broken
(condition ≤ 0) and not usable when broken. Per component (if it auto-activates on use):
refused when the component lacks its required contained items; when the component's
use returns true, its OnUse sound plays (client) and its **OnUse** effects apply with the
user. Ranged weapons default to requiring aim (item attribute `RequireAimToUse`,
default true for them); melee weapons read the same attribute (default true).

## 2. Holdable parts used by weapons

Summary; the full holdable rules are `holdable.md` (hold requests of each weapon type
§5.6, placement §6).

- **Hold and aim positions** (`holdpos`, `aimpos`, pixels from the shoulder → sim) and
  angles (`holdangle`, `aimangle`): every holdable update (equipped, in a hand) calls the
  character's hold-item function with the aim position (plus swing noise) when the aim
  input is held, the aim position is non-zero, the character can aim and the item is not
  disabled by a held ranged weapon; else the hold position. The hold function (animation
  spec) points the item towards the cursor when aiming.
- **Swing noise**: with a non-zero `swingamount` and an able picker (not unconscious, not
  stunned): a phase advances by dt modulo 1; when swinging is enabled for the current
  state (holding, aiming, or aiming+shooting), the offset = swing amount × (Perlin(p, p) −
  0.5, Perlin(p + 0.5, p + 0.5) − 0.5) with p = phase × swing speed × 0.1.
- **Equip rotation**: the item rotates from the equip rotation (default 90°) to 0 over
  `EquipRotationDuration` (0.15 s) after equipping.
- **Disabled by a ranged weapon**: items with `DisableWhenRangedWeaponEquipped` can't be
  used while any held item has a ranged weapon component.
- The item flips with the character's facing; its submarine follows the picker.

## 3. Ranged weapons

### 3.1 Data (`<RangedWeapon>`)

| Attribute | Default | Meaning |
|---|---|---|
| `BarrelPos` | "0,0" | Pixels from the item's centre; projectile spawn (x mirrored when facing left). |
| `Reload` | 1.0 | Seconds between shots (≥ 0). |
| `ReloadSkillRequirement` | 0 | Weapons skill for the normal reload. |
| `ReloadNoSkill` | 1.0 | Reload at 0 skill (warning if ≤ reload while a requirement is set). |
| `Spread` | 0 | Degrees, skilled. |
| `UnskilledSpread` | 0 | Degrees, unskilled. |
| `LaunchImpulse` | 0 | Added to the projectile's impulse. |
| `Penetration` | 0 | Added to the projectile attack's penetration (saved; editable 0…1). |
| `WeaponDamageModifier` | 1 | Multiplies the projectile damage (saved). |
| `ProjectileCount` | 1 | Projectiles per shot. |
| `MaxChargeTime` | 0 | Seconds of charging before firing (saved). |
| `DualWieldReloadTimePenaltyMultiplier` | 1 | Reload factor when dual-wielding (saved). |
| `DualWieldAccuracyPenalty` | 0 | Degrees added when dual-wielding (saved). |
| `suitableprojectiles` | — | Identifiers or tags of allowed rounds (empty = any). |
| `HoldTrigger`, `AIHoldAimTimer` | false, 0 | Bot hints. |

The item is marked shootable; the component is character-usable. Client: `crosshair`,
`crosshairpointer`, `particleemitter`, `particleemittercharge`, `crosshairscale` (1),
`ChargeSoundWindupPitchSlide` ("0.5,1.5").

### 3.2 Equip and update

- **Equip**: reload timer := max(min(reload, 1 s), current timer) (swapping weapons can't
  skip a reload); active.
- **Update** (`Items`): timer −= dt; below 0 → 0, and without charging the component
  deactivates. Charge += dt when a use was attempted this tick **and** the timer is 0,
  else −= dt, clamped to [0, max charge]; the attempt flag is cleared; state inactive /
  winding down / winding up as for turrets. **[client]** charge particles at the barrel,
  sized by charge.

### 3.3 Use (fire)

1. Mark "trying to charge". Refuse without a live character, when aim is required but
   not held, while the reload timer > 0, or while charge < max charge.
2. Active. **Reload**: base := `Reload`; if a skill requirement is set, `ReloadNoSkill`
   > reload and weapons skill < requirement: failure := clamp(1 − skill ÷ requirement,
   0, 1), base := lerp(reload, no-skill reload, failure). Dual-wielding ranged weapons:
   base × max(1, lerp(penalty multiplier, 1, clamp(`DualWieldingPenaltyReduction` stat,
   0, 1))). Timer := base ÷ (1 + `RangedAttackSpeed` stat) ÷ (1 + item quality "firing
   rate"). Charge := 0. Talent hook "on use ranged weapon". AI target sight/sound ranges
   := maxima.
3. **Failure roll**: if `Range(0, 0.5)` (unsynced) ≥ degree of success → apply
   **OnFailure** effects (dt 1, the character).
4. For each of `ProjectileCount`:
   - find a projectile (§3.5), applying OnUse to sub-containers;
   - if found: barrel := transformed barrel position (barrel offset rotated by the body
     angle, x mirrored when the body direction is negative, × scale) + body position;
     rotation := body angle (minus π when facing left); spread := spread (§3.4) × the
     projectile's **current** pool value (read without advancing); if the found round
     differs from the last projectile, snap the last one's rope; damage multiplier :=
     (1 + quality "firepower" + `RangedAttackMultiplier` stat) × weapon damage modifier;
     launcher := the weapon; ignored bodies := all the character's physics bodies plus
     the pusher bodies of held holdables, unless the round damages its user; set the
     round's body direction to the weapon's; **shoot** from the character's aim source
     position to the barrel with rotation + spread, no network event, the damage
     multiplier and the weapon's `LaunchImpulse` (`projectiles.md` §4.1); attach a rope
     round to the weapon;
   - recoil: for the **first** round only, an impulse on the weapon body of
     −50 × weapon mass along the round's direction, capped at 64 m/s (the hold animation
     pulls it back); a torque on the round of round mass × (clamp(1 − degree of success,
     0, 1))² × 20 × the round's (now advanced) pool value;
   - remove the round from the weapon; last projectile := the round (or none).
5. **[client]** launch hook (particles, sound). Return true (so the item's OnUse effects
   also apply). If no round is found, the reload still starts. Vanilla guns put a small
   **recoil explosion** in those OnUse effects (no afflictions; e.g. revolver range 150,
   force 1.5; harpoon gun range 150, force 5): it pushes nearby limbs (the shooter's
   included) and loose items by `attacks-and-explosions.md` §9.3–§9.4, but never the
   round just launched (active projectiles get no explosion force).

Bots and players go through the same use; the item's required contained items (vanilla
guns require their magazine/rounds) gate the whole use before step 1.

### 3.4 Spread

failure := clamp(1 − degree of success, 0, 1)²; spread° := lerp(`Spread`,
`UnskilledSpread`, failure) ÷ (1 + `RangedSpreadReduction` stat); dual-wielding adds
max(0, lerp(accuracy penalty, 0, clamp(penalty reduction stat, 0, 1))). In radians, then
× the pool value v ∈ [−0.5, 0.5).

Because the weapon reads the pool **without advancing** and the round's own launch then
uses the same entry for its own `Spread`, both spreads are driven by the same value:
total deviation = (weapon spread + round spread) × v for the first ray. Further rays of a
multi-ray round (shotgun) use the next entries for the round spread only, around the
same weapon-deviated direction; the torque then uses the entry after the last ray
(derived; reproduce for multiplayer parity, since clients recompute from the index).

### 3.5 Finding a round

For each item container of the weapon, in component order, each contained item (slot
order): the item itself if it is a suitable projectile; otherwise each item inside it
(one level): when applying OnUse and that sub-item's condition > 0, apply the
**sub-item's own** OnUse effects, but only if the sub-item itself has an item container
component (a container nested in a container reacts to the shot: lose condition, spawn
the next round); then return the sub-item if it is a suitable projectile. The outer
contained item (e.g. the magazine holding the rounds) gets no OnUse from this lookup;
vanilla magazines react through the weapon's own OnUse effect (target Contained,
`<Use/>`: e.g. the SMG magazine loses 4.8 condition and spawns the next round). Suitable =
has a projectile component and, if the weapon lists suitable projectiles, its identifier
or a tag matches one of them.

### 3.6 Crosshair (client hook)

Crosshair at the barrel's screen position + barrel direction × cursor distance, clamped
to the screen; the pointer is scaled by sin(spread + round spread) × that distance ÷ the
crosshair sprite size, clamped to [0.1, 10]; dimmed to 20 % while reloading; drawn only
when the weapon is in a hand and the camera is not focused elsewhere.

**Charge particles** (`<ParticleEmitterCharge>`): while the weapon winds up or down, every update emits
them at the barrel with angle 0, size × clamp(charge ÷ `MaxChargeTime`, 0.1, 1) and the emitter's own colour.

### 3.7 Worked examples

- **Revolver** (spread 0.1°, unskilled 6°, requires weapons 40): skill 40 → degree 0.5 →
  failure 0.25 → 1.575°, i.e. ±0.7875° at most; skill 0 → degree 0.3 → failure 0.49 →
  2.991°; skill 100 → degree 0.8 → 0.04 → 0.336°. Dual-wielding: +8°; reload 0.5 × 1.75 =
  0.875 s.
- **Rifle** (reload 2, no-skill reload 5, requirement 40): skill 20 → failure 0.5 → 3.5 s;
  skill ≥ 40 → 2 s. Its `launchimpulse` −10 has no effect on hitscan bullets.
- **Harpoon gun** + spear: impulse 20 + 5 = 25 m/s (below the 60.8 cap); reload 1.75 s =
  **106** ticks (f32 countdown by 0.016666668: after 105 steps about 1e-6 s remains,
  like `turrets.md` §15.1; 0.5 s → 30 ticks, 1 s → 61 ticks). Damage multiplier (1 + 0 + 0) ×
  1 = 1, penetration 0 + 0. A spear in an unarmoured human limb: lacerations 35 × 0.5 =
  **17.5**, bleeding 35 × 0.75 = **26.25**, stun 0.5, target force 20 N·s, momentum
  0.48 kg × 25 m/s = 12 N·s (`projectiles.md` §8.4 step 8), then it sticks (characters
  and deflective targets allowed).
- **SMG**: damage multiplier (1 + quality "firepower" + `RangedAttackMultiplier` stat) ×
  1.3; quality 1 (firepower 0.1 per level), no talent → (1 + 0.1 + 0) × 1.3 = **1.43**
  (f32) → smg round structure 4 × 1.43 = **5.72**, gunshot wound on an unarmoured human
  limb 12.5 × (1.43 × 0.5) = **8.9375**; penetration 0.15 added to the round's 0
  (armour example: `attacks-and-explosions.md` §5.2 step 3); reload 0.19 s. The
  multiplier is copied into the round's attack (and its OnImpact explosions, which reset
  it, `attacks-and-explosions.md` §9.2); it never scales impulses.
- **Recoil**: revolver body 72 × 40 px × 0.5 → 0.36 × 0.2 m, density 25 → 1.8 kg →
  impulse 90 N·s → −50 m/s on the gun body for that tick (≤ 64 cap).

## 4. Melee weapons

### 4.1 Data (`<MeleeWeapon>`, also a holdable)

| Attribute | Default | Meaning |
|---|---|---|
| `Reload` | 0.5 | Seconds between swings (≥ 0). |
| `Range` | 0 | Pixels; bot reach estimate only. |
| `AllowHitMultiple` | false | Hit several targets per swing. |
| `HitOnlyCharacters` | false | Ignore walls, items and doors. |
| `Swing` | true | Use the swing pose and body impulses. |
| `SwingPos` | "2.0, 0.0" | Item position during the swing, in **sim units (metres)**, used as written: no px→sim conversion and no item scale (unlike `aimpos`/`holdpos`, which are px ÷ 100). Same frame as `aimpos` (x forward, y up from the hold base, §4.4). |
| `SwingForce` | "3.0, −1.0" | Per-limb impulse factors (§4.3). |

Vanilla 1.15.40.0 sets none of `swing`, `swingpos`, `swingforce` on any item, so every
melee weapon swings at the default (2.0, 0.0) m = 200 px forward of the hold base: the
hand IK targets lie beyond the arm's reach, so the arm is stretched along the swing angle
(`holdable.md` §6.2, reach clamp) while the item sits at the solved hand. Reading the
default as px (0.02 m) would pull the weapon into the shoulder during every swing.
| `preferredcontaineditems`, `UsableWhenEmpty` | — | Bot hints. |

Child `<Attack>`: the weapon's attack. Its damage range is set to the body's max extent
in pixels (10 px without a body): rectangle → half the diagonal. **Attack override**: an
attack found on the item itself (e.g. from a contained item's override, not from linked
items) replaces it; an override with damage range 0 inherits the original's range.

### 4.2 Equip

Reload timer := max(min(reload, 1 s), current); active.

### 4.3 Use (start of a swing)

Refuse when: no character or reload timer > 0; **[client]** for players with aim not
required: the cursor is over the UI, an inventory slot, or items are being dragged; aim
required but not held, or already swinging; any other held melee weapon is swinging;
aim required and the wind-up (§4.4) has not reached π/4. Then:
1. User := the character; wake sleeping characters near the weapon (characters whose
   bodies are at rest, within 1000 px on both axes, with a limb within 2 m).
2. Reload timer := reload ÷ (1 + `MeleeAttackSpeed` stat) ÷ (1 + quality "striking
   speed").
3. Lock the character's facing. Switch the weapon body to category **Projectile**,
   colliding with Character, Wall and ItemBlocking; subscribe to its collision callback;
   bullet flag on; physics enabled.
4. If swinging and the character is not in water: every non-severed limb gets an
   impulse of (facing × swing force x, swing force y) × limb mass; the torso × 2; legs,
   feet, thighs and lower legs none.
5. Swinging := true; clear the hit list; active; AI target ranges := maxima.
6. Return **false**: the item's generic OnUse effects do **not** run at the swing; the
   weapon applies OnUse at impact (§4.6).

### 4.4 Update (wind-up and swing)

Skipped when the body is disabled (impact queue cleared). If not held by the picker:
clear the queue and deactivate. Process queued impacts (§4.6) — stop if that removed the
picker. Count the reload down (≥ 0). Without aim and not swinging: wind-up := 0. Apply
OnActive effects. Flip with the picker; advance the equip rotation.
- **Not swinging**: when aim is required, held, input allowed, reload done, the picker
  can aim and the item is not disabled by a ranged weapon: update the swing noise;
  wind-up := wrap₋π..π(min(wind-up + 3·dt, π/4)); hold at the aim position + noise with
  angle hold angle + wind-up + aim angle + equip offset (melee aim pose); in water lock
  the facing. Otherwise wind-up := 0 and the hold pose.
- **Swinging**: wind-up −= 15·dt; hold at `SwingPos` with the wind-up as the angle (or
  the hold pose when `Swing` is off); when the wind-up < −π, end the hit (§4.7).

At 60 Hz: the wind-up reaches π/4 after 16 ticks (0.05 rad per tick); a swing from π/4
ends after 16 ticks (0.25 rad per tick).

### 4.5 Contact rules (collision callback)

1. Trigger-component sensors: not hit, but the contact stays enabled.
2. No user (or removed): queue the impact, collide.
3. A wall, level or item-blocking body (that collides with items and is not the target)
   between the user's aim source and the contact point (start inside counts) → ignore.
4. Limb: ignore severed limbs, limbs without character, the user's own and the picker's
   limbs, characters that ignore melee weapons, and (bots in combat with another enemy)
   friendly targets; without multiple hits ignore if any character was already hit, with
   multiple hits ignore that character again; record the character.
5. A character's collider: ignored unless it is in simple physics and not the user
   (only limbs take hits); a simple-physics collider is then handled like any other body
   by steps 6–8 (so it is ignored by a weapon that hits only characters).
6. If not hitting only characters: structures (body or fixture owner) — already hit (or,
   without multiple hits, any structure hit) → collide without a new impact; record;
   items (body, fixture or trigger item) likewise, counted separately from structures (so
   one swing without multiple hits can damage one character, one structure and one item);
   pushable holdables (unless in the user's own inventory tree → ignore) are recorded;
   any other body (level walls, submarine bodies, simple-physics colliders) gets no
   record.
7. Otherwise (hitting only characters and not a limb) → ignore.
8. Queue the impact and collide.

### 4.6 Impact handling (next tick)

1. No user or target → restore collision (§4.7), stop swinging, clear the user.
2. Damage multiplier := (1 + `MeleeAttackMultiplier` stat) × (1 + quality "striking
   power"). Target: limb → its character; or a character; structure; item (holdable's item
   for holdable bodies); entity.
3. Active attack (§4.1): set user; skip the damage when any conditional fails (targeted
   conditionals against the target, self conditionals against the user). Else set the
   attack's damage multiplier and: limb → attack the limb (dt 1) with the weapon position
   (last damage source := the item); character → attack the character; structure →
   attack it; item damaged by melee weapons with condition > 0 → attack it (**[client]**
   health bar); pushable holdable → restore collision, stop swinging, clear the user;
   anything else → stop (no effects).
4. **[client]** stops here. Skill roll: OnSuccess unless `Range(0, 0.5)` > degree of
   success → OnFailure. **[server]** "apply status effect" events (conditional, OnUse)
   with the impact position, and a log line.
5. With a target entity: apply the conditional type, then **OnUse**, with the target
   character and limb, use target = the entity, the user, and the damage multiplier as
   the effects' attack multiplier (so afflictions in the weapon's own OnUse effects scale
   with melee talents and quality too). Penetration of melee hits is the attack's own only
   (no ranged weapon to add from, `attacks-and-explosions.md` §5.2 step 3). An
   explosion in those effects runs the `OnAttack`/`OnAttacked` talents once per damaged
   limb (`attacks-and-explosions.md` §9.3).
6. Delete-on-use items are queued for removal.

### 4.7 End of a hit

Restore collision: clear the queue; unsubscribe; category Item, mask = default item mask
(Wall, Level, Platform, RepairableWall); bullet off; physics disabled (the held item is
driven by the hand). Swinging := false; clear hits; wind-up := 0. Dropping the weapon
ends the hit first, then re-enables physics.

### 4.8 Worked example: crowbar

Body 120 × 20 px × 0.5 → 0.6 × 0.1 m → damage range = √(0.3² + 0.05²) × 100 = 30.41 px.
Attack: structure 8, item 8, target impulse 10, blunt trauma 10, stun 0.5. Reload 1 s.
The damage range is always the body's max extent (an XML `damagerange` on the original
attack is overwritten). A swing that hits a wall applies 8 damage to every section
intersecting a 30.41 px circle (f32 30.413813) around the crowbar's position; a hit on a
limb pushes it with impulse 10 along the crowbar's velocity (`attacks-and-explosions.md`
§6.1). On an unarmoured human limb (own modifier blunt trauma × 0.5): blunt trauma 5,
stun 0.5, result damage 5 → OnSuccess, then the attack's own OnUse effect (smack sound on
a character use target). Quality 2 (striking power 0.1 per level), no talent: multiplier
(1 + 0) × (1 + 0.2) = 1.2 → structure and item **9.6**, blunt trauma 10 × (1.2 × 0.5) =
**6.0**, stun 0.6, impulse still 10. Reload 1 ÷ (1 + `MeleeAttackSpeed`) ÷ (1 + quality
"striking speed"), i.e. 1 s here.

## 5. Throwables (grenades, flares)

### 5.1 Data

`ThrowForce` (default 1). The aim position defaults to (0.45, 0.1) m when none is given.
While thrown, the water drag coefficient is 0.5.

### 5.2 Use

The component's use returns true when it is character-usable and not disabled by a
ranged weapon, or when there is no character; the throw itself happens in the update.
Its secondary use returns false.

### 5.3 Update

- **In flight**: clear the bullet flag below 5 m/s; when slower than 0.1 m/s: collide
  with Wall, Level and Platform again, unsubscribe, clear ignored bodies, not in flight,
  reset the drag. Return.
- Not held by the picker → inactive.
- Throw state: with the aim input held, pressing shoot starts the throw ("initiated");
  without aim and not initiated, the throw angle resets to −π/2. Aim counts when held and
  the picker can aim. Dead pickers or pickers without input → no state, no aim.
- OnActive effects (stop if they removed the item from the hand). Flip; submarine :=
  the picker's.
- Not throwing: aiming or initiated → angle := min(angle + 8·dt, π/2), hold at the aim
  position with that angle; reaching π/2 while initiated → throwing. Else angle := −π/2
  and the hold pose.
- **Throwing**: angle := wrap₋π..π(angle − 15·dt), hold at the aim position; when the
  angle < 0, **release**:
  1. direction := unit(cursor − the picker's position, i.e. its collider's centre, not the aim
     source) in world space (straight up if undefined);
     **[server]** log; current thrower := the picker; OnImpact and OnBroken effects get
     the thrower as user; ignored bodies := the thrower's bodies; note the hand the item
     was in.
  2. Drop (network event on the authority); drag 0.5.
  3. force := `ThrowForce`, × (1 − 0.7 × d) when aiming downwards (d = dot(down,
     direction) > 0); impulse := direction × force × mass × 3, capped at 64 m/s.
  4. Collide with Wall and Level only (no platforms) until at rest; subscribe a callback
     that ignores the thrower's bodies; bullet on; in flight.
  5. Impulses of direction × 10 on the thrower's head and torso (capped); angular
     velocity := the holding hand's.
  6. Angle := −π/2; active; **[server]** OnSecondaryUse event; **[authority]**
     OnSecondaryUse effects with the thrower (grenades arm their fuse here); state none.

Timings at 60 Hz: the wind-up from −π/2 to π/2 takes 24 ticks; the release follows 7
ticks after the wind-up completes (π/2 ÷ 0.25).

### 5.4 Worked example: frag grenade

Body 36 × 56 px × 0.5 → 0.18 × 0.28 m, density 30 → 1.512 kg. Throw force 3.5: a
sideways throw gives 3.5 × 3 = 10.5 m/s; straight down 10.5 × 0.3 = 3.15 m/s; 45° down
10.5 × (1 − 0.7 × 0.7071) = 5.30 m/s. The fuse and the explosion are status effects
(OnBroken explosion, range 750, `attacks-and-explosions.md` §11); see §5.5.

### 5.5 Grenade fuse (frag grenade data)

The frag grenade has two components: the throwable (not character-usable) and a plain
item component (character-usable, inactive at start) that is the fuse.

1. **Pin pull.** Either the holder uses the item (primary use; the throwable refuses
   because it is not character-usable, the plain component accepts), or the grenade is
   thrown without a pulled pin: the throwable's OnSecondaryUse effect (only while the
   fuse is inactive; `disabledeltatime`) runs a `<Use/>` child, which uses the item with
   **no user** and the tick step as dt. Either way the plain component's OnUse effect
   runs once (its conditions require the fuse to be inactive and the container not to be
   a detonator, railgun shell or depth charge): it activates the item's components, adds
   −1 to the condition **per second** (× dt, so −1/60), emits the pin and lever
   particles and plays the pin sound.
2. **Burning.** While active, the plain component's OnActive effect adds −24 condition
   per second (−0.4 per tick) and emits smoke.
3. **Explosion.** When the condition reaches 0 (clamped), the item's OnBroken effects
   run with dt = 1: sounds, the explosion, then the item is removed.
4. **Instant detonation.** When the grenade itself is used by an item with no character
   user and its container has the tag `detonator`, `railgunammo` or `depthchargeammo`,
   the throwable's OnUse effect sets the condition to 0 → immediate explosion.

Float32 numbers at 60 Hz: after the pull the condition is 99.98333; 250 OnActive
applications bring it to 0 (≈ 4.17 s). With the pull in the Characters stage and the
first OnActive in the Items stage of the same tick, the explosion happens on the
250th Items stage counting the pull tick (UNVERIFIED ±1 tick: whether a newly activated
component is updated in the same tick; check by logging the tick of the pin sound and of
the explosion in the original).

Attribution (the explosion is an OnBroken effect of the **throwable** component):
- a primary-use pull runs a condition-reducing effect with the holder as user, which
  sets the holder as user of every component's OnBroken effects;
- a throw sets the thrower as user of the throwable's OnBroken (and OnImpact) effects at
  release (§5.3 step 1), whatever armed the fuse;
- arming with no character at all (detonator, shell or depth charge container) leaves
  the user unset unless an earlier pull or throw set it.
So a thrown grenade's explosion is credited to the thrower; a pulled and dropped one to
the holder (derived from the source; certain). Broken sprite: the broken sprite (pin and
lever gone) is shown below condition 99.9, i.e. from the first OnActive tick.

## 6. Vanilla values

### 6.1 Ranged

| Weapon | Reload | Spread / unskilled (°) | Skill | Impulse | Other |
|---|---|---|---|---|---|
| `revolver` | 0.5 | 0.1 / 6 | weapons 40 | — | dual wield ×1.75, +8° |
| `smg` | 0.19 | 10 / 16 | weapons 50 | — | damage ×1.3, penetration 0.15 |
| `machinepistol` | 0.175 | 10 / 18 | weapons 50 | — | damage ×0.8, dual +10° |
| `shotgun` | 1 | 0.1 / 3 | weapons 50 | — | 8-ray shells, spread 15° |
| `rifle` | 2 (5 unskilled, req. 40) | 0 / 2 | weapons 60 | −10 | hitscan |
| `hmg` | 0.1 | 6 / 50 | weapons 90 | — | |
| `harpoongun` | 1.75 | 1 / 10 | weapons 30 | 20 | spears stick |
| `harpooncoilrifle` | 1.5 | 0.2 / 5 | weapons 30 | 30 | charge 0.25 s, damage ×1.25 |
| `grenadelauncher` | 0.8 | 1 / 10 | weapons 60 | — | 40 mm grenades (impulse 20) |
| `stungun` | 1 (default) | 0 / 2 | weapons 20 | — | darts stick to characters |
| `assaultrifle` (talent) | 0.24 | 4 / 16 | weapons 50 | — | |
| `autoshotgun` (talent) | 0.45 | 5 / 18 | weapons 75 | — | damage ×0.9 |

### 6.2 Melee

| Weapon | Reload | Structure / item | Impulse | Afflictions |
|---|---|---|---|---|
| `crowbar` | 1 | 8 / 8 | 10 | blunt trauma 10, stun 0.5 |
| `wrench` | 1 | 0 / 2 | 5 | blunt trauma 4, stun 0.2 |
| `screwdriver` | 1 | 0 / 2 | 2 | lacerations 5, bleeding 2, stun 0.05 |
| `divingknife` | 0.75 | 2 / 3 | 2 | lacerations 10, bleeding 10, stun 0.2; sever 0.1 |
| `stunbaton` | 0.95 | — / 1 | 5 | blunt trauma 4, stun 0.2 (battery adds via override/effects) |
| `boardingaxe` (talent) | 1.2 | 15 / 30 | 5 | lacerations 36, bleeding 10, stun 0.5; sever 7.5 |
| `heavywrench` (talent) | 1.1 | 9 / 9 | 15 | blunt trauma 25, stun 1 |
| `toolbox` | 1 | 0 / 1 | 2 | blunt trauma 2, stun 0.6 |

### 6.3 Throwables

Grenades (`fraggrenade`, `stungrenade`, `empgrenade`, `incendiumgrenade`) and explosives
(`c4block`, `uex`, …): throw force 3.5, aim position 35,−10; flares and glow sticks: 2.0.

## 7. Edge cases and errors

- Equipping resets nothing but enforces at least min(reload, 1 s) before the next use.
- An empty gun: the required contained items gate the use; with ammo present but no
  suitable round, the reload still starts and nothing is launched.
- Melee hits on the user's own limbs or the picker are impossible; a second melee weapon
  can't swing while one is swinging.
- Throwables thrown with the cursor on the character go straight up.
- Melee weapons that are broken still run their update (broken update = normal update),
  as do throwables.

## 8. What Abyssal must reproduce exactly vs. may change

Exact: reload formulas, spread formula and pool usage, recoil impulse and torque, the
melee wind-up/swing timings, contact rules and their return values (collide vs ignore),
throw impulse and collision mask changes. May change: crosshair drawing and particles.

## 9. Test plan

Hand-written fixtures: a gun item with a ranged weapon and an item container holding a
magazine (container with rounds, OnUse condition loss), a hitscan round, a character
fixture with skills, a melee item with a body and an attack, a wall, a throwable.

1. **Reload with skill**: rifle numbers of §3.7; dual-wield factor; equip clamp.
2. **Spread**: revolver numbers; pool correlation (weapon and round spread use the same
   entry; the next ray uses the next entry).
3. **Recoil**: impulse −50 × mass on the first round only; torque formula.
4. **Round lookup**: magazine OnUse applied only to sub-items with condition > 0;
   suitable projectile filter by tag.
5. **Melee**: wind-up 16 ticks, swing 16 ticks; refused while winding up; one character
   per swing without multiple hits; wall between user and contact → no hit; OnUse
   applied at impact, not at the swing.
6. **Crowbar damage range** 30.41 px.
7. **Throw**: frag grenade velocities of §5.4; platform collisions off until rest;
   wind-up 24 ticks + 7.
7a. **Fuse**: hand-written grenade fixture with the §5.5 effects: condition 99.98333
   after the pull, explosion after 250 OnActive applications; a second use does not
   re-arm; thrown without a pull → armed, explosion credited to the thrower; inside a
   `detonator`-tagged container → immediate explosion.
8. **Parity (install, `#[ignore]`)**: load vanilla weapon XML and compare §6; in the
   original, log the reload timer and the projectile angle of 100 revolver shots at a
   known skill and compare with the pool sequence.

## Open questions / UNVERIFIED

- Spread pool correlation between weapon and round (§3.4): derived from the read order;
  confirm with a two-machine multiplayer test (clients recompute spread).
- Grenade fuse: resolved from the source (§5.5) except the ±1 tick of the first
  OnActive application.
- Stun baton battery mechanics (attack override vs status effects) — status effect spec.
- Hold poses and the aim source position belong to the character animation spec.

## Ledger notes (to apply)

- `S/Items/Components/Holdable/RangedWeapon.cs` — studying, reference: "Ranged weapon
  data, equip clamp, reload with skill/dual wield/talents, charge, spread formula and
  pool use, recoil impulse and torque, round lookup. (spec: docs/specs/handheld-weapons.md
  §3)"
- `C/Items/Components/Holdable/RangedWeapon.cs` — studying, reference: "Crosshair spread
  circle, charge particles (hooks). (spec: docs/specs/handheld-weapons.md §3.2, §3.6)"
- `S/Items/Components/Holdable/MeleeWeapon.cs` — studying, reference: "Melee data, attack
  override, equip delay, swing start and limb impulses, wind-up/swing timings, contact
  rules, next-tick impact handling, collision restore. (spec:
  docs/specs/handheld-weapons.md §4)"
- `S/Items/Components/Holdable/Throwable.cs` — studying, reference: "Throw states,
  angles, release impulse with downward reduction, flight collision mask. (spec:
  docs/specs/handheld-weapons.md §5)"
- `S/Items/Components/Holdable/Holdable.cs` — add to notes: "Aim/hold pose selection,
  swing noise, disabled-by-ranged-weapon rule as used by weapons. (spec:
  docs/specs/handheld-weapons.md §2)"
- `S/Items/Item.cs` — add to notes: "Generic Use: aim requirement, broken items, required
  contained items, OnUse on success. (spec: docs/specs/handheld-weapons.md §1)"
- `S/StatusEffects/StatusEffect.cs` — add to notes: "`<Use/>` child uses the target item
  with no user and the raw dt; property changes are per second unless disabledeltatime
  (grenade fuse). (spec: docs/specs/handheld-weapons.md §5.5)"

## Implementation status (Abyssal)

Implemented (2026-12-20) from this spec only, in `crates/abyssal-sim/src/sim/weapons/`
(`ranged.rs`, `melee.rs`, `throwable.rs`, `hold.rs`, `item_use.rs`) with the data in
`crates/abyssal-content/src/prefabs/weapons.rs` (`WeaponDefs`: holdables, `RangedWeapon`,
`MeleeWeapon`, `Throwable`, content errors).

- §1 generic use: the character's use (`interaction.md` §10.2) gates every component on
  its `Contained` required items and lets weapon components decide (ranged: §3.3, melee:
  §4.3 returning false, throwable: §5.2); use without a character (`<Use/>`, loaders) in
  `item_use::use_without_character` (a component without a character succeeds unless it
  is a ranged/melee weapon; turrets fire).
- §2: hold/aim pose, equip clamp of the reload timers (`hold::sync_holder`), aim
  requirement, `DisableWhenRangedWeaponEquipped` for throwables. Swing noise and the equip
  rotation are not modelled.
- §3: equip, update (reload countdown, charge), use with skill reload, dual-wield
  penalties, failure roll (OnFailure), spread × the round's current pool value, round
  lookup with sub-container OnUse (§3.5), suitable projectiles, the shot through
  `projectiles.md` §4.1, torque on the round. Degree of success reads the skill store of
  `sim::repair` (`Simulation::set_character_skill`; 0 without one).
- §4: wind-up, swing timings, swing impulses, the weapon's own body during the swing
  (category Projectile), contact rules §4.5 in the step, next-tick impacts with the
  attack, skill roll and OnUse with the target, end of hit.
- §5: throw states and timings, release (drop, own body, speed `ThrowForce` × 3 with the
  downward reduction, Wall/Level mask until rest, thrower's bodies ignored, head and torso
  impulses, OnSecondaryUse with the thrower — the frag grenade's `<Use/>` arms the fuse),
  flight until rest. Fuse and explosion are data (status effects).

Holding (2026-12-20): the approximation of the first implementation is replaced by
`holdable.md` §5–§6 (`weapons/hold/`, status there): hold requests per weapon type,
placement after physics at the solved hand anchor, rotation smoothing, IK of the holding
hands, two-handed items on the left shoulder, swing noise and equip rotation. A shot uses the
rotation of the last placement, so the gun must be raised (aimed) a few ticks before it
points at the cursor. The barrel is the item centre + the rotated `BarrelPos` × scale (y of
`BarrelPos` taken as up, UNVERIFIED). The melee weapon's own swing body follows the placed
item; `SwingPos` is used as written in sim units, which is right (§4.1: no conversion in the
original; vanilla always uses the default 2 m). Damage
modifiers apply to weapon hits (`character-health.md` §5.5.1): armour, penetration
(attack + launcher, 0 without a target limb), deflection of physical projectiles, and
severance of the hit limb (`prosthetics.md` §2.1).

Parity audit package S1 (2026-12-22): one hit per character, wall and item in a swing (the filters' hit lists are
written back after every step), fighting bots pass their team mates (§4.5 step 4), `IgnoreMeleeWeapons`;
a round search triggers nothing on the magazine (§3.5); throws start from the collider's centre, thrown
items change spaces, feel the water and explode where they are; charge particles (`view/weapons.rs`).
Tests: `tests/weapons_parity.rs`.

Not yet (hooks): talents, stats and item quality (their terms are 0), recoil impulse on
the held weapon (held items have no body), crosshair spread circle and charge particles
(the view draws a plain crosshair), bot hints, attack overrides of melee weapons,
melee/throwable OnActive effects beyond the generic item loop, water drag of thrown items,
the hand's angular velocity at release, stun baton battery effects.

Tests: unit tests (`ranged.rs`: revolver spread §3.7, rifle reload, harpoon reload ticks;
`melee.rs`: wind-up and swing 16 ticks; `throwable.rs`: frag grenade speeds §5.4, 24 + 7
ticks), fixture tests `crates/abyssal-sim/tests/weapons.rs` (aimed hitscan gun damages a
dummy, refused without aim, reload 0.5 s, equip clamp; spear 25 m/s), install tests
`tests/weapons_install.rs` (vanilla values of §6, revolver vs crawler in Humpback, thrown
frag grenade fuse).

Spec questions found while implementing:
1. §3.7 harpoon gun: 1.75 s counted down by the single-precision step (1/60 as f32) takes
   **106** ticks, not 105 (same rounding issue as `turrets.md` §15.1). Resolved: §3.7
   now says 106.

**Spec answer (2026-12-20):** `SwingPos` is in sim units (metres) and is used without
conversion or item scale (§4.1); vanilla never sets it, so every swing uses (2, 0) m. The
current code (sim units) is right; no change needed.

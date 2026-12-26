# Turrets (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the turret item
component of the original: its data, barrel geometry, how it is aimed (periscope
signal, auto-operate), the per-tick barrel rotation, charging, the firing sequence
(power check, ammunition search through linked loaders and ammo boxes, battery drain,
reload and bursts), the hand-off of each shot to the projectile, its signals, the
rendering and network hooks, and real values from the vanilla turrets. Projectile flight
and impact are in `projectiles.md`; damage is in `attacks-and-explosions.md`.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§18 says how).

Related: `power.md` (§5.4 batteries directly wired to a device, §6 battery fields),
`game-loop.md` (§3.3 item update, §3.6 status effect timing, §3.7 spawn queue, §4.2
character control, §6.3 signals), `physics.md` (§1.1 units, §2 collision categories,
§6.5 coordinate spaces), `random.md` (§3.3 `Range`), `projectiles.md`,
`attacks-and-explosions.md`, `map-entity-prefabs.md` (item prefabs, component elements,
links), `submarine-format.md` (saved component attributes).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`, `X/` = `Libraries/XNATypes/`.

## Sources

- `S/Items/Components/Turret.cs` (data, rotation, charging, firing, ammo lookup,
  signals, flips, load, server event write, auto-operate)
- `C/Items/Components/Turret.cs` (recoil timer and offset, barrel/rail/charge/spinning
  sprites, crosshair, launch particles and sound, client event read)
- `S/Items/Components/TurretAmmo.cs` (per-ammunition multipliers)
- `S/Items/Components/Machines/Controller.cs` (periscope: cursor → target angle,
  `position_out`, `trigger_out`, deselect signal)
- `S/Items/Components/Power/Powered.cs` (instantaneous battery power helper, directly
  connected batteries)
- `S/Items/Components/ItemComponent.cs` (`DegreeOfSuccess`, default `Use`,
  `ApplyStatusEffects`), `S/Items/Item.cs` (`Use`, `UseItemComponent`)
- `S/Items/Components/ItemContainer.cs` (required contained items; only as ammo loading)
- `S/Map/Submarine.cs` (`PickBody` ray helper)
- `S/Networking/NetConfig.cs` (velocity caps)
- `L/Utils/MathUtils.cs` (`EaseIn`, angle helpers), `X/MathHelper.cs` (`WrapAngle`,
  `Lerp` — MIT)
- `S/Characters/SkillSettings.cs` (turret skill gain)
- Install data: `Content/Items/Weapons/{coilgun,railgun,chaingun,pulselaser,flakcannon,depthcharge,turrethardpoint}.xml`,
  `Content/Items/Electricity/poweritems.xml` (battery, supercapacitor),
  `Content/SkillSettings.xml`

## 1. Overview and tick stages

A turret is a powered item component (it inherits the powered fields of `power.md` §2.2)
that is always active: its update runs every tick (§3.3 of `game-loop.md`), even
without power. It does not draw grid power; each shot takes energy directly from the
batteries wired to its power input (§10).

| Part | Tick stage (`TickSet`) | Notes |
|---|---|---|
| Barrel rotation, reload countdown, charge, user timers, `position_out`, auto-operate (incl. its shots) | `Items` | the turret's own update, item list order |
| Target angle from a periscope (`position_in`) | `Characters` | the periscope's secondary use runs in character control and sends the signal synchronously |
| Firing from a periscope (`trigger_in`) | `Characters` | periscope use → `trigger_out` → turret, same stage |
| Firing from a circuit or another item | stage of the sender | usually `Items` (signals are synchronous, `game-loop.md` §6.3) |
| Bots firing | `Characters` | the bot presses the shoot input; the periscope does the rest (AI spec) |
| Ammo spawned by ammo boxes | `SpawnQueue` | status-effect spawns are queued (`game-loop.md` §3.7) |
| Projectile flight, collisions | `Physics`, then `Items` next tick | `projectiles.md` |
| Recoil animation, sprites, particles, sounds | client draw / client update | rendering hooks, §13 |

## 2. Data

### 2.1 Turret attributes (XML `<Turret>`)

Angles in XML are degrees. Instance values (`submarine-format.md` §3.3.2):
- **Read**: when a sub or save loads, **every** attribute of the saved `<Turret>` element
  that names a turret property is applied, whether the property is flagged saveable or not
  (the component loader does not look at that flag). Exception: when "use prefab values"
  applies (`submarine-format.md` §3.3 step 9) only `BaseRotation` and `RotationLimits`
  (marked "always use instance values") are applied. So a saved `Reload`, `RecoilDistance`,
  `Spread`, `BarrelPos`, … replaces the prefab value for that instance.
- **Written** (column below): "always" = editable properties, written on every save even
  when equal to the default; "≠ default" = saveable, non-editable properties, written only
  when they differ from the property default; "no" = never written (a value can still
  come from a hand-edited or modded sub and is then read).
- Vanilla subs therefore carry `Reload`, `ShotsPerBurst`, `DelayBetweenBursts`,
  `LaunchImpulse`, `Spread`, `MaxChargeTime`, `BarrelPos`, `FiringOffset`, the spring and
  rotation speed values, `RecoilDistance`, `RecoilTime`, `RetractionDelay`,
  `RetractionDurationMultiplier`, `SpinningBarrelDistance`, … on every turret saved by a
  recent editor (older subs lack the newer ones). Some differ from the current prefabs and
  win: R-29 `flakcannon` `Reload="1.7"` (prefab 2); searchlights `Reload="1000"` (Humpback,
  R-29, Azimuth, …) or `"1E+09"` (prefab 999999999); Humpback `railgun` `RecoilDistance="100"`,
  coilguns `"50"`, `turrethardpoint` and searchlight `"0"` (equal to their prefabs).

| Attribute | Default | Written | Meaning |
|---|---|---|---|
| `Reload` | 5.0 | always | Seconds between shots (editable 0…1000). |
| `ReloadWhenOutOfPower` | 0 | no | Reload imposed when a shot fails for lack of power. |
| `ShotsPerBurst` | 1 | always | Shots before the burst delay is added (editable 1…100). |
| `DelayBetweenBursts` | 0 | always | Extra reload added after each completed burst. |
| `ProjectileCount` | 1 | no | Launch iterations per trigger (§7.3). |
| `LaunchImpulse` | 0 | always | Added to the projectile's own launch impulse. |
| `Spread` | 0 | always | Degrees; random spread of the firing angle (§8). |
| `DamageMultiplier` | 1 | no | Multiplies the projectile's attack (§8). |
| `MaxChargeTime` | 0 | always | Seconds of charging before a shot is allowed (§6). |
| `SingleChargedShot` | false | no | The charge drains after each shot (§6). |
| `FiringRotationSpeedModifier` | 1 | no | Rotation speed factor at full charge (§5). |
| `RotationLimits` | "0,0" | always (always read) | Min and max barrel angle, degrees (§3.4). |
| `BaseRotation` | 0 | ≠ default (always read) | The item's rotation in degrees (reads/writes the item rotation). |
| `BarrelPos` | "0,0" | always | Barrel pivot, pixels from the base sprite's top-left corner. |
| `FiringOffset` | "0,0" | always | Spawn offset from the barrel pivot, pixels, barrel frame (§3.2). |
| `AlternatingFiringOffset` | false | always | Mirror the offset's x on every shot. |
| `FixedFiringPos` | "0,0" | no | If the attribute is **present**, shots spawn here and fly along the base rotation instead of the barrel (§3.3). |
| `SpringStiffnessLowSkill` / `HighSkill` | 5 / 2 | always | Spring constant of the aiming (§5). |
| `SpringDampingLowSkill` / `HighSkill` | 50 / 10 | always | Damping of the aiming. |
| `RotationSpeedLowSkill` / `HighSkill` | 1 / 5 | always | Max barrel angular speed, rad/s. |
| `LaunchWithoutProjectile` | false | no | Fire (effects, animation) without ammunition. |
| `LaunchWithoutRequiredItemsInLoaders` | true | no | §7.2. |
| `MaxActiveProjectiles` | −1 | no | Refuse to fire while this many own projectiles are active (−1 = no limit). |
| `AIMaxActiveProjectiles` | −1 | ≠ default | Same limit for bots only. |
| `AIRange` | 3500 | no | Pixels; auto-operate/bot shooting range. |
| `MaxAngleOffset` | 10 | no | Degrees; bot aiming tolerance, clamped to [0, 180]. |
| `AICurrentTargetPriorityMultiplier` | 1.1 | no | Bot preference for the current target. |
| `AIKeepAimingWhenProjectilesActive`, `AIMinAimDistance` (−1) | false, −1 | no | Bot hints (AI spec). |
| `AutoOperate` | false | always | Turret aims and fires by itself (§12). |
| `AllowAutoOperateWithWiring` | false | always | Whether the auto-operate inputs work (§11). |
| `RandomAimAmount`, `RandomAimMinTime`, `RandomAimMaxTime` | 0 | always | Auto-operate random aim (degrees, seconds). |
| `RandomMovement`, `AimDelay` | false | always | Auto-operate idle movement / random aim enable. |
| `TargetCharacters`, `TargetMonsters`, `TargetHumans`, `TargetSubmarines`, `TargetItems` | true | always | Auto-operate target classes. |
| `FriendlyTag` | "" | always | Group or species the auto-operate ignores. |
| `FriendlyTeamType` | `OwnSub` | always | `OwnSub`, `Team1`, `Team2`, `FriendlyNPC`, `NoneTeam`. Legacy `FriendlyTeam` attribute: `None`→`OwnSub`, other names map 1:1. |
| `HudTint` | "0,0,0,0" | always | Client screen tint while operated. |
| `PowerConsumption` (from powered) | 0 | always | **Energy cost of one shot** (§10), not a continuous draw. |

Attributes used only by the client drawing (§13); all are read from the sub like the
others: `RecoilTime` (0.1 s), `RetractionDelay` (0 s), `RetractionDurationMultiplier` (1)
(shared properties, editable → always written), `RecoilDistance` (0, pixels) and
`SpinningBarrelDistance` (0) (client-defined properties, editable → always written by the
client editor), `ShowChargeIndicator`, `ShowProjectileIndicator`,
`HideBarrelWhenBroken`, `UseFiringOffsetForMuzzleFlash`, `ChargeSoundWindupPitchSlide`,
crosshair sprites.

Child elements: `BarrelSprite`, `RailSprite`, `BarrelSpriteBroken`, `RailSpriteBroken`,
`ChargeSprite`, `SpinningBarrelSprite` (`spriteamount` copies). A barrel or rail sprite
that has `ChargeOffset`, `chargetarget` (legacy name of the same offset) or
`ChargeRotation` is also a charge sprite (§13). Status effects, sounds, particle
emitters, light components and required skills come from the generic item component.

The constructor sets the item as shootable and not requiring aim, and reads the tag
`slowturret` (bot target priorities use the "slow turret" variant, §12).

### 2.2 Turret ammunition (`<TurretAmmo>` on an ammo item)

Attached to the item the turret would fire next (§9.2); it changes the turret only for
that shot and never edits the turret's stored values, so multipliers stack with upgrades
and talents.

| Attribute | Default | Effect |
|---|---|---|
| `ReloadMultiplier` | 1 | × reload of the shot (§8.1). |
| `MaxChargeTimeMultiplier` | 1 | × max charge time (§6). |
| `PowerConsumptionMultiplier` | 1 | × energy per shot (§10). |
| `StructureFixAmountMultiplier`, `Discharge*Multiplier` | 1 | For turrets driving a repair tool or an electrical discharger (later specs). |

Children `ParticleEmitterColor id color`, `LightColor id color`, `Line color
widthmultiplier lineparticle`, `Discharge …`, `HitStatusEffect` are visual or belong to
the repair-tool / discharger specs. A `ParticleEmitterColor` or `LightColor` without an
`id` is a content error (reported, skipped).

### 2.3 Runtime state

Barrel rotation, target rotation, angular velocity (rad/s), reload timer, last applied
reload, burst shot counter, charge time, "trying to charge" flag, charging state
(inactive / winding up / winding down), failed launch attempts, current loader index,
alternating-offset flip flag, list of active projectiles fired by this turret, last
projectile, last launched ammo, user and its two timers, auto-operate timers, flags for
position signals. None of these are saved; after loading, target rotation = barrel
rotation = middle of the limits (§3.4).

## 3. Geometry

### 3.1 Angle convention

Turret angles are measured **clockwise** in the Y-up world: the direction of angle θ is
(cos θ, −sin θ). So 0° points right, 90° down, 180° left, 270° up. The physics body
angle of a shot is therefore −θ (counter-clockwise sim convention, `physics.md` §1.1).
Vanilla limits "180,360" cover the upper half circle; "90,90" (depth charge tube) is a
fixed downward tube.

### 3.2 Barrel position and firing position

- **Transformed barrel position** (pixels, relative to the item's rect top-left, Y down):
  the `BarrelPos` × item scale, rotated about the rect centre (half width, half height)
  by the item rotation. Recomputed when the item rotation or scale changes (checked at
  the start of every update and draw, compared "nearly equal") and after flips/loads.
- **Barrel firing position** (world pixels): x = rect left + transformed barrel x +
  offset x; y = rect top − transformed barrel y + offset y, where the offset is
  `FiringOffset` (x mirrored when the alternating flag is set) turned into
  (−offset.y, −offset.x) × item scale and rotated by −barrel rotation. With a zero
  offset this is the pivot; vanilla offsets have a negative y, which puts the spawn
  point along the barrel (e.g. coilgun "0,−190" = 190 px × scale along the barrel).
- The pivot itself (no offset) is what the periscope aims from (§4.1).

### 3.3 Fixed firing position

When the `FixedFiringPos` attribute exists in the XML (even "0,0"), shots spawn at that
point (transformed like the barrel pivot, no offset) and fly along the **fixed firing
rotation** = item rotation (radians) − π/2, ignoring the barrel. Otherwise the firing
rotation is the barrel rotation.

### 3.4 Rotation limits

Stored in radians; the XML/editor value is in degrees. Setting the limits:
1. Convert both to radians. A limit counts as "modified" when it differs from the stored
   one by more than 0.02 rad.
2. If only the minimum changed, clamp it to [max − 2π, max]; if only the maximum
   changed, clamp it to [min, min + 2π] (keeps the range ≤ 360°).
3. Store both, then set the barrel rotation to the middle (min + max)/2 and turn child
   lights with it (§13).

Loading: the component element's `rotationlimits` (if present) and `baserotation` (else
the item element's `rotation`, else current) are remembered and applied when the map has
loaded, after which target rotation := barrel rotation.

### 3.5 Flips

- **Horizontal flip**: unless the range is the full circle (min ≈ 0 and max ≈ 2π),
  mirror both limits about 90° (θ → π − θ), swap them, mirror the barrel x
  (rect width ÷ scale − x), add 2π to both until the minimum is ≥ 0, and set barrel and
  target rotation to the middle. The fixed firing x is set to rect width ÷ scale −
  **barrel** x (derived; looks like an original slip, reproduce it).
- **Vertical flip**: base rotation := wrap₀..₂π(180° − base rotation); unless full
  circle, negate both limits, swap, add 2π until min ≥ 0, barrel and target to the
  middle.
- When the item is loaded flipped and no base rotation was stored, the flips are applied
  once after the item has loaded.

## 4. Aiming inputs

### 4.1 Periscope (signal `position_in`)

A periscope (`Controller` with a `position_out` connection) held by a character with
the secondary-use input (aim) computes, every time its secondary use runs (character
control, `Characters` stage):
- the focus target: the first recipient of its `position_out` signal (searched from the
  last recipient backwards, then recursively through connection panels) whose item has
  `FocusOnSelected`, condition > 0 and is not a power connection;
- the angle from the focus target's **barrel pivot** (if it has a turret, else its rect
  centre) to the character's cursor, with y negated and wrapped to [0, 2π), sent as a
  string in degrees (invariant culture, general format) on `position_out` with the
  character as sender. Without a focus target the angle is taken from the periscope
  itself and nothing is sent until there is one.
- When the character deselects the periscope (and it has power), it sends its last angle
  once more with **no sender**.

Turret reception of `position_in`: parse the value as a float (invariant culture);
ignore it if not a number or not finite; target rotation := value in radians; mark the
turret active and "received a position signal this tick"; the user becomes the signal's
sender (none when the periscope was deselected). A periscope without power
(voltage < min voltage when it requires power) sends nothing.

### 4.2 Users

Setting a non-empty user starts two timers: 1 s "active use" and 10 s "user". Every
turret update counts both down (unless the user was removed, which clears the user):
when the active-use timer expires the turret is no longer "actively used"; when the user
timer expires the user is cleared. The turret is **actively used** while it has a user
and the active-use flag is set. The user decides the aiming skill (§5), talents (§8,
§10) and the attacker credited for the shot.

### 4.3 Other aim sources

- Auto-operate (§12) writes the target rotation itself.
- Bot gunners aim through the periscope like players (their AI moves the cursor; AI
  spec). Bot behaviour (`CrewAIOperate`) is out of scope here.
- **[client]** The server's turret event sets the target rotation unless the local
  player is the user (§14).

## 5. Barrel rotation (every update)

Skipped entirely (after charging, §6) when min ≈ max (fixed turrets): no rotation, no
skill gain and **no auto-operate**.

1. **Clamp the target**: d := wrap(target − middle) (wrap to (−π, π]); if |d| > half
   range, target := min when d < 0, else max (by the sign of d, not by nearest limit).
2. **Skill**: s := 0.5 without a user, else the user's degree of success (§5.1); if
   s < 0.5 then s := s². Spring stiffness k, damping c and max speed v are the low/high
   skill values interpolated linearly by s (unclamped: s > 1 extrapolates).
3. **Charge slowdown**: if the max charge time is > 0, v × lerp(1, firing rotation speed
   modifier, ease-in(charge ÷ max charge)), where ease-in(t) = 1 − cos(t·π/2).
4. **Skill gain** (if the user has character info and either there is no campaign or the
   level is not a friendly outpost): weapons skill gain of
   `SkillIncreasePerSecondWhenOperatingTurret` × dt (vanilla 0.1; the character spec
   divides it by the current skill).
5. **Path choice**: e := wrap(target − barrel). If the range is less than 2π, avoid
   crossing the forbidden arc: let m := wrap(barrel − middle); if the target is closer
   (by wrapped distance) to the max limit than to the min, the barrel is on the min side
   (m < 0) and e < 0, then e += 2π; symmetrically, if closer to the min, m > 0 and e > 0,
   then e −= 2π.
6. **Spring**: ω += (e·k − ω·c)·dt; clamp ω to [−v, v]; barrel += ω·dt.
7. **Bounce at limits**: with m recomputed, if m < −half range: barrel := min,
   ω := −0.5·ω; if m > half range: barrel := max, ω := −0.5·ω.
8. Count down the auto-operate target-search timer; turn child lights (§13); if
   auto-operate is on and the turret is not actively used, run §12.

dt is the tick step (1/60 s). All arithmetic in single precision.

### 5.1 Degree of success

Average over the component's required skills of (character skill − required level),
then (average + 100) ÷ 200. Not clamped: 0.5 = exactly the requirement, 1.0 = 100 points
above, 0 = 100 below. A component without required skills gives 1.0. Vanilla turrets
require weapons 50 (the depth charge tube has none).

### 5.2 Worked example: skilled coilgun gunner

Coilgun: k 2→50, c 0.5→10, v 1→8 rad/s (low→high). Gunner weapons 50 → s = 0.5 →
k = 26, c = 5.25, v = 4.5 rad/s. Barrel at 270°, target 300°, ω = 0, float32:

| Tick | ω (rad/s) | barrel (rad) | barrel (°) |
|---|---|---|---|
| 1 | 0.226893 | 4.716170 | 270.217 |
| 2 | 0.432294 | 4.723375 | 270.629 |
| 3 | 0.616600 | 4.733652 | 271.218 |

Unskilled gunner (weapons 0): s = 0.25 → 0.0625 → k = 5, c = 1.09375, v = 1.4375 rad/s.
No user (circuit-driven): same as s = 0.5.

## 6. Charging

Max charge = `MaxChargeTime` × the active ammo's charge multiplier (0 when the max
charge time is ≤ 0). Each update, after counting the reload down and processing users:
- With `SingleChargedShot` and reload > 0: the charge is set from the reload instead:
  max charge × (reload ÷ R − 0.5) clamped to [0, max charge], where R = the last applied
  reload if > 0, else `Reload` (and charge 0 if R ≤ 0). So it drains during the first
  half of the reload and stays 0 afterwards.
- Otherwise: charge += dt while something tried to fire this tick (§7 sets the flag
  even when the shot is refused), else charge −= dt; charging up is multiplied by
  1 + the user's `TurretChargeSpeed` stat; clamp to [0, max charge]. The flag is then
  cleared.
- State: inactive when charge = 0; winding down when it decreased; else winding up
  (also when full), and while winding up the turret's **OnSecondaryUse** effects apply
  every tick (with the user).

Firing requires charge ≥ max charge (§7.1), so a charged turret must be "held" for the
whole charge time; the shot does not reset the charge (except single-charged shots
through the reload rule above).

## 7. Firing (`TryLaunch`)

Entry points: the item's use (`trigger_in` signal, §11; a character using it directly if
it is character-usable), auto-operate (§12, may ignore power). A re-entrancy guard makes
a use that happens while a use is already running fail (status effects that use the
turret again).

### 7.1 Preconditions (in order; a failure returns "not fired")

1. Set "trying to charge" (§6).
2. **[client]** Multiplayer clients never fire on their own; they wait for the server
   event (§14).
3. Charge ≥ max charge.
4. Reload ≤ 0.
5. Max active projectiles not reached (when ≥ 0).
6. Unless power is ignored: enough instantaneous battery power (§10). If not, reload :=
   max(reload, `ReloadWhenOutOfPower`) and stop. **[client]** low-power flash and sound
   for the local user.

### 7.2 Per launch iteration (`ProjectileCount` times)

1. Find loaded projectiles (§9.1).
2. **Found**: the container of the first projectile (an ammo box or a loader), if it is
   not the turret itself, is **used** with no user (the turret's user is passed only for
   "on used" notifications). This runs its OnUse effects (ammo boxes spawn the next round
   and lose condition, §9.3).
3. **Not found**: try the linked items in loader order starting at the current loader
   index (only items whose link is allowed by the turret prefab): a linked item with
   condition ≤ 0 marks "loader broken" and is skipped; otherwise, if it has an item
   container, check whether it holds its required contained items (this updates the
   "linked loaders are missing required items" flag, which starts true and only turns
   false here), use it, search again (§9.1), and stop at the first one that yields
   projectiles. Then do the same with the turret item itself (if it has a container).
4. If there are no projectiles and launching without projectiles is off, or the "missing
   required items" flag is set and `LaunchWithoutRequiredItemsInLoaders` is off: count a
   failed attempt and return "not fired". (Coilgun boxes spawn their round through a
   queued spawn, so the first trigger on a fresh box always fails and the next tick
   fires; **[client]** the "no ammo"/"loader broken" flash appears only after more than
   20 failed attempts.)
5. Reset the failed-attempt counter; record the last fired time (unpaused total time).
6. **Tinkering**: for every linked item (allowed links) with a repairable component that
   is being tinkered and the tag `turretammosource`, take its tinkering strength (the
   last one found wins; 0 if none).
7. **Battery drain** (unless power is ignored), §10.2.
8. The first projectile is "the launched one"; if it sits in a container with a
   repairable component, that component's last active time := total time + 1 s
   (deterioration hook).
9. If there is a launched projectile or launching without projectiles is allowed:
   - if the new projectile has a rope and the previous projectile's rope snaps when the
     weapon fires again, snap it;
   - launch **every** projectile found in step 1/3 (§8) — an ammo box that already holds
     several rounds launches them all — or launch "nothing" once (§8, no projectile);
   - the item's AI target sound range := its max sound range;
   - shift the items in the projectile's former container down (§9.4);
   - advance the current loader index by one (modulo the number of links), if any.
10. After the loop: last projectile := the launched one. **[server]** log line.
11. Return "fired" (also when `ProjectileCount` is 0).

Note: the "missing required items" flag stays true when projectiles were already found
in step 1, so a turret with `LaunchWithoutRequiredItemsInLoaders="false"` refuses to fire
rounds that were already loaded (derived; vanilla never sets it).

## 8. Launching one shot

1. Remember the active turret ammo (§9.2) as "last launched ammo" before anything moves.
2. **Reload** := `Reload` × ammo reload multiplier; with `ShotsPerBurst` > 1, count the
   shot and, when the count reaches the burst size, add `DelayBetweenBursts` and reset
   the count; divide by 1 + tinkering strength × 0.2; with a user, divide by 1 + the
   user's `TurretAttackSpeed` stat. Store it as the last applied reload.
3. **[server]** Queue a turret launch event (§14).
4. If there is a projectile item:
   1. Toggle the alternating offset flag (if enabled) — before computing the position.
   2. Drop it from its container without moving it; set its body direction to +1,
      reset its dynamics, enable the body.
   3. Spread angle := radians(`Spread`) × `Range(−0.5, 0.5)` on the **unsynced** stream
      (`random.md` §3.3; clients compute their own value, visual only).
   4. Spawn position := the firing position (§3.2/§3.3) in sim units. A ray from the
      turret item's world position to it, against **Wall**-category fixtures (start
      inside a fixture counts), ignoring the turret's own submarine body: if it hits, the
      spawn moves to the hit point (prevents spawning inside another submarine docked or
      touching the barrel).
   5. Set the projectile transform: position = spawn, body angle = −(firing rotation) +
      spread (or the server-sent rotation on clients, §14); refresh its transform and
      submarine from the body.
   6. Projectile hand-off: add to the active projectile list; estimate the projectile
      speed for bot aim-ahead (§12.3); launcher := this turret item; attacker and user
      := the turret's user; the projectile attack's damage multiplier := turret
      `DamageMultiplier` + 0.2 × tinkering strength; then call the projectile's launch
      with this turret's `LaunchImpulse` as an extra impulse (`projectiles.md` §4.3,
      which adds the projectile's own spread and impulse spread).
   7. If the turret item has a trigger component, the projectile ignores the trigger's
      body. A rope on the projectile is attached between turret and projectile. User
      := the turret's user again.
   8. **Inherit the submarine's velocity**: if the turret is on a submarine and the
      projectile has a body, v_sum := sub body velocity + projectile velocity; it is
      applied only when |v_sum|² < 64² × 0.9 (i.e. |v_sum| < 60.72 m/s). Projectiles
      already launched at the 60.8 m/s cap therefore do **not** inherit the sub's
      velocity unless the sub moves against them.
   9. Remove the projectile from its container (if still inside).
5. Mark the component as used this tick.
6. Apply the turret's **OnUse** effects with dt = 1 when `Reload` > 0 (an instantaneous
   event), else dt = the tick step; with the user. Vanilla turrets carry a "recoil
   explosion" here that only shakes the camera and flashes (see
   `attacks-and-explosions.md` §9.6).
7. **[client]** Launch hook: recoil timer, OnUse sound, launch particles at the firing
   position along the firing direction, coloured by the last launched ammo (§13).

**Double OnUse on sender-less triggers** (derived from the source; certain). A
`trigger_in` signal first goes through the item's generic use with the signal's sender
as user, and the generic use applies the component's OnUse effects again (dt = tick
step) whenever the component reports success. Every vanilla turret is **not**
character-usable, so:

| `trigger_in` sender | Generic use | Direct fire (§11) | OnUse applications per shot |
|---|---|---|---|
| a character (periscope `trigger_out`, a button pressed by someone) | refused (component not character-usable) | yes | 1 (dt = 1) |
| none (signal produced by a circuit with no character origin) | fires | no | 2 (dt = 1, then dt = tick step) |

So a circuit-fired vanilla turret runs its OnUse "recoil explosion" twice per shot
(camera shake, flash and sounds twice; the explosion has no damage). Which circuit
signals carry no sender is defined by the signal spec. A character-usable modded turret
gets two applications with any sender. Parity check: wire an oscillator to a coilgun in
the original and count OnUse sound instances per shot.

## 9. Ammunition lookup

### 9.1 Loaded projectiles

Search order: the turret item itself, then each linked item in loader order (starting at
the current loader index, allowed links only, items only). For one container:
- Skip it if its condition ≤ 0.
- Walk its contained items in inventory order. The first item that is itself a
  projectile with a body is the result (one item) and the search ends.
- An item that is not a projectile: collect every projectile-with-body **inside** it
  (one level deep, e.g. bolts inside an ammo box). If anything was collected, or this
  item's condition is > 0, stop searching (also stop the outer loader search: an ammo
  box with condition left but no round yet blocks later loaders).
For the turret itself, a result is kept but the loaders are searched in addition only if
nothing was found; a loader that yields projectiles or says "stop" ends the search.

### 9.2 Active ammunition (for multipliers)

The item whose `TurretAmmo` applies: in the turret itself, the first contained item that
is a projectile or holds a projectile; otherwise, in the linked loaders in order, the
first contained item that is a projectile, holds a projectile, or has condition > 0
(an ammo box with rounds left). Containers with condition ≤ 0 are skipped. Returns its
`TurretAmmo`, if any.

### 9.3 Ammo boxes and loaders (vanilla mechanism, data-driven)

- A loader (e.g. `coilgunloader`, item container capacity 1, accepts `coilgunammo`)
  has an OnUse effect on its contained item that **uses** it (only when the required
  contained item is present).
- An ammo box (e.g. `coilgunammobox`, container capacity 2, accepts `coilgunbolt`) has
  two OnUse effects with delta time disabled: condition −0.5 when a bolt is inside, and
  "spawn one `coilgunbolt` into own inventory" when condition > 0. 100 ÷ 0.5 = 200
  shots per box.
- Sequence with a fresh box: trigger 1 finds nothing → uses the loader → the box spawns
  a bolt (queued) → not fired. Next trigger: the bolt is found inside the box → the box
  is used (−0.5, spawns the next bolt) → the bolt is launched. The empty box (condition 0)
  stops spawning; with no bolt inside it is not counted as "active ammo" any more.
- Railgun shells sit directly in the loader; the loader is used on every shot (its own
  OnUse effects, if any).

### 9.4 Shifting items

After launching from a container, repeatedly move each item in slots 1…capacity−1 one
slot down when that slot can take it (no swapping, no combining, network event), until a
pass moves nothing. Keeps multi-slot loaders packed towards slot 0.

## 10. Power

### 10.1 Rules

- The turret's current power consumption on the grid is always **0** (it never loads
  the grid). Its voltage is never read by the turret.
- **Energy per shot** P := powered `PowerConsumption` × active ammo power multiplier,
  divided by 1 + the user's `TurretPowerCostReduction` stat (with a user).
- **Has power to shoot** := the instantaneous battery power of the batteries directly
  wired to the power input (`power.md` §5.4: Σ min(charge × 3600, max output ÷ 60) over
  battery outputs with condition > 0 and output enabled) ≥ P.

### 10.2 Battery drain (per launch iteration)

Needed := P ÷ (1 + tinkering strength × 0.2). Take the directly wired batteries with
output enabled, charge > 0.0001 and max output > 0.0001 (re-evaluated every round).
While needed > 0.0001 and such batteries exist: share := needed ÷ count, limited to the
smallest min(charge × 3600, max output) among them (note: **no ÷ 60 here**, unlike the
check); every battery loses share ÷ 3600 charge (setter clamps at 0) and needed −= share
per battery. **[server]** each touched battery queues its network event every round.

### 10.3 Worked examples

Supercapacitor: capacity 20, max output 20 000 000. Battery: capacity 2000, max output
1000.

- Coilgun (P = 1000) on one full supercapacitor: available = min(72 000, 333 333.3) =
  72 000 ≥ 1000 → fires; share = min(1000, 72 000) → charge −0.27778 → 72 shots per full
  supercapacitor.
- Railgun (P = 20 000) on one supercapacitor: −5.5556 per shot; after 3 shots charge =
  3.3333 → available 12 000 < 20 000 → refuses (reload ≥ `ReloadWhenOutOfPower` = 0).
- Coilgun on one plain battery only: available = min(7.2 M, 16.67) = 16.67 < 1000 → never
  fires. With a supercapacitor and a battery both wired directly: the check passes
  (72 000 + 16.67); the drain takes share = min(500, min(72 000, 1000)) = 500 from
  each, so the battery loses 0.1389 charge per shot as well.

## 11. Signals

Inputs (vanilla connection panels: `power_in`, `position_in`, `trigger_in`,
`toggle_light`, `set_light`, `set_auto_operate`, `toggle_auto_operate`):

| Input | Behaviour |
|---|---|
| `position_in` | §4.1. |
| `trigger_in` | Value "0" ignored. Otherwise use the item (step dt, sender as user); user := sender. If the component is not character-usable and the sender is a character, the generic use refuses, so the turret fires directly with the sender as user (vanilla turrets are not character-usable, so periscope shots always take this path). |
| `toggle_light` | Non-"0": toggle every child light. |
| `set_light` | Lights on iff value ≠ "0". |
| `set_auto_operate` | Only if allowed by wiring: auto-operate := value ≠ "0". |
| `toggle_auto_operate` | Only if allowed: non-"0" toggles auto-operate. |

When the map loads outside the editor and wiring of auto-operate is not allowed, the two
auto-operate connections are **removed** from the connection panel if no wire is
attached to them.

Output: every update sends the barrel rotation in **whole degrees** (truncated towards
zero, as text) on `position_out` (vanilla turrets have no such connection; mods may).

## 12. Auto-operate (summary; details to the AI spec)

Runs in the turret's update when enabled and not actively used (also callable by other
code with "ignore power", friendly tag and "ignore team" options).

1. User := none. Unless power is ignored, stop if there is not enough power to shoot.
   Set active. Friendly tag defaults to `FriendlyTag`. Clients stop here.
2. **[server]** When a target-rotation change is pending, send a turret event at most
   every 0.25 s.
3. Wait timer > 0 → count down and stop.
4. Target search (squared distances, `AIRange` as shoot distance): characters (valid,
   priority > 0 from the character's turret or slow-turret priority, friendly and team
   filters, within range, within the aiming arc; a lower dist ÷ priority wins; the
   current target's priority × 10 while winding up, else × the current-target
   multiplier), then turret-target items (similar, plus each prefab's max targeting
   distance), then submarines (closest non-friendly, non-respawn sub within 10 000 px,
   then its closest hull within shoot distance, no arc check).
5. No target and random movement: wait 0 s with probability 0.98 else 1–2 s (unsynced
   draws), target := a random angle between the limits, pending update, stop.
6. Aim delay with random aim: every random interval (`RandomAimMinTime`…`Max`), wait
   0.25–1 s and offset the target by ±`RandomAimAmount`°.
7. Aim: target rotation := wrap₀..₂π(angle to the target); pending update when it moved
   by > 0.1 rad.
8. Fire gate: for hulls, the firing line (range `AIRange`) must cross the hull rect
   (and with a user, no friendly crew in that hull); otherwise the target must be in the
   arc and the barrel within `MaxAngleOffset` (× 2 while charging with a rotation speed
   modifier > 0). Line of sight rays (walls, characters, items, level, projectiles;
   ignoring the turret's own parts, other turrets, own projectiles, hulls and
   non-colliding fixtures) are cast at most every **0.5 s** and cached; for targets in a
   sub the ray is also cast in that sub's space. Fire (§7) if nothing unfriendly blocks.

### 12.3 Aim-ahead speed (bot hook)

For non-hitscan projectiles the turret stores (projectile impulse + turret impulse) ÷
projectile mass, clamped to [20, 64] m/s, in pixels/s. Note the physical launch speed is
the impulse itself (the impulse is scaled by mass, `projectiles.md` §5), so this estimate
differs from the real speed for masses ≠ 1 (derived; reproduce for bot parity). Bots aim
ahead by at most 10 (unit as in the AI spec).

## 13. Rendering hooks (client)

- **Barrel sprite**: drawn at the barrel pivot (world → screen), rotation = barrel
  rotation + π/2, item scale, depth = item depth + (sprite depth − base sprite depth);
  broken variant when condition ≤ 0 (hidden entirely if `HideBarrelWhenBroken`). The
  rail sprite uses the same rotation; it is not offset by recoil.
- **Recoil**: on launch, recoil timer := retraction time = max(`Reload` ×
  `RetractionDurationMultiplier`, `RecoilTime`) (÷ (1 + user `TurretAttackSpeed`)); it
  counts down every update (also when broken). Offset distance r (pixels): with
  t := timer, D := retraction time − recoil time: t ≥ D → r = distance × (1 − (t − D) ÷
  recoil time) (moving back); t ≤ D − retraction delay → r = distance × t ÷ (D −
  retraction delay) (returning); between → full distance. The barrel is drawn at pivot −
  unit(firing rotation) × r × scale.
- **Charge sprites**: rotation = firing rotation + π/2, interpolated towards + their
  charge rotation by charge ratio; offset = charge offset × ratio × scale rotated by that
  rotation; drawn at pivot − (recoil, if it is the barrel sprite) − offset.
- **Spinning barrels** (chaingun, settled 2026-12-22): every `<SpinningBarrelSprite>` is repeated `spriteamount`
  times (default 1). Common turn (degrees): += 360 × charge ratio × 3 × dt, mod 360, every update. Barrel i of
  n is at a = (360 × i ÷ n + turn) mod 360. With t = |a − 180| ÷ 180 it is drawn at the pivot minus smoothstep(t) ×
  `SpinningBarrelDistance` × scale along the sprite's x axis (barrel rotation + π/2, no recoil);
  depth = item depth + (sprite − base sprite) + 0.001 for a ≤ 180 (behind); colour = sprite colour lerped by 0.8 to a grey
  between black and (128, 128, 128) at |(a + 90) mod 360 − 180| ÷ 180. Hidden like the barrel when broken.
- **Charge particles** (`<ParticleEmitterCharge>`): only while winding up, every update, at the firing position, angle and
  rotation as for the launch, size × clamp(charge ratio, 0.1, 1), colour = the active ammunition's colour for
  the emitter's `id`, else the emitter's own. When the barrel sprite has a charge movement, the position is first
  turned about the pivot by the charge rotation × ratio, then moved by the charge offset, like the sprite.
- **Ammunition colours** (`<TurretAmmo><ParticleEmitterColor id color>`): replace the colour of the turret's emitters with
  that `id`; launch particles use the last launched ammunition (§8 step 1).
- **Lights**: child light components (whose parent is the turret) are detached from the
  turret's active state, rotated with the barrel (light rotation = barrel rotation − item
  rotation; light source rotation = −barrel rotation) and get × 10 priority.
- **Crosshair** (operated turret): drawn along the barrel at the cursor's distance,
  dimmed to 20 % unless ready: reload ≤ 0, the directly wired batteries **charged**
  (battery charge, not the wind-up charge of §6), the projectile limit not reached and at
  least one item in the turret's own or linked containers (`turret-hud.md` §9); the cursor
  is hidden.
- **Particles/sound** on launch at the firing position, angle −firing rotation. They are
  not attached to the barrel: no parent entity (`particles.md` §6.2), so a muzzle flash
  stays where it was emitted for its lifetime while the barrel turns on (vanilla
  `muzzleflashcoilgun`: 0.35 s, 50–100 px/s along the shot).
  - Timing in the original (derived from §1 and `game-loop.md` §2): a periscope shot runs
    in the character stage, before the item stage turns the barrel, and the frame is
    drawn after the whole tick. So the particles start at the barrel pose of the
    previous tick: one tick's rotation (ω × 1/60 s) and one tick of submarine motion
    behind the drawn barrel.
  - **Abyssal (client visual, allowed by §17)**: the launch particles and the shot's
    sound start at the firing pose of the **end of the tick** — the same shot geometry
    (firing offset side, fixed firing position) moved rigidly with the barrel's pivot and
    turned by the barrel's rotation since the shot (0 with a fixed firing position) —
    which is exactly where the barrel is drawn. The projectile itself still spawns at the
    launch-time firing position (§8 step 4, simulation, exact).
  - **Abyssal deviation: launch particles follow the barrel** (user decision,
    2026-12-21; client visual only, allowed by §17; no effect on the simulation, the
    unsynced streams' draws or the network). Every particle created by a turret's launch
    emitters (including the additive ones, which also draw the shot's flash into the
    light map, and particles their sub-emitters create) is **attached** to the turret
    (`particles.md` §6.2 Abyssal note). The attachment records the barrel frame at
    emission: the pivot (§3.2, no offset) and the barrel rotation of the end-of-tick pose
    the particles were emitted from. The particle is simulated as usual (§5–§7 of the
    particle spec: its own velocity, accelerations, drag, size, colour, lifetime) in
    that emission frame; when it is drawn, its position relative to the emission pivot
    is turned clockwise (§3.1) by the barrel's rotation since the emission and placed at
    the turret's **current drawn pivot**, and its draw rotation gets the same turn. So
    its offset and direction stay fixed in the barrel's frame, its own motion runs along
    the barrel as it turns, and it moves rigidly with the submarine. The drawn pose is
    the one the barrel sprite uses (§13 first item: the end-of-tick pivot and rotation,
    not interpolated, in the same drawn frame). With a fixed firing position (§3.3)
    the shot does not turn with the barrel, so the turn is 0 and the particles only
    follow the pivot. Consequences, accepted: world-space accelerations of an attached
    particle (gravity, buoyancy) turn with the barrel too; hull membership and collision
    use the emission frame (vanilla launch particles do not collide). If the turret
    disappears, its particles keep the last pose they were drawn with. Handheld ranged
    weapons are not affected (their particles stay unattached, as in the original).
- **HUD** while operated (screen tint, battery charge bar, ammunition slots, low-power /
  no-ammo / broken-loader flashes and their sound, what the rest of the HUD does):
  `turret-hud.md`.

## 14. Network hooks (for the network spec)

Server → client turret event:
- launch: projectile entity id as u16 (65535 = launched without a projectile), then the
  firing rotation wrapped into [min, max] (adding/subtracting 2π) and clamped, as a
  16-bit ranged float over [min, max];
- rotation only: u16 0, then the target rotation, wrapped and clamped the same way.
Client: target rotation := the received angle unless the local player is the user; id 0
→ nothing more; 65535 → launch without projectile; else find the item and launch it with
the received rotation (spread is re-drawn locally). The server also sends a turret event
when position signals stop arriving (so clients agree on where a signal-driven turret was
left). Byte layout parity belongs to the network spec.

## 15. Vanilla values

| Turret | Reload (s) | Impulse | Power/shot | Limits | Skill k/c/v (low→high) | Other |
|---|---|---|---|---|---|---|
| `coilgun` | 0.25 | 80 | 1000 | 180–360 | 2→50 / 0.5→10 / 1→8 | barrel 126,82; offset 0,−190; recoil 50 px; MaxAngleOffset 10 |
| `doublecoilgun` | 0.1 | 90 | 1000 | 180–360 | same | 2 per burst, +0.175 s; alternating offset −40,−340; MaxAngleOffset 20 |
| `chaingun` | 0.1 | 100 | 400 | 180–360 | 2→50 / 0.5→10 / 1→5 | charge 1.0 s, rotation ×0.6 at full charge; offset −10,−370; MaxAngleOffset 30 |
| `pulselaser` | 0.5 | 0 | 7500 | 180–360 | 2→50 / 0.5→10 / 1→8 | single charged shot, charge 1.0 s; hitscan bolts |
| `railgun` | 5 (default) | 80 | 20 000 | 180–360 | same | offset 0,−150; recoil 100 px; MaxAngleOffset 5 |
| `flakcannon` | 2 | 70 | 10 000 | 180–360 | same | spread 8°; offset 0,−510; recoil 120 px |
| `depthchargetube` | 5 (default) | 0 | 0 | 90–90 (fixed, down) | — | no required skill, AIRange 2000; connections only `trigger_in`, `position_in` |

All vanilla turrets carry an OnUse "recoil explosion" (range 1000–5000, zero damage,
camera shake 5–50) and require weapons 50 except the depth charge tube.

### 15.1 Fire rates (float32, 60 Hz)

The reload is counted down by 1/60 s per update and a shot needs reload ≤ 0. In float
arithmetic 0.1 − 6 × (1/60) = 3.7·10⁻⁹ > 0, so:

| Reload | Ticks between shots | Shots/s |
|---|---|---|
| 0.1 (chaingun) | 7 | 8.571 |
| 0.1 then 0.275 (double coilgun burst) | 7, 17 | 5.0 |
| 0.25 (coilgun) | 16 | 3.75 |
| 2 (flak) | 120 | 0.5 |
| 5 (railgun) | 300 | 0.2 |

The count is the same whether the shot happens in the `Characters` stage (before the
turret's update) or inside the turret's own update (auto-operate), because both see one
decrement per tick.

## 16. Edge cases and errors

- Equal limits: no rotation, no auto-operate, no skill gain; the barrel stays at the
  limit value; `position_in` still sets the (unused) target.
- Full-circle limits (max − min ≥ 2π): no path correction, no bounce in practice.
- Wrap of exactly ±π in step 5.1: `WrapAngle` maps π to π (range (−π, π]).
- NaN/∞ `position_in` values are ignored; non-numeric strings are ignored.
- A turret with its own item container and auto-operate: the "try the turret itself"
  step uses the turret item, which calls the turret's use; the re-entrancy guard covers
  only calls that came through use (derived; no vanilla turret has a container).
- A broken turret (condition 0) still receives signals: delivery into a connection does
  not check the item's condition. The turret does not update while broken (no rotation,
  no charging, **no reload countdown**; it has no broken-state update of its own). The
  generic use refuses broken items, but the direct fire path of `trigger_in`
  (non-character-usable turret, character sender) has no condition check. Result: a
  broken vanilla turret aimed through a periscope fires **at most one** shot (only if
  its reload was already ≤ 0 when it broke and the batteries can pay); that shot sets
  the reload, which then never counts down until the turret is repaired. Sender-less
  triggers cannot fire a broken turret. (Derived from the source; certain.)
- Removed user → cleared on the next update.
- Missing projectile body: rounds without a body are never found (§9.1).

## 17. What Abyssal must reproduce exactly vs. may change

Exact: firing order, ammo search order, loader index rotation, reload arithmetic in
float32, battery drain formula and its rounds, spread stream (unsynced) and its use, the
sub-velocity rule, signal handling and the server event content. May change: client
visuals (crosshair, recoil curve implementation, particles) as long as they look the
same.

## 18. Test plan

Fixtures are hand-written: a minimal turret item (`<Turret reload=… powerconsumption=…
rotationlimits=…>` with a barrel position), a loader item with an item container and an
OnUse "use contained" effect, an ammo box with the two OnUse effects, a bolt item with a
body and a projectile, a battery with a power container.

1. **Rotation**: drive the spring with the example of §5.2; compare 3 ticks bit-exactly;
   limit bounce (target beyond max → snaps, ω × −0.5); path choice across the forbidden
   arc (barrel at 190°, target 350° with limits 180–360 must rotate through 270°).
2. **Target clamp**: limits 180–360 (middle 270°). Target 120° → d = −150° → min
   (180°). Target 60° → d wraps to +150° → max (360°). Target 90° → d = −180° exactly,
   which the wrap maps to +π → max.
3. **Fire rate**: coilgun fixture fed `trigger_in` every tick → shots at ticks 0, 16, 32.
   Double coilgun → 0, 7, 24, 31.
4. **Ammo chain**: fresh box → first trigger fails, bolt spawned in `SpawnQueue`, second
   tick fires; box condition 100 → 99.5; 200 shots empty it.
5. **Power**: §10.3 examples; plain battery alone never fires; charge deltas exact.
6. **Signals**: `trigger_in` "0" ignored; `position_in` "abc"/"NaN" ignored; auto-operate
   connections removed when not allowed and unwired.
7. **Sub velocity**: projectile at 60.8 m/s keeps its velocity; a 30 m/s projectile on a
   sub moving 10 m/s along it leaves at 40 m/s.
8. **Charge**: chaingun fixture needs 60 ticks of held trigger; single-charged shot
   drains in the first half of the reload.
9. **Parity (install, `#[ignore]`)**: load vanilla `coilgun.xml` and check §15 values;
   record a fire-rate trace in the original (console `debugdraw` + frame counter) to
   confirm §15.1.

## Open questions / UNVERIFIED

- Resolved from the source (no longer open): double OnUse on sender-less triggers
  (§8), broken turrets and signals (§16). Both still deserve a parity check in the
  original, as described there.
- Spinning barrel and crosshair constants (§13) — client only.
- Bot operation (`CrewAIOperate`) and the auto-operate validity filters (team, outpost
  rules) are left to the AI spec; only the turret-side mechanics are here.
- Fire rate table §15.1: verify in the running game by counting launches over 600 ticks.

## Ledger notes (to apply)

- `S/Items/Components/Turret.cs` — studying, reference: "Turret data, barrel geometry,
  spring aiming with skill, charging, TryLaunch order, loader search, battery drain,
  reload/burst, launch hand-off, signals, flips, auto-operate summary, server event.
  (spec: docs/specs/turrets.md §2–§12, §14)"
- `C/Items/Components/Turret.cs` — studying, reference: "Barrel/rail/charge/spinning
  sprites, recoil offset curve, crosshair, launch particles, client event read.
  (spec: docs/specs/turrets.md §13, §14)"
- `S/Items/Components/TurretAmmo.cs` — studying, reference: "Per-ammo reload, charge and
  power multipliers; visual overrides. (spec: docs/specs/turrets.md §2.2, §9.2)"
- `S/Items/Components/Machines/Controller.cs` — studying, reference: "Periscope aim:
  cursor angle from the turret barrel pivot, position_out/trigger_out, deselect signal
  without sender. (spec: docs/specs/turrets.md §4.1)"
- `S/Items/Components/Power/Powered.cs` — add to notes: "Instantaneous battery power and
  directly connected batteries as used by turret shots. (spec: docs/specs/turrets.md §10)"
- `S/Items/Components/ItemComponent.cs` — add to notes: "DegreeOfSuccess (unclamped).
  (spec: docs/specs/turrets.md §5.1)"

## Implementation status (Abyssal)

Implemented (2026-12-20) from this spec only in `crates/abyssal-sim/src/sim/weapons/turret.rs`;
data in `crates/abyssal-content/src/prefabs/weapons.rs` (`TurretParams`, `TurretAmmoDef`).

- §2.3 state, §3.2/§3.3 barrel and firing positions (item rotation and scale from the
  placement), §3.4 limits (saved `rotationlimits`, middle at load; degree conversion and
  `WrapAngle` like the original's helpers: double product, IEEE remainder).
- §4: `position_in` (invariant float, ignores NaN/∞), users with the 1 s / 10 s timers.
- §5: rotation every item stage (clamp by the sign, skill spring, charge slowdown, path
  choice, bounce); §6 charging incl. single charged shots and OnSecondaryUse while winding
  up.
- §7–§9: `TryLaunch` with the re-entrancy guard, preconditions, loader search in loader
  order with the "missing required items" flag, ammo boxes used with no user (their
  spawns go through the spawn queue, so a fresh box fires on the second trigger), battery
  check and drain (§10, `PowerNet::direct_batteries`), reload with bursts and turret
  ammo multipliers, the projectile hand-off (spread on the unsynced stream, wall ray from
  the turret, sub velocity inheritance), item shifting, OnUse (dt 1 when `Reload` > 0),
  the loader index; the double OnUse of sender-less triggers (generic use + direct).
- §11: `trigger_in` (character sender → direct fire; none → generic use), `position_in`,
  `position_out` in whole degrees. Turrets update in the weapons' item-stage system.

Parity audit package S1 (2026-12-22): the turret's own container is used too (§7.2 step 3), links without a container are
not; the "missing required items" flag starts anew in every launch attempt. Tests: `tests/weapons_parity.rs`
(`a_turret_uses_its_own_container`, `a_charging_turret_reports_its_charge_and_ammunition`).

Auto-operate (§12, 2026-12-22): `weapons/auto_turret.rs`, for a Thalamus and for every turret with `AutoOperate`
(alien turrets in ruins); the setting is switched by `toggle_auto_operate` and `set_auto_operate`. Turret-target items
count (§12 step 4), friends are told by `FriendlyTag` and `FriendlyTeamType`. The mirrored barrel and the fixed
firing position of flipped turrets (§3.5): `turret.rs` `map_loaded`, drawn by `view/turrets.rs`.

Bots at a turret (2026-12-22, parity audit A3): `weapons/gunner.rs` (`ai-objectives.md` §5.5).

Not yet (hooks): talents and tinkering
(their terms are 0), the prefab's allowed-links filter (every linked item
is a loader candidate), lights turned with the barrel, ropes, network events, removal of
unwired auto-operate connections. Broken turrets do not update (§16); the direct fire path has no condition
check, as specified.

Tests: unit tests (`turret.rs`: §5.2 rotation example bit-close for 3 ticks, unskilled
constants, target clamp, path choice, fire-rate ticks, limits middle, `WrapAngle` of −π),
fixture test `tests/weapons.rs::turret_fires_through_trigger_in` (loader + battery,
sender-less trigger), install test `humpback_coilgun_fires_from_its_periscope` (a human
selects periscope 534, aims and shoots: coilgun 584 launches a bolt from an ammo box in
its loader, batteries charged by the test).

Spec questions found while implementing:
1. §15.1 fire rates: counting down `Reload` by the single-precision step, 2 s takes
   **121** ticks (not 120); 0.25 → 16 and 0.1 → 7 agree. The table seems computed without
   rounding; verify in the running game.
2. §18 item 2, target 90° with limits 180–360: in single precision 90° − 270° is
   −3.1415925, slightly above −π, so `WrapAngle` keeps it negative and the target clamps
   to the **min** (180°), not the max as the spec says.

Client drawing (2026-12-20, from §3 and §13 only; `crates/abyssal/src/view/items/turret.rs`,
`crates/abyssal/src/view/turrets.rs`, `sim/item_view.rs::TurretView`; data in
`abyssal-content` `TurretDef`):
- Turret items are drawn per frame: base sprite, rail and barrel at the §3.2 pivot turned to
  the simulated barrel rotation (+ π/2), depths relative to the base sprite, broken
  barrel/rail sprites and `HideBarrelWhenBroken`, recoil (timer = retraction time on each
  `Fired` event, counted down every tick; the §13 three-phase offset along the firing
  rotation, the fixed firing rotation of §3.3), charge sprites and barrel/rail charge offsets
  (`ChargeOffset`/`chargetarget`, `ChargeRotation`) by the charge ratio.
- Searchlights: the light components nested in the turret (`LightDef::parent`, in the
  item's component list before the turret, `submarine-format.md` §3.3.2) are per-frame
  lights at the item position, texture origin from `LightTexture`, rotated by −barrel
  rotation, with the loaded state (saved `Range`, `CastShadows`, `DrawBehindSubs`) and the
  simulated on/off and colour (signals), brightness = voltage clamped to 0–1 when the light
  consumes power (no fade, no flicker); background ("draw behind subs") lights are drawn
  with the scene's background lights. The renderer's lights without shadows gained origin and rotation
  (`world-rendering.md` §4.4).
- Crosshair of the operated turret (its HUD is shown: `turret-hud.md` §1, not its user, whom circuits may keep
  long after the periscope was left): along the
  barrel at the cursor's distance, dimmed to 20 % while reloading, uncharged or at
  `MaxActiveProjectiles`; the cursor is hidden; the pointer is drawn at the cursor with the
  crosshair scale (pointer size UNVERIFIED, not in this spec).
- Recoil attributes are read from the `.sub` instance when present (vanilla subs save
  `RecoilDistance`, `RecoilTime`, `RetractionDelay`, `RetractionDurationMultiplier`,
  `Reload`; correct per §2.1, which now says every saved turret attribute is read).
- Launch particles at the drawn barrel (2026-12-21, user report: flashes lagged a turning
  barrel): each shot records its barrel pivot and rotation (`TurretState::shots`); at the
  end of the tick (`TickSet::Deferred`, after deferred signals) `turret::anchor_shots`
  moves the turret's `Fired` events to the end-of-tick pose (§13 Abyssal timing note),
  which the view emits the component's particle emitters from. Tests:
  `tests/weapons.rs::rotating_turret_reports_its_shot_at_the_drawn_barrel`, the unit test
  `shot_follows_the_barrel_and_its_submarine`, and the angle check in the install test
  `humpback_coilgun_fires_from_its_periscope`.
- Launch particles follow the barrel (§13 Abyssal deviation, 2026-12-21): the view
  (`crates/abyssal/src/view/weapons.rs`) attaches a turret's launch-emitter particles to
  the turret with the end-of-tick pivot and rotation (`sim.turret_view`), refreshes the
  pose every tick, and the particle drawing maps them
  (`crates/abyssal/src/view/particles/attach.rs`). Tests:
  `particles::tests::attached_particle_turns_with_the_barrel`,
  `attachment_frames_hulls_fixed_firing_and_children`.

- Spinning barrels (`items/turret.rs::spinning`), charge particles and ammunition colours (`view/weapons.rs`)
  (2026-12-22); the charge ratio counts the ammunition's `MaxChargeTimeMultiplier`.

Not yet (client): the ammunition check of the
crosshair dimming, HUD power/charge/ammo indicators and their flashes, `HudTint`, the
rotation-limit indicator (not in §13), light flicker and the brightness fade of the
searchlight, shadowed directional lights (volumes ignore origin and rotation).

Simulation (2026-12-20, questions 3 and 4): the instance's saved `<Turret>` attributes are
merged over the prefab element after the map loads and parsed into
`TurretState::instance` (every turret property, saveable or not; §2.1), which the turret
uses instead of the prefab's parameters (R-29 flak cannon: reload 1.7 s). Child lights are
the nested light components (`TurretParams::child_lights`); `toggle_light` (non-"0" toggles
each) and `set_light` (on iff ≠ "0") switch their powered state (§11). The light's own
inputs and `IgnoreContinuousToggle` are `signal-components.md` §20. Tests:
`tests/turret_lights.rs` (fixture), `tests/turret_lights_install.rs` (Humpback coilgun light
range 2048, R-29 flak reload, Humpback periscope 535 → searchlight 478 toggle).

Client questions (settled 2026-12-20):
3. Settled: §2.1 was wrong. Every attribute of the saved `<Turret>` element that names a
   turret property is read, saveable or not (editable ones are always written), so instance
   values win for `Reload`, `RecoilDistance`, `RecoilTime`, `RetractionDelay`,
   `RetractionDurationMultiplier`, `BarrelPos`, `Spread`, … (Humpback: railgun
   `RecoilDistance="100"`, coilguns `"50"`, `turrethardpoint` and searchlight `"0"`,
   searchlight `Reload="1000"`). **Required change**: the simulation must also take the
   instance values (today only the drawing does; e.g. R-29's flak cannon fires every 1.7 s,
   not 2 s).
4. Settled: components are matched over the item's full component list with nested
   components before their parent (`submarine-format.md` §3.3.2). **Required change**: the
   loader must keep the turret's nested `LightComponent` in the item's component list (in
   front of `Turret`) and match saved elements against that list, so the saved light values
   (`Range="2048"` on Humpback's coilgun) replace the prefab's.

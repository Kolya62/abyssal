# Home & Harbor: the singularity reactor

**Sources**: `DLC/Home & Harbor/SharedSource/Items/SingularityReactor.cs`, `SingularityComponent.cs`, their client parts,
`PositionalDistortionComponent.cs`; `BarotraumaShared/SharedSource/Items/Components/Machines/ReactorBase.cs`; data
`Content/Items/SingularityReactor.xml`, `Content/Items/Weapons/Weapons.xml`.

## 1. The reactor (`SingularityReactor`)

Power switch, automatic control, fuel, grid, bots and the numbers it sends (`power_value_out`, `load_value_out`, `fuel_out`,
`fuel_percentage_left`) are those of `reactor.md`; no temperature. The **feeding rate** F takes the place of the fission rate, and
100 − **containment rate** C that of the turbine output (saved C: 20, targets 0). Off: both targets go to 0.

- **Power**: max(0, strength/100 − 0.2·C/100) × the most it can give, ±10 % as the grid asks.
- **Stabilizers**: linked pumps tagged `singularityreactorstabilizer`. The unbroken ones share the target containment as outflow and run
  while the reactor does. Each allows lerp(5, 50, condition) % containment; one that is dry and pumps loses
  lerp(`MinStabilizerDamage`, `MaxStabilizerDamage`, C) condition per second.
- **Singularity**: with F > 1 one of strength 5 appears (then at least 1 s until the next, 5 s after one was lost), linked with the
  reactor. Its strength follows F × lerp(2, 0.5, √C) at lerp(10, 100, F) per second and flickers with noise × instability² × strength ×
  (1 − C) × 5000 (at most ±50/s, never below 1). It is kept at `SingularityOffset` (times scale, mirrored with the item). Above
  `SingularityStrengthDamageThreshold` the reactor loses strength/100 condition per second. If it is gone: targets 0, power off.
- **Instability** (1 = 100 %): 0.1 + 1.5·strength² + (C < 20: lerp(0.5, 0, C/20); C > 90: down to −0.5) + lerp(0.5, 0.15, C²) +
  escape timer / `EscapeContainmentDelay`, all × lerp(0.05, 2.5, error²). The error follows the field's at 0.25/s.
- **Field**: wanted and own amplitude (0–1) and offset (−1–1). Both draw a wave, a point each 0.125 s; the own curve (50 points) starts
  in the middle of the wanted one (100 points) and is compared with its older half: error = mean distance / 100. On automatic the
  error is 0.4, or for a bot with skill > 0.25 lerp(0.4, 0.05, skill), who also moves the own shape after the wanted one. Every
  √max(1, lerp(50, 1, u)) s, u = instability + strength, the wanted offset or (half the time) amplitude changes; both when unstable.
- **Escape**: above `SingularityEscapeMinInstability` a timer runs up, below it down. Full: condition 0, power off, the fuel breaks, the
  singularity is let go, `OnFailure` effects. The same when the reactor breaks.
- Below 20 % condition it turns itself on again as long as it has a singularity. Signals out: `collapse_warning` (that condition),
  `escape_warning`; in: `set_feedingrate`, `set_containmentrate`.
- **Automatic control** (speed v): nearly escaping, too strong or the timer half full: F −10v, C +10v. Else F moves by 0.1·v × missing
  power (5 without a singularity), at most 5 from the real rate, C towards lerp(70, 25, missing/most), then down by 5v but not below 20.
- Bots repair it first at 10 % condition; they fetch fuel only when what is in it is used up, and never take any out.
- While an outpost is powered up before the round it works with a singularity that is no item; the real one is made in the round.
- The first two lights in it shine with F and C of their colour. Sounds: `FeedingRateSound` and `ContainmentRateSound` as loud as the
  rates (from 1 on) while it is on and unbroken.

## 2. The singularity (`SingularityComponent`)

- Strength 0–100 (saved). Scale lerp(`MinScale`, `MaxScale`), light range lerp(100, 2048), light opacity = strength.
- Held: depth `SpriteDepthWhenContained`, no distortion. Let go: `OnFailure` effects of the item, it is a danger for bots, depth
  `SpriteDepthWhenEscaped`, distortion radius × strength, 5–25 particles `ParticlePrefab` per second of its scale and velocity.
- Free, it wanders: each tick velocity += (noise − 0.5) × speed per axis, speed = lerp(`MinWanderSpeed`, `MaxWanderSpeed`), the noise
  read at t × turning × 0.1 and at a quarter of that; within `WallAvoidanceDistance` of a wall of its room it is pushed back; at most
  `speed` per axis (px/s). It goes through walls and into other submarines.
- Everything else (pull, damage, losing strength, its end) is in the data.

## 3. The interface

See the module docs of `abyssal-ui/src/hud/machines/singularity.rs`.

**Ours**: the held singularity is put to its place at once instead of drifting there; it is made in its place, not above the level.

**Tests**: `abyssal-sim/tests/singularity.rs`, `misc_items/singularity.rs`.

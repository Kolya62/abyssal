# Character editor, appendix: editable fields and write rules

Part of the character editor spec (index: `docs/specs/character-editor/README.md`).
Target: game version 1.15.40.0, reference commit 0ff1b79. Lists every field the
parameter panel (`04-params-panel.md`) shows or the editor writes, per XML element, with
its default, editor range and write mode, plus the write rules shared by all character
files. **Meaning and runtime use** of the fields is owned by other specs:
`character-params.md` (§2 root, §5 animation, §6 ragdoll), `character-health.md`
(`health`, damage modifiers §5.5.1), `ai-enemy.md` (`ai`, `target`),
`attacks-and-explosions.md` §2 (`attack`, `affliction`), `character-rendering.md`
(sprites, decorative sprites, deformations), `world-audio.md` §8 (`sound`).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources

- `S/Characters/Params/CharacterParams.cs`, `S/Characters/Params/Ragdoll/RagdollParams.cs`,
  `S/Characters/Params/Animation/AnimationParams.cs`, `HumanoidAnimations.cs`,
  `FishAnimations.cs`, `S/Characters/Params/EditableParams.cs`
- `S/Characters/Attack.cs`, `C/Characters/Attack.cs`, `S/Characters/Health/DamageModifier.cs`,
  `C/Characters/Health/DamageModifier.cs`, `S/Characters/Health/Afflictions/Affliction.cs`,
  `C/Map/Lights/LightSource.cs`, `C/Sprite/DecorativeSprite.cs`,
  `C/Sprite/DeformAnimations/SpriteDeformation.cs`, `CustomDeformation.cs`, `Inflate.cs`,
  `NoiseDeformation.cs`, `PositionalDeformation.cs`, `JointBendDeformation.cs`
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (default handling, write
  rules), `S/Serialization/Editable/Editable.cs` (editor annotations),
  `S/Serialization/XMLExtensions.cs` (value text)
- Constants: `S/Characters/Animation/Ragdoll.cs` (maximum speed 20),
  `S/Items/Components/Machines/Sonar.cs` (default sonar range 10000)

The tables were extracted mechanically from the declarations (names, types, defaults,
annotations only); descriptions are not reproduced (see README D4).

---

## B. Write rules

### B.1 Write modes

Every element is written by one of three modes. "Saveable" fields are all fields not
marked *not saved* in the Notes column; "shown" fields are those with an Editor entry.

| Mode | Rule |
|---|---|
| **P** (params) | For each saveable field: if its value equals the declared default (§B.3), **remove** an existing attribute of that name (matched case-insensitively) and write nothing; otherwise remove any existing attribute of that name and append the value as a new attribute (§B.2). Non-saveable fields are never written and never removed. |
| **E** (entity) | For each field: written (remove + append) when it is saveable and differs from the default, **or** when it is shown in the panel (even if not saveable and even if default). A saveable, not shown field equal to its default has its attribute removed. |
| **F** (full) | Every declared field is written (remove + append), defaults and not-saved fields included. |

Notes:
- Mode **E** is why every `damagemodifier` written by the editor carries all eight
  attributes even though most are marked *not saved* (they are read every load anyway).
- Mode **F** writes every attack field (about 55 attributes); vanilla files written by
  the original's editor look the same.
- Run animations (`animationtype="Run"`, grounded): after mode P, `ClimbSpeed`,
  `ClimbStepHeight` and `SlideSpeed` are **always** written (even at their defaults),
  because loading a Run file without them substitutes 2 / 60 / 4 (`character-params.md`
  §5 run defaults). The substitution itself also **inserts** these three attributes into
  the in-memory element when they are missing at load.
- Fields absent from these tables (unknown attributes, legacy attributes, child
  elements the editor does not model, comments) are **kept unchanged** in place.

### B.2 Attribute names, order and value text

- The written attribute name is the name in the tables (the casing shown), e.g.
  `LimbScale`, `Limb1Anchor`, `SourceRect`. Reading is case-insensitive
  (`xml-reading.md` §2), so an existing `limbscale` is replaced by `LimbScale`.
- A written attribute is removed and **appended at the end** of the element's attribute
  list; written attributes appear in table order after the untouched ones. Order has no
  effect on loading.
- Value text is the "S" path of `save-format.md` §4.3: booleans `True`/`False`; floats
  shortest round-trip invariant text (`NaN`, `Infinity`); vectors `x,y` (no space);
  colours `r,g,b,a` decimal bytes; rectangles `x,y,w,h`; enums their member name;
  identifiers and strings as is. `footangles` is written as `id: angle` pairs joined by
  `,` (a space after each colon), angles as float text (`character-params.md` §4.2).
- Colour defaults in the tables are written as 0–1 floats (the declaration's form);
  `1.0,1.0,1.0,1.0` = opaque white 255,255,255,255. A colour equal to it is a default.

### B.3 Default comparison

A value equals the default when, after converting the declared default text to the
field's type, the two are equal (floats bit-exact after parsing; `NaN` equals `NaN`;
strings exact and case-sensitive; an empty string equals a missing/null string). The
`Name` field of limbs, joints and colliders is **never** default once read: an empty
name is replaced by a generated name on first use (limbs `<Type> (<ID>)`, or
`Limb <ID>` for type `None`; joints `Joint <Limb1> - <Limb2>`; colliders `Main
Collider` for the first and `Secondary Collider` for every later one), so saving writes
the generated name. These generated texts are data written into files.

### B.4 Document format

- The original rewrites files from the loaded document: comments kept, original whitespace
  dropped, re-indented with two spaces, one element per line, UTF-8 **with BOM**, **no**
  XML declaration, the platform line break (`save-format.md` §4.1). Ragdoll and
  character files put all attributes on the start-tag line; **animation files put every
  attribute on its own line** (indented two spaces more than the element).
- Abyssal writes through the lossless document of `abyssal-xml` (`save-format.md`
  §12.3–§12.4): untouched parts keep their exact source text (whitespace included);
  edited elements and new files use the layout above. The result differs from the
  original's output only in whitespace and is loaded identically by both games.
- Exceptions (files created from scratch by the wizard, `06-wizard.md` §6): the new
  character file and copied animation files are written **with** the XML declaration.

---

## C. Enum value lists (drop-down order)

Drop-downs list every member in this order (member names are data):

| Type | Members |
|---|---|
| limb type (`Type`, `SecondaryType`, `MainLimb`, `TargetLimbType`, `InheritHiding`, …) | None, LeftHand, RightHand, LeftArm, RightArm, LeftForearm, RightForearm, LeftLeg, RightLeg, LeftFoot, RightFoot, Head, Torso, Tail, Legs, RightThigh, LeftThigh, Waist, Jaw |
| `CanEnterSubmarine` | False, True, Partial |
| `BodyType` | Static, Kinematic, Dynamic |
| transition (`BlinkTransitionIn/Out`, `RootTransitionEasing`) | Linear, Smooth, Smoother, EaseIn, EaseOut, Exponential |
| `AnimationType` (animation file) | NotDefined, Walk, Run, SwimSlow, SwimFast, Crouch |
| decorative sprite animation (`OffsetAnim`, `ScaleAnim`, `RotationAnim`) | None, Sine, Noise, Circle |
| `BlendMode` | Add, Multiply, Override |
| character sound `State` | Idle, Attack, Die, Damage, Happy, Unhappy |
| `HitDetectionType` | Distance, Contact, None |
| `Context` | Any, Water, Ground, Inside, Outside, NotDefined |
| `AfterAttack`, `AfterAttackSecondary` | FallBack, FallBackUntilCanAttack, PursueIfCanAttack, Pursue, Eat, FollowThrough, FollowThroughWithoutObstacleAvoidance, FollowThroughUntilCanAttack, IdleUntilCanAttack, Reverse, ReverseUntilCanAttack, Wait, WaitUntilCanAttack |
| `TargetType` (**flags**: multi-select drop-down, `04-params-panel.md` §3.4) | Any, Character, Structure, Item |
| `State` (AI target) | Idle, Attack, Escape, Eat, Flee, Avoid, Aggressive, PassiveAggressive, Protect, Observe, Freeze, Follow, GoTo, FleeTo, Patrol, PlayDead, HideTo, Hiding |
| `AttackPattern` | Straight, Sweep, Circle |
| `WallTargetingMethod` (plain drop-down, not flags) | Target, Heading, Steering |
| `HumanAIIdleBehavior` | Patrol, Passive, StayInHull, Active, Undefined |

---

## D. Field order in the panel for animation files

Fields are grouped under section headers (`04-params-panel.md` §3.2). Derived from the declarations, in
the order the panel lists them (no-header fields first, then sections in first-seen
order; a field without its own section inherits the previous field's section, also
across the inheritance boundary). **UNVERIFIED**: the order rests on the runtime listing
fields of the most specific file type first, each type in declaration order; check with a
screenshot of the panel for Human Walk, Human SwimSlow and Crawler Walk.

- **Humanoid Walk/Run**: Standing: `GetUpForce`, `HeadLeanAmount`, `TorsoLeanAmount`, `HeadPosition`, `TorsoPosition`; Legs: `FootMoveStrength`, `FootLiftHorizontalFactor`, `StepSizeWhenStanding`, `FootAngle`, `FootMoveOffset`, `LegBendTorque`, `StepSize`, `FootTorque`; Arms: `HandMoveAmount`, `HandMoveOffset`, `HandClampY`, `ArmMoveStrength`, `HandMoveStrength`, `ArmIKStrength`, `HandIKStrength`; Other: `FixedHeadAngle`; Step lift: `StepLiftHeadMultiplier`, `StepLiftAmount`, `StepLiftOffset`, `StepLiftFrequency`; Movement: `BackwardsMovementMultiplier`, `ClimbSpeed`, `SlideSpeed`, `ClimbBodyMoveForce`, `ClimbBodyMoveDistance`, `ClimbHandMoveForce`, `ClimbFootMoveForce`, `ClimbStepHeight`, `MovementSpeed`, `CycleSpeed`; General: `AnimationType`; Orientation: `HeadAngle`, `TorsoAngle`, `HeadTorque`, `TorsoTorque`
- **Humanoid Crouch**: (no header): `MoveDownAmountWhenStationary`, `ExtraHeadAngleWhenStationary`, `ExtraTorsoAngleWhenStationary`; Standing: `GetUpForce`, `HeadLeanAmount`, `TorsoLeanAmount`, `HeadPosition`, `TorsoPosition`; Legs: `FootMoveStrength`, `FootLiftHorizontalFactor`, `StepSizeWhenStanding`, `FootAngle`, `FootMoveOffset`, `LegBendTorque`, `StepSize`, `FootTorque`; Arms: `HandMoveAmount`, `HandMoveOffset`, `HandClampY`, `ArmMoveStrength`, `HandMoveStrength`, `ArmIKStrength`, `HandIKStrength`; Other: `FixedHeadAngle`; Step lift: `StepLiftHeadMultiplier`, `StepLiftAmount`, `StepLiftOffset`, `StepLiftFrequency`; Movement: `BackwardsMovementMultiplier`, `ClimbSpeed`, `SlideSpeed`, `ClimbBodyMoveForce`, `ClimbBodyMoveDistance`, `ClimbHandMoveForce`, `ClimbFootMoveForce`, `ClimbStepHeight`, `MovementSpeed`, `CycleSpeed`; General: `AnimationType`; Orientation: `HeadAngle`, `TorsoAngle`, `HeadTorque`, `TorsoTorque`
- **Humanoid SwimSlow/SwimFast**: Legs: `LegMoveAmount`, `LegCycleLength`, `FootAngle`, `FootTorque`; Arms: `HandMoveAmount`, `HandCycleSpeed`, `HandMoveOffset`, `ArmMoveStrength`, `HandMoveStrength`, `ArmIKStrength`, `HandIKStrength`; Other: `FixedHeadAngle`, `SteerTorque`, `LegTorque`; General: `AnimationType`; Movement: `MovementSpeed`, `CycleSpeed`; Orientation: `HeadAngle`, `TorsoAngle`, `HeadTorque`, `TorsoTorque`
- **Fish Walk/Run**: (no header): `Flip`, `FlipCooldown`, `FlipDelay`, `HeadMoveForce`, `TorsoMoveForce`, `FootMoveForce`, `TailTorque`, `LegTorque`, `ColliderStandAngle`, `FootAngles`, `TailAngle`; Legs: `StepSize`, `FootTorque`; Standing: `HeadPosition`, `TorsoPosition`; Step lift: `StepLiftHeadMultiplier`, `StepLiftAmount`, `StepLiftOffset`, `StepLiftFrequency`; Movement: `BackwardsMovementMultiplier`, `ClimbSpeed`, `SlideSpeed`, `ClimbBodyMoveForce`, `ClimbBodyMoveDistance`, `ClimbHandMoveForce`, `ClimbFootMoveForce`, `ClimbStepHeight`, `MovementSpeed`, `CycleSpeed`; General: `AnimationType`; Orientation: `HeadAngle`, `TorsoAngle`, `HeadTorque`, `TorsoTorque`; Arms: `ArmIKStrength`, `HandIKStrength`
- **Fish SwimSlow/SwimFast**: (no header): `UseSineMovement`, `Flip`, `FlipCooldown`, `FlipDelay`, `Mirror`, `MirrorLerp`, `WaveAmplitude`, `WaveLength`, `RotateTowardsMovement`, `TailTorque`, `TailTorqueMultiplier`, `FootAngles`, `UpdateAnimationWhenNotMoving`, `TailAngle`, `SteerTorque`, `LegTorque`; General: `AnimationType`; Movement: `MovementSpeed`, `CycleSpeed`; Orientation: `HeadAngle`, `TorsoAngle`, `HeadTorque`, `TorsoTorque`; Legs: `FootTorque`; Arms: `ArmIKStrength`, `HandIKStrength`

Section header texts (`Standing`, `Legs`, `Arms`, `Other`, `Step lift`, `Movement`,
`General`, `Orientation`) are English literals in the original (README D4).

Other panels list fields in table order (each table follows declaration order).

---

## A. Field tables (§A.1–§A.33)

Column legend:
- **Default**: the declared default (written text form). `""` = empty.
- **Editor**: `—` = not shown in the panel (still read; written per mode). `✓` = shown with
  the type's default control (`04-params-panel.md` §3.4). For numbers: `a … b` = range the field clamps
  to; `free` = no range (no ± buttons for floats, `04-params-panel.md` §3.4); `¹` = the declaration gives
  an integer pair, which does not bound a float field (so it is free; matches original);
  `dN` = decimals shown; `step s` = ± button step (absent: `04-params-panel.md` §3.4 rule);
  `read-only` = value shown as text.
- **Notes**: *not saved* = not saveable (§B.1); `§X` = the field starts section X (§D).

### A.1 Character file root (the `Character` element; for an `override` file its first child)

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `SpeciesName` | Identifier | `""` | ✓ |  |
| `Tags` | string | `""` | ✓ |  |
| `SpeciesTranslationOverride` | Identifier | `""` | ✓ |  |
| `DisplayName` | string | `""` | ✓ |  |
| `Group` | Identifier | `""` | ✓ |  |
| `Humanoid` | bool | `false` | read-only |  |
| `HasInfo` | bool | `false` | read-only |  |
| `CanInteract` | bool | `false` | ✓ |  |
| `CanClimb` | bool | `true` | ✓ |  |
| `ForceSlowClimbing` | bool | `false` | ✓ |  |
| `Husk` | bool | `false` | ✓ |  |
| `HuskedSpecies` | Identifier | `""` | ✓ |  |
| `NonHuskedSpecies` | Identifier | `""` | ✓ |  |
| `UseHuskAppendage` | bool | `false` | ✓ |  |
| `NeedsAir` | bool | `false` | ✓ |  |
| `NeedsWater` | bool | `false` | ✓ |  |
| `UseHumanAI` | bool | `false` | — (not shown) |  |
| `HumanAIIdleBehavior` | BehaviorType | `Undefined` | ✓ |  |
| `ForceOffensiveCombatBehavior` | bool | `false` | read-only |  |
| `IsMachine` | bool | `false` | ✓ |  |
| `CanSpeak` | bool | `false` | ✓ | not saved |
| `ShowHealthBar` | bool | `true` | ✓ |  |
| `UseBossHealthBar` | bool | `false` | ✓ |  |
| `Noise` | float | `100` | 0 … 100000, d1 |  |
| `Visibility` | float | `100` | 0 … 100000, d1 |  |
| `BloodDecal` | Identifier | `blood` | ✓ |  |
| `BleedParticleAir` | string | `blooddrop` | ✓ |  |
| `BleedParticleWater` | string | `waterblood` | ✓ |  |
| `BleedParticleMultiplier` | float | `1` | free, d1 |  |
| `CanEat` | bool | `true` | ✓ |  |
| `EatingSpeed` | float | `10` | 1 … 1000, d1, step 1 |  |
| `UsePathFinding` | bool | `true` | ✓ |  |
| `PathFinderPriority` | float | `1` | 0 … 1, d1 |  |
| `HideInSonar` | bool | `false` | ✓ |  |
| `HideInThermalGoggles` | bool | `false` | ✓ |  |
| `SonarDisruption` | float | `0` | free, d1 |  |
| `DistantSonarRange` | float | `0` | free, d1 |  |
| `DisableDistance` | float | `25000` | 10000 … 100000, d1 |  |
| `SimplePhysicsDistanceIndoors` | float | `2000.0` | 10000 … 100000, d1 |  |
| `SimplePhysicsDistanceOutdoors` | float | `10000` | 10000 … 100000, d1 |  |
| `SimplePhysicsDistanceOffscreen` | float | `-1.0` | free, d1 |  |
| `SoundInterval` | float | `10` | 1 … 100, d1 |  |
| `DrawLast` | bool | `false` | ✓ |  |
| `AITurretPriority` | float | `1.0` | free, d1 |  |
| `AISlowTurretPriority` | float | `1.0` | free, d1 |  |
| `DeconstructTimeMultiplier` | float | `1.0` | 0.01 … 100, d1 |  |
| `DeadBuoyancyMultiplier` | float | `1.0` | 0 … 10, d2 |  |
| `DespawnContainer` | Identifier | `""` | ✓ |  |
| `MusicType` | Identifier | `monster` | ✓ |  |
| `MusicCommonness` | float | `1.0` | free, d1 |  |
| `MusicRangeMultiplier` | float | `1.0` | free, d1 |  |
| `UnlockKillAchievementForWholeCrew` | bool | `false` | — (not shown) |  |

### A.2 `health`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Vitality` | float | `100` | 1 … 10000, d1 |  |
| `DoesBleed` | bool | `true` | ✓ |  |
| `CrushDepth` | float | `+∞` | 0 … +∞, d1 |  |
| `UseHealthWindow` | bool | `false` | — (not shown) |  |
| `BleedingReduction` | float | `0` | 0 … 100, d2 |  |
| `BurnReduction` | float | `0` | 0 … 100, d2 |  |
| `ConstantHealthRegeneration` | float | `0` | 0 … 10, d2 |  |
| `HealthRegenerationWhenEating` | float | `0` | 0 … 100, d2 |  |
| `StunImmunity` | bool | `false` | ✓ |  |
| `PoisonImmunity` | bool | `false` | ✓ |  |
| `PoisonVulnerability` | float | `1` | 0 … 1000, d1 |  |
| `EmpVulnerability` | float | `0` | free, d1 |  |
| `ApplyMovementPenalties` | bool | `true` | ✓ |  |
| `DieFromBeheading` | bool | `true` | ✓ |  |
| `AllowSeveringLegs` | bool | `false` | ✓ |  |
| `ApplyAfflictionColors` | bool | `false` | ✓ |  |
| `Immunities` | string | `""` | ✓ |  |

### A.3 `ai`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `CombatStrength` | float | `1.0` | free, d1 |  |
| `Sight` | float | `1.0` | 0 … 10, d1 |  |
| `Hearing` | float | `1.0` | 0 … 10, d1 |  |
| `MaxPerceptionDistance` | float | `-1.0` | free, d1 |  |
| `AggressionHurt` | float | `100` | -1000 … 1000, d1 |  |
| `AggressionGreed` | float | `10` | 0 … 1000, d1 |  |
| `FleeHealthThreshold` | float | `0` | 0 … 100, d1 |  |
| `AttackWhenProvoked` | bool | `false` | ✓ |  |
| `AvoidGunfire` | bool | `false` | ✓ |  |
| `DamageThreshold` | float | `0` | 0 … 1000, d1 |  |
| `AvoidTime` | float | `3` | 0 … 100, d1 |  |
| `MinFleeTime` | float | `20` | 0 … 100, d1 |  |
| `AggressiveBoarding` | bool | `false` | ✓ |  |
| `EnforceAggressiveBehaviorForMissions` | bool | `true` | ✓ |  |
| `TargetOuterWalls` | bool | `true` | ✓ |  |
| `RandomAttack` | bool | `false` | ✓ |  |
| `CanOpenDoors` | bool | `false` | ✓ |  |
| `UsePathFindingToGetInside` | bool | `false` | ✓ |  |
| `KeepDoorsClosed` | bool | `false` | ✓ |  |
| `AvoidAbyss` | bool | `true` | ✓ |  |
| `StayInAbyss` | bool | `false` | ✓ |  |
| `PatrolFlooded` | bool | `false` | ✓ |  |
| `PatrolDry` | bool | `false` | ✓ |  |
| `IdleStandStillInterval` | Vector2 | `0,0` | free, d1 |  |
| `IdleStandStillDuration` | Vector2 | `0,0` | free, d1 |  |
| `StartAggression` | float | `0` | free, d1 |  |
| `MaxAggression` | float | `100` | free, d1 |  |
| `AggressionCumulation` | float | `0` | free, d1 |  |
| `WallTargetingMethod` | WallTargetingMethod | `Target` | ✓ |  |
| `PlayDeadProbability` | float | `0` | free, d1 |  |

### A.4 `ai` → `target`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Tag` | Identifier | `""` | ✓ |  |
| `State` | AIState | `Idle` | ✓ |  |
| `Priority` | float | `0` | 0 … 1000, d0, step 1 |  |
| `ReactDistance` | float | `0` | 0 … +∞, d0, step 10 |  |
| `AttackDistance` | float | `0` | 0 … +∞, d0, step 10 |  |
| `Timer` | float | `0` | free, d1 |  |
| `IgnoreContained` | bool | `false` | ✓ |  |
| `IgnoreInside` | bool | `false` | ✓ |  |
| `IgnoreOutside` | bool | `false` | ✓ |  |
| `IgnoreTargetInside` | bool | `false` | ✓ |  |
| `IgnoreTargetOutside` | bool | `false` | ✓ |  |
| `IgnoreIfNotInSameSub` | bool | `false` | ✓ |  |
| `IgnoreIncapacitated` | bool | `false` | ✓ |  |
| `MinGroupSize` | int | `0` | 0 … 100 |  |
| `MaxGroupSize` | int | `0` | 0 … 100 |  |
| `GroupRadius` | float | `1500` | 0 … 20000, d0, step 10 |  |
| `Threshold` | float | `0` | free, d1 |  |
| `ThresholdMin` | float | `-1` | free, d1 |  |
| `ThresholdMax` | float | `-1` | free, d1 |  |
| `PerceptionDistanceMultiplier` | float | `1.0` | free, d1 |  |
| `MaxPerceptionDistance` | float | `-1.0` | free, d1 |  |
| `Offset` | Vector2 | `0.0, 0.0` | free, d1 |  |
| `AttackPattern` | AttackPattern | `Straight` | ✓ |  |
| `PrioritizeSubCenter` | bool | `false` | ✓ |  |
| `SweepDistance` | float | `0` | 0 … 10000, d0, step 1 |  |
| `SweepStrength` | float | `10` | 0 … 100, d1, step 1 |  |
| `SweepSpeed` | float | `1` | 0 … 10, d2, step 0.1 |  |
| `CircleStartDistance` | float | `5000` | 0 … 20000, d1 |  |
| `IgnoreTargetSize` | bool | `false` | — (not shown) |  |
| `CircleRotationSpeed` | float | `1` | 0 … 100, d1 |  |
| `DynamicCircleRotationSpeed` | bool | `false` | ✓ |  |
| `CircleRandomRotationFactor` | float | `0` | 0 … 1, d1 |  |
| `CircleStrikeDistanceMultiplier` | float | `5` | 0 … 10, d1 |  |
| `CircleMaxRandomOffset` | float | `0` | 0 … 50, d1 |  |

### A.5 `bloodemitter`, `gibemitter`, `damageemitter`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Particle` | string | `""` | ✓ |  |
| `AngleMin` | float | `0` | -360 … 360, d0 |  |
| `AngleMax` | float | `0` | -360 … 360, d0 |  |
| `ScaleMin` | float | `1.0` | 0 … 100, d2 |  |
| `ScaleMax` | float | `1.0` | 0 … 100, d2 |  |
| `VelocityMin` | float | `0` | 0 … 10000, d0 |  |
| `VelocityMax` | float | `0` | 0 … 10000, d0 |  |
| `EmitInterval` | float | `0` | 0 … 100, d2 |  |
| `ParticlesPerSecond` | int | `0` | 0 … 1000 |  |
| `ParticleAmount` | int | `0` | 0 … 1000 |  |
| `HighQualityCollisionDetection` | bool | `false` | ✓ |  |
| `CopyEntityAngle` | bool | `false` | ✓ |  |

### A.6 `sound` (character file)

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `File` | string | `""` | ✓ |  |
| `State` | SoundType | `Idle` | ✓ |  |
| `Range` | float | `1000` | 0 … 10000, d1 |  |
| `Volume` | float | `1.0` | 0 … 2.0, d1 |  |
| `Tags` | string | `""` | ✓ |  |

### A.7 `inventory`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Slots` | string | `Any, Any` | ✓ |  |
| `AccessibleWhenAlive` | bool | `false` | ✓ |  |
| `Commonness` | float | `1.0` | 0 … 1.0, d1 |  |

### A.8 `inventory` → `item`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Identifier` | string | `""` | ✓ |  |

### A.9 Ragdoll file root

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Texture` | string | `""` | ✓ |  |
| `Color` | Color | `1.0,1.0,1.0,1.0` | ✓ |  |
| `SpritesheetOrientation` | float | `0.0` | free ¹, d1 |  |
| `LimbScale` | float | `1.0` | 0.1 … 2, d3 |  |
| `JointScale` | float | `1.0` | 0.1 … 2, d3 |  |
| `TextureScale` | float | `1` | — (not shown) | not saved |
| `SourceRectScale` | float | `1` | — (not shown) | not saved |
| `ColliderHeightFromFloor` | float | `45` | 0 … 1000, d1 |  |
| `ImpactTolerance` | float | `50` | 0 … 1000, d1 |  |
| `CanEnterSubmarine` | CanEnterSubmarine | `True` | ✓ |  |
| `CanWalk` | bool | `true` | ✓ |  |
| `Draggable` | bool | `true` | ✓ |  |
| `MainLimb` | LimbType | `Torso` | ✓ |  |

### A.10 `collider`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Name` | string | `""` | ✓ |  |
| `Radius` | float | `0` | 0 … 2048, d1 |  |
| `Height` | float | `0` | 0 … 2048, d1 |  |
| `Width` | float | `0` | 0 … 2048, d1 |  |
| `BodyType` | BodyType | `Dynamic` | ✓ |  |

### A.11 `limb`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Name` | string | `""` | ✓ |  |
| `ID` | int | `-1` | free, read-only |  |
| `Type` | LimbType | `None` | ✓ |  |
| `SecondaryType` | LimbType | `None` | ✓ |  |
| `Notes` | string | `""` | ✓ |  |
| `Scale` | float | `1` | free, d2 |  |
| `Flip` | bool | `true` | ✓ |  |
| `MirrorVertically` | bool | `false` | ✓ |  |
| `MirrorHorizontally` | bool | `false` | ✓ |  |
| `Hide` | bool | `false` | ✓ |  |
| `SpriteOrientation` | float | `NaN` | free ¹, d0, step 90 |  |
| `InheritLimbDepth` | LimbType | `None` | — (not shown) |  |
| `SteerForce` | float | `0` | 0 … 500, d1 |  |
| `Radius` | float | `0` | 0 … 2048, d1 |  |
| `Height` | float | `0` | 0 … 2048, d1 |  |
| `Width` | float | `0` | 0 … 2048, d1 |  |
| `Density` | float | `10` | 0.01 … 100, d2 |  |
| `IgnoreCollisions` | bool | `false` | ✓ |  |
| `AngularDamping` | float | `7` | free, d1 |  |
| `AttackPriority` | float | `1` | 0.1 … 10, d1 |  |
| `PullPos` | Vector2 | `0, 0` | free, d1 |  |
| `StepOffset` | Vector2 | `0, 0` | free, d1 |  |
| `RefJoint` | int | `-1` | free |  |
| `MouthPos` | Vector2 | `0, 0` | -10 … 10, d2 |  |
| `EatTorque` | float | `50` | free, d1 |  |
| `EatImpulse` | float | `2` | free, d1 |  |
| `ConstantTorque` | float | `0` | free, d1 |  |
| `ConstantAngle` | float | `0` | free, d1 |  |
| `IgnoreConstantAngle` | bool | `false` | ✓ |  |
| `OnlyApplyConstantTorqueWhenMoving` | bool | `false` | ✓ |  |
| `AttackForceMultiplier` | float | `1` | 0 … 10, d2 |  |
| `MinSeveranceDamage` | float | `1` | 0 … 1000, d0 |  |
| `MinSeveranceDamageBelowZeroVitality` | float | `-1` | 0 … 1000, d0 |  |
| `CanBeSeveredAlive` | bool | `true` | ✓ |  |
| `IsAmputable` | bool | `false` | ✓ |  |
| `SeveredFadeOutTime` | float | `10` | 0 … 100, d1, step 1 |  |
| `ApplyTailAngle` | bool | `false` | ✓ |  |
| `ApplySineMovement` | bool | `false` | ✓ |  |
| `SineFrequencyMultiplier` | float | `1` | free, d2, step 0.1 |  |
| `SineAmplitudeMultiplier` | float | `1` | free, d2, step 0.1 |  |
| `BlinkFrequency` | float | `0` | free ¹, d1, step 1 |  |
| `BlinkDurationIn` | float | `0.2` | 0.01 … 10, d2, step 1 |  |
| `BlinkDurationOut` | float | `0.5` | 0.01 … 10, d2, step 1 |  |
| `BlinkHoldTime` | float | `0` | free ¹, d2, step 1 |  |
| `BlinkRotationIn` | float | `0` | free ¹, d0, step 1 |  |
| `BlinkRotationOut` | float | `45` | free ¹, d0, step 1 |  |
| `BlinkForce` | float | `50` | free, d1 |  |
| `OnlyBlinkInWater` | bool | `false` | ✓ |  |
| `UseTextureOffsetForBlinking` | bool | `false` | ✓ |  |
| `BlinkTextureOffsetIn` | Vector2 | `0.5, 0.5` | 0 … 1, d2 |  |
| `BlinkTextureOffsetOut` | Vector2 | `0.5, 0.5` | 0 … 1, d2 |  |
| `BlinkTransitionIn` | TransitionMode | `Linear` | ✓ |  |
| `BlinkTransitionOut` | TransitionMode | `Linear` | ✓ |  |
| `HealthIndex` | int | `0` | — (not shown) |  |
| `Friction` | float | `0.3` | — (not shown) |  |
| `Restitution` | float | `0.05` | — (not shown) |  |
| `CanEnterSubmarine` | bool | `true` | ✓ |  |
| `InheritHiding` | LimbType | `None` | ✓ |  |

### A.12 `sprite`, `deformablesprite`, `decorativesprite` (common sprite fields)

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `SourceRect` | Rectangle | `0, 0, 0, 0` | ✓ |  |
| `Origin` | Vector2 | `0.5, 0.5` | free, d3 |  |
| `Depth` | float | `0` | 0 … 1, d3 |  |
| `Texture` | string | `""` | ✓ |  |
| `IgnoreTint` | bool | `false` | ✓ |  |
| `Color` | Color | `1.0,1.0,1.0,1.0` | ✓ |  |
| `DeadColor` | Color | `1.0,1.0,1.0,1.0` | ✓ |  |
| `DeadColorTime` | float | `0` | 0 … 10, d1 |  |

### A.13 `joint`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Name` | string | `""` | ✓ |  |
| `Limb1` | int | `-1` | free |  |
| `Limb2` | int | `-1` | free |  |
| `Limb1Anchor` | Vector2 | `1.0, 1.0` | free, d1 |  |
| `Limb2Anchor` | Vector2 | `1.0, 1.0` | free, d1 |  |
| `CanBeSevered` | bool | `true` | ✓ |  |
| `CanBeSeveredAlive` | bool | `true` | ✓ |  |
| `SeveranceProbabilityModifier` | float | `0` | 0 … 10, d2, step 0.1 |  |
| `BreakSound` | string | `gore` | ✓ |  |
| `LimitEnabled` | bool | `true` | ✓ |  |
| `UpperLimit` | float | `0` | free, d1 |  |
| `LowerLimit` | float | `0` | free, d1 |  |
| `Stiffness` | float | `0.25` | free, d1 |  |
| `Scale` | float | `1` | free, d2 |  |
| `WeldJoint` | bool | `false` | read-only | not saved |
| `ClockWiseRotation` | bool | `false` | ✓ |  |

### A.14 `limb` → `sound`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Tag` | string | `""` | ✓ |  |
| `Volume` | float | `1.0` | free, d1 |  |

### A.15 `limb` → `lightsource`

Serialized with write mode **F** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Color` | Color | `1.0,1.0,1.0,1.0` | ✓ |  |
| `Range` | float | `100.0` | 0.0 … 2048.0, d1 |  |
| `Scale` | float | `1` | 0.01 … 100, d2, step 0.1 |  |
| `Offset` | Vector2 | `0, 0` | -1000 … 1000, d1, step 1 |  |
| `Rotation` | float | `0` | -360 … 360, d0, step 1 |  |
| `Directional` | bool | `false` | — (not shown) |  |
| `Flicker` | float | `0.0` | free, d1 | not saved |
| `FlickerSpeed` | float | `1.0` | free, d1 | not saved |
| `PulseFrequency` | float | `0.0` | free, d1 |  |
| `PulseAmount` | float | `0.0` | 0.0 … 1.0, d2 |  |
| `BlinkFrequency` | float | `0.0` | free, d1 |  |

### A.16 `lightsource` → `lighttexture`

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Texture` | string | `Content/Lights/pointlight_bright.png` | ✓ |  |
| `Origin` | Vector2 | `0.5, 0.5` | free, d2 |  |
| `Size` | Vector2 | `1.0, 1.0` | free, d2 |  |

### A.17 `limb` → `attack`

Serialized with write mode **F** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Context` | AttackContext | `Any` | ✓ |  |
| `TargetType` | AttackTarget | `Any` | ✓ |  |
| `TargetLimbType` | LimbType | `None` | ✓ |  |
| `HitDetectionType` | HitDetection | `Distance` | ✓ |  |
| `AfterAttack` | AIBehaviorAfterAttack | `FallBack` | ✓ |  |
| `AfterAttackDelay` | float | `0` | free, d1 |  |
| `AfterAttackSecondary` | AIBehaviorAfterAttack | `FallBack` | ✓ |  |
| `AfterAttackSecondaryDelay` | float | `0.0` | free, d1 |  |
| `Reverse` | bool | `false` | ✓ |  |
| `SnapRopeOnNewAttack` | bool | `true` | ✓ |  |
| `Retreat` | bool | `false` | ✓ |  |
| `Range` | float | `0.0` | 0.0 … 10000.0, d1 |  |
| `DamageRange` | float | `0.0` | 0.0 … 10000.0, d1 |  |
| `MinRange` | float | `0.0` | 0.0 … 10000.0, d1 |  |
| `MinPreferredRange` | float | `100.0` | 0.0 … 10000.0, d1 |  |
| `Duration` | float | `0.25` | 0.0 … 10.0, d2 |  |
| `CoolDown` | float | `5` | 0.0 … 100.0, d2 |  |
| `SecondaryCoolDown` | float | `0` | 0.0 … 100.0, d2 |  |
| `CoolDownRandomFactor` | float | `0` | 0 … 1, d2 |  |
| `FullSpeedAfterAttack` | bool | `false` | ✓ |  |
| `StructureDamage` | float | `0.0` | 0.0 … 10000.0, d1 |  |
| `CreateWallDamageProjectiles` | bool | `false` | ✓ |  |
| `EmitStructureDamageParticles` | bool | `true` | ✓ |  |
| `ItemDamage` | float | `0.0` | 0.0 … 1000.0, d1 |  |
| `Penetration` | float | `0.0` | 0.0 … 1, d1 |  |
| `LevelWallDamage` | float | `0.0` | 0.0 … 1000.0, d1 |  |
| `Ranged` | bool | `false` | ✓ |  |
| `AvoidFriendlyFire` | bool | `false` | ✓ |  |
| `RequiredAngle` | float | `20` | free, d1 |  |
| `RequiredAngleToShoot` | float | `0` | free, d1 |  |
| `AimRotationTorque` | float | `0` | free, d1 |  |
| `AimWithLimbs` | string | `""` | ✓ |  |
| `SwayAmount` | float | `0` | free, d1 |  |
| `SwayFrequency` | float | `5` | free, d1 |  |
| `Stun` | float | `0.0` | — (not shown) | not saved |
| `OnlyHumans` | bool | `false` | ✓ |  |
| `ApplyForceOnLimbs` | string | `""` | ✓ |  |
| `Force` | float | `0.0` | -1000.0 … 1000.0, d1 |  |
| `RootForceWorldStart` | Vector2 | `0.0, 0.0` | free, d1 |  |
| `RootForceWorldMiddle` | Vector2 | `0.0, 0.0` | free, d1 |  |
| `RootForceWorldEnd` | Vector2 | `0.0, 0.0` | free, d1 |  |
| `RootTransitionEasing` | TransitionMode | `Linear` | ✓ |  |
| `Torque` | float | `0.0` | -10000.0 … 10000.0, d1 |  |
| `ApplyForcesOnlyOnce` | bool | `false` | ✓ |  |
| `TargetImpulse` | float | `0.0` | -1000.0 … 1000.0, d1 |  |
| `TargetImpulseWorld` | Vector2 | `0.0, 0.0` | free, d1 |  |
| `TargetForce` | float | `0.0` | -1000.0 … 1000.0, d1 |  |
| `TargetForceWorld` | Vector2 | `0.0, 0.0` | free, d1 |  |
| `SubmarineImpactMultiplier` | float | `1.0` | 0.0 … 100.0, d1 |  |
| `SeverLimbsProbability` | float | `0.0` | 0.0 … 10.0, d1 |  |
| `Priority` | float | `0.0` | 0.0 … 100.0, d1 |  |
| `PriorityIgnoresDistance` | bool | `false` | ✓ |  |
| `Blink` | bool | `false` | ✓ |  |
| `StructureSoundType` | string | `StructureBlunt` | ✓ |  |

### A.18 `attack` → `affliction`

Serialized with write mode **E** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Strength` | float | `0` | free, d1 |  |
| `Identifier` | Identifier | `""` | ✓ |  |
| `Probability` | float | `1.0` | 0 … 1, d1 |  |
| `DivideByLimbCount` | bool | `true` | ✓ |  |
| `MultiplyByMaxVitality` | bool | `false` | ✓ |  |

### A.19 `limb` → `damagemodifier`

Serialized with write mode **E** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `DamageMultiplier` | float | `1.0` | free, d2 | not saved |
| `ProbabilityMultiplier` | float | `1.0` | 0 … 1, d2 | not saved |
| `ArmorSector` | Vector2 | `0.0,360` | free, d1 | not saved |
| `DeflectProjectiles` | bool | `false` | ✓ | not saved |
| `AfflictionIdentifiers` | string | `""` | ✓ |  |
| `AfflictionTypes` | string | `""` | ✓ |  |
| `DamageSound` | string | `""` | ✓ | not saved |
| `DamageParticle` | string | `""` | ✓ | not saved |

### A.20 `decorativesprite` (extra fields, shown in a second block)

Serialized with write mode **E** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `BlinkFrequency` | float | `0.0` | free, d1 |  |
| `Offset` | Vector2 | `0,0` | free, d1 |  |
| `RandomOffset` | Vector2 | `0,0` | free, d1 |  |
| `OffsetAnim` | AnimationType | `None` | ✓ | not saved |
| `OffsetAnimSpeed` | float | `0.0` | free, d1 |  |
| `ScaleAnim` | AnimationType | `None` | ✓ | not saved |
| `ScaleAnimAmount` | Vector2 | `0,0` | free, d1 |  |
| `ScaleAnimSpeed` | float | `0.0` | free, d1 |  |
| `FlipHorizontally` | bool | `false` | ✓ |  |
| `FlipVertically` | bool | `false` | ✓ |  |
| `RotationSpeed` | float | `0.0` | free, d1 |  |
| `Rotation` | float | `0.0` | free, d1 |  |
| `RandomRotation` | Vector2 | `0,0` | free, d1 |  |
| `Scale` | float | `1.0` | free, d1 |  |
| `RandomScale` | Vector2 | `0,0` | free, d1 |  |
| `RotationAnim` | AnimationType | `None` | ✓ | not saved |
| `RandomGroupID` | int | `0` | free, read-only | not saved |
| `Color` | Color | `1.0,1.0,1.0,1.0` | ✓ |  |

### A.21 `deformablesprite` → `spritedeformation` (all types)

Serialized with write mode **E** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Sync` | int | `-1` | -1 … 100 |  |
| `Type` | string | `""` | — (not shown) | not saved |
| `BlendMode` | DeformationBlendMode | `Add` | ✓ |  |
| `Strength` | float | `1.0` | 0 … 10, d2, step 0.01 |  |
| `MaxRotation` | float | `90` | 0 … 90, d1 |  |
| `UseMovementSine` | bool | `false` | ✓ |  |
| `StopWhenHostIsDead` | bool | `false` | ✓ |  |
| `OnlyInWater` | bool | `false` | ✓ |  |
| `SineOffset` | float | `0` | free, d1 |  |
| `Resolution` | Point | `2,2` | — (not shown) |  |

### A.22 `spritedeformation type="custom"`

Serialized with write mode **E** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Frequency` | float | `0.0` | 0.0 … 10.0, d1 |  |
| `Amplitude` | float | `1.0` | 0.0 … 10.0, d1 |  |

### A.23 `spritedeformation type="inflate"`

Serialized with write mode **E** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Frequency` | float | `0.0` | 0.0 … 100.0, d2, step 1 |  |
| `Scale` | float | `1.0` | 0.01 … 10.0, d2, step 0.1 |  |

### A.24 `spritedeformation type="noise"`

Serialized with write mode **E** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Frequency` | float | `0.0` | 0.0 … 100.0, d2, step 1 |  |
| `Amplitude` | float | `1.0` | 0.0 … 10.0, d2, step 0.01 |  |
| `ChangeSpeed` | float | `0.0` | 0.0 … 10.0, d2, step 0.01 |  |

### A.25 `spritedeformation type="reacttotriggerers"`

Serialized with write mode **E** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Falloff` | float | `0.0` | 0.0 … 1.0, d1 |  |
| `MaxDeformation` | float | `1.0` | 0.0 … 10.0, d1 |  |
| `ReactionSpeed` | float | `10.0` | 0.0 … 10.0, d1 |  |
| `RecoverSpeed` | float | `0.05` | 0.0 … 10.0, d1 |  |

### A.26 Animation files, all types

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `AnimationType` | AnimationType | `NotDefined` | ✓ | §General |
| `MovementSpeed` | float | `1.0` | 0 … 20, d2, step 0.1 | §Movement |
| `CycleSpeed` | float | `1.0` | 0 … 10, d2, step 0.01 |  |
| `HeadAngle` | float | `NaN` | -360 … 360, d1 | §Orientation |
| `TorsoAngle` | float | `NaN` | -360 … 360, d1 |  |
| `HeadTorque` | float | `50.0` | 0 … 1000, d1, step 1 |  |
| `TorsoTorque` | float | `50.0` | 0 … 1000, d1, step 1 |  |
| `FootTorque` | float | `25.0` | 0 … 1000, d1, step 1 | §Legs |
| `ArmIKStrength` | float | `1` | 0 … 10, d2 | §Arms |
| `HandIKStrength` | float | `1` | 0 … 10, d2 |  |

### A.27 Animation files, grounded types (Walk, Run, Crouch; humanoid and fish)

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `StepSize` | Vector2 | `1.0, 1.0` | free, d2, step 0.01 | §Legs |
| `HeadPosition` | float | `0` | free, d2, step 0.1 | §Standing |
| `TorsoPosition` | float | `0` | free, d2, step 0.1 |  |
| `StepLiftHeadMultiplier` | float | `1` | 0 … 2, d1, step 0.1 | §Step lift |
| `StepLiftAmount` | float | `0` | 0 … 100, d1, step 0.1 |  |
| `StepLiftOffset` | float | `0.5` | -1 … 1, d2, step 0.1 |  |
| `StepLiftFrequency` | float | `2` | 0 … 10, d1, step 0.1 |  |
| `BackwardsMovementMultiplier` | float | `0.75` | 0.1 … 0.99, d2 | §Movement |
| `ClimbSpeed` | float | `1.0` | 0.1 … 10, d2 |  |
| `SlideSpeed` | float | `2.0` | 0.1 … 10, d2 |  |
| `ClimbBodyMoveForce` | float | `10.5` | 0.1 … 100, d1 |  |
| `ClimbBodyMoveDistance` | float | `1.0` | 0.0 … 10, d1 |  |
| `ClimbHandMoveForce` | float | `5.2` | 0.1 … 100, d1 |  |
| `ClimbFootMoveForce` | float | `10.0` | 0.1 … 100, d1 |  |
| `ClimbStepHeight` | float | `30.0` | 0.1 … 100, d1 |  |

### A.28 Animation files, swim types (SwimSlow, SwimFast; humanoid and fish)

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `SteerTorque` | float | `25.0` | 0 … 1000, d1, step 1 |  |
| `LegTorque` | float | `25.0` | 0 … 1000, d1, step 1 |  |

### A.29 Animation files, humanoid grounded (Walk, Run, Crouch)

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `GetUpForce` | float | `0.3` | 0 … 1, d2 | §Standing |
| `HeadLeanAmount` | float | `0.25` | free, d2 |  |
| `TorsoLeanAmount` | float | `0.25` | free, d2 |  |
| `FootMoveStrength` | float | `15.0` | 0 … 100, d1 | §Legs |
| `FootLiftHorizontalFactor` | float | `0` | 0 … 1, d2, step 0.1 |  |
| `StepSizeWhenStanding` | Vector2 | `0,0` | free, d2, step 0.01 |  |
| `FootAngle` | float | `0.0` | -360 … 360, d1 |  |
| `FootMoveOffset` | Vector2 | `0.0, 0.0` | free, d2 |  |
| `LegBendTorque` | float | `10.0` | 0 … 100, d1 |  |
| `HandMoveAmount` | Vector2 | `0.4, 0.15` | free, d2 | §Arms |
| `HandMoveOffset` | Vector2 | `-0.15, 0.0` | free, d2 |  |
| `HandClampY` | float | `-1.0` | free, d2 |  |
| `ArmMoveStrength` | float | `1` | 0 … 10, d2 |  |
| `HandMoveStrength` | float | `1` | 0 … 10, d2 |  |
| `FixedHeadAngle` | bool | `true` | ✓ | §Other |

### A.30 Animation files, humanoid Crouch only

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `MoveDownAmountWhenStationary` | float | `0.0` | 0 … 2, d2 |  |
| `ExtraHeadAngleWhenStationary` | float | `0.0` | -360 … 360, d1 |  |
| `ExtraTorsoAngleWhenStationary` | float | `0.0` | -360 … 360, d1 |  |

### A.31 Animation files, humanoid swim

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `LegMoveAmount` | float | `0.5` | free, d2 | §Legs |
| `LegCycleLength` | float | `5.0` | free, d1 |  |
| `FootAngle` | float | `0.0` | -360 … 360, d1 |  |
| `HandMoveAmount` | Vector2 | `0.5, 0.1` | free, d2 | §Arms |
| `HandCycleSpeed` | float | `5.0` | free, d1 |  |
| `HandMoveOffset` | Vector2 | `0.0, 0.0` | free, d2 |  |
| `ArmMoveStrength` | float | `1` | 0 … 20, d2 |  |
| `HandMoveStrength` | float | `1` | 0 … 10, d2 |  |
| `FixedHeadAngle` | bool | `true` | ✓ | §Other |

### A.32 Animation files, fish grounded (Walk, Run)

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `Flip` | bool | `true` | ✓ |  |
| `FlipCooldown` | float | `1` | free, d1 |  |
| `FlipDelay` | float | `0.5` | free, d1 |  |
| `HeadMoveForce` | float | `10.0` | 0 … 100, d1 |  |
| `TorsoMoveForce` | float | `10.0` | 0 … 100, d1 |  |
| `FootMoveForce` | float | `8.0` | 0 … 100, d1 |  |
| `TailTorque` | float | `50.0` | 0 … 1000, d1, step 1 |  |
| `LegTorque` | float | `0.0` | 0 … 1000, d1 |  |
| `ColliderStandAngle` | float | `0` | -360 … 360, d1 |  |
| `FootAngles` | string | `null` | ✓ |  |
| `TailAngle` | float | `NaN` | -360 … 360, d1 |  |

### A.33 Animation files, fish swim

Serialized with write mode **P** (§B.1).

| Attribute | Type | Default | Editor | Notes |
|---|---|---|---|---|
| `UseSineMovement` | bool | `false` | ✓ |  |
| `Flip` | bool | `true` | ✓ |  |
| `FlipCooldown` | float | `1` | free, d1 |  |
| `FlipDelay` | float | `0.5` | free, d1 |  |
| `Mirror` | bool | `true` | ✓ |  |
| `MirrorLerp` | bool | `true` | ✓ |  |
| `WaveAmplitude` | float | `5` | free, d1 |  |
| `WaveLength` | float | `10.0` | free, d1 |  |
| `RotateTowardsMovement` | bool | `true` | ✓ |  |
| `TailTorque` | float | `50.0` | 0 … 2000, d1, step 1 |  |
| `TailTorqueMultiplier` | float | `1` | 1 … 100, d1 |  |
| `FootAngles` | string | `null` | ✓ |  |
| `UpdateAnimationWhenNotMoving` | bool | `false` | ✓ |  |
| `TailAngle` | float | `NaN` | -360 … 360, d1 |  |

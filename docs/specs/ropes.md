# Ropes (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the rope item
component of the original: its data, the two ends of a rope (a launcher or a limb, and a
projectile item), how a rope is attached (ranged weapons, turrets, status-effect spawns,
the network), what one update does (snap checks, collision ray, the three pull forces,
the character "rope" flags), every way a rope snaps and what snapping does, the network
event, and the client drawing and sound hooks. There is **no length state and no
joint**: a rope is a set of forces applied while the projectile is stuck, plus snap
rules. Projectile flight and sticking are in `projectiles.md`; the launchers are in
`handheld-weapons.md` and `turrets.md`.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§19 says how).

Related: `projectiles.md` (§4 launch paths, §10 sticking and unsticking, §12 network),
`handheld-weapons.md` (§3.3 fire), `turrets.md` (§3.2 barrel position, §7.2 step 9,
§8 step 4.7, §13 recoil offset), `status-effects.md` (§8–§9 delayed effects and their
f32 timers, §10.1 spawning, §16.9 property names), `conditionals.md` (§11),
`animation.md` (§2 tick, §4.1 "can run", §5 steps 2 and 10, §12.2 holding, §16.2 step 4),
`ragdoll.md` (§3.2 `MoveToPos`, §6.3 floor, §6.5 levitation, §9.1 predicates, §9.3
ragdolling decision), `character-health.md` (§10.1 stun), `physics.md` (§1.1 units,
§2.1 categories, §3.1–§3.2 bodies and masses, §6.5 coordinate spaces, §6.6 force
helper), `physics-body-net.md` (§8.2 correction tolerance), `game-loop.md` (§2 tick
order, §3.3 item update), `world-audio.md` (§6.7 rope sounds), `map-entity-prefabs.md`
(§4.8 drawable components, §5.2 draw depth), `content-packages.md` (§5.3 variant merge),
`inventory.md` (§8.3 holdable drop).

Path abbreviations as in `turrets.md` (`S/`, `C/`, `V/`, `L/`, `X/`).

## Sources

- `S/Items/Components/Rope.cs` (data, ends, attach, update: validity, snap timer, length
  and angle snaps, collision ray, projectile/source/target pulls, character flags, body
  lookup, source position, snapped flag rules)
- `C/Items/Components/Rope.cs` (client-only data, sprites and sounds, reel sound,
  drawing, draw size, client event read, cleanup)
- `V/Items/Components/Rope.cs` (server event write)
- `S/Items/Components/Holdable/Holdable.cs` (rope of the last projectile, aiming at the
  rope, snap when not aimed / not held / dropped)
- `S/Items/Components/Holdable/RangedWeapon.cs` (snap the previous round's rope, attach)
- `C/Items/Components/Holdable/RangedWeapon.cs` (crosshair hidden while holding a rope)
- `S/Items/Components/Turret.cs` (snap when fired again, attach)
- `S/Items/Components/Projectile.cs` (unstick snaps the rope; user, launcher, stick
  target, hit list)
- `S/StatusEffects/StatusEffect.cs` (spawned rope items attached to the source limb)
- `S/Characters/Animation/Ragdoll.cs`, `S/Characters/Animation/AnimController.cs`,
  `S/Characters/Animation/HumanoidAnimController.cs`,
  `S/Characters/Animation/FishAnimController.cs` (rope flags, their reset, levitation,
  floor)
- `C/Characters/Animation/Ragdoll.cs` (network correction tolerance)
- `S/Characters/Character.cs` (stun, aim, run, ragdoll lock, talent hook predicates)
- `S/Characters/Limb.cs` (attached rope of a limb; `MoveToPos`)
- `S/Characters/Attack.cs` (`SnapRopeOnNewAttack`; source body of attack effects)
- `S/Characters/AI/EnemyAIController.cs`, `S/Characters/AI/Objectives/AIObjectiveCombat.cs`,
  `S/Characters/AI/Objectives/AIObjectiveCleanupItems.cs` (AI snaps and filters)
- `S/Characters/Talents/Abilities/AbilityConditionals/AbilityConditionDataless/AbilityConditionRagdolled.cs`
- `V/Characters/CharacterNetworking.cs` (position update interval of dead characters)
- `S/Physics/PhysicsBody.cs` (capped force), `S/Map/Submarine.cs` (`PickBody` and its
  fixture filter), `S/Networking/NetConfig.cs` (max body velocity 64)
- `L/Extensions/VectorExtensions.cs` (forward vector, angle between vectors),
  `S/Utils/MathUtils.cs` (clamped inverse lerp)
- `C/GUI/GUI.cs` (textured line drawing), `C/Sounds/SoundChannel.cs` (frequency limits)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (fast read of `snapped`)
- Install data: `Content/Items/Weapons/{weapons,coilgun,railgun}.xml`,
  `Content/Items/Alien/alienitems.xml`, `Content/Map/Thalamus/thalamusitems.xml`,
  `Content/Characters/Latcher/Ragdolls/LatcherDefaultRagdoll.xml`,
  `Content/Characters/*/Ragdolls/*.xml` (`SnapRopeOnNewAttack`)

No Farseer joint is involved (no rope or distance joint); the Farseer library licence is
therefore irrelevant here.

## 1. Overview and tick stages

The rope component lives on the **projectile item** (spear, harpoon, tendon). Its
*source* is the thing that launched it (a handheld weapon item, a turret item, or a
monster limb); its *target* is the projectile item itself. While the projectile flies
the rope only checks whether it snaps and drags the projectile back a little; once the
projectile is stuck, it also pulls the source towards the target and the target towards
the source.

| Part | Tick stage (`TickSet`) |
|---|---|
| Attach | stage of the launcher (`handheld-weapons.md` §1, `turrets.md` §1); status-effect spawns attach when the spawn queue runs at the end of the map-entity stage (`game-loop.md` §3.7) |
| Rope update (snaps, ray, forces, character flags) | `Items`, inside the projectile item's component loop. See "Order of the rope and the projectile" below |
| Snaps by holdables, turrets, projectiles | `Items` (their updates) or `Characters` (firing) |
| Snaps by AI | `Characters` (AI decision) |
| Snaps by status effects (`snapped` property) | `StatusEffects` (delayed list) or wherever the effect fires |
| Character rope flags reset | `Animation` (end of each controller update, §8) |
| Forces take effect | `Physics` step of the same tick |
| Drawing, sounds | client frame / client part of the rope update |

### Order of the rope and the projectile (settled 2026-12-21)

XML order does **not** decide this. Neither component starts active, so neither is in the
item's updateable list after loading. A component joins the **end** of that list when it
becomes active and leaves it when it turns inactive (`game-loop.md` §3.3 step 5). The order
is therefore the order of **activation**.

The projectile's impacts are **not** handled in the item's own step 1. The projectile
component queues them in its collision callback during the physics step. It works through
that queue, and sticks, at the start of its own update. A rope that runs before the
projectile therefore sees the previous tick's stick state.

- **Handheld weapons and turrets** (`handheld-weapons.md`, `turrets.md`): the launcher shoots
  first, which activates the projectile, then attaches the rope, which activates the rope.
  Order: **projectile, then rope**. The rope sees this tick's impacts and sticking.
- **Status-effect spawns with a limb source** (§4.2, e.g. the latcher tongue §15.4): the
  rope is attached first and the projectile launched afterwards. Order: **rope, then
  projectile**, so the rope lags one tick behind sticking.
- **Re-use** (a spear picked up and fired again): a component already in the list keeps its
  place. The rope stays active until its snap animation ends (§5.2, `SnapAnimDuration`, spear
  0.5 s). The projectile leaves the list as soon as it is unstuck and no longer a bullet.
  If the item is fired again while the old rope is still animating its snap, the projectile
  is appended after the rope: **rope, then projectile** for the rest of that flight.
- **[client]** A component with Always sounds or a playing sound stays in the list while
  inactive (`game-loop.md` §3.3 step 5), so the client's order can differ from the server's.
  Vanilla rope projectiles have none of these sounds.

## 2. Data (`<Rope>` element)

### 2.1 Shared attributes

Read case-insensitively from the `<Rope>` element (`xml-reading.md`). **None is saved**
(all are prefab-only); the rope's runtime state is not saved either (§2.4).

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `ProjectilePullForce` | float N | 0 | Force on the projectile body towards the source, every update while attached (§5.5). |
| `TargetPullForce` | float N | 0 | Force on the target's pull body towards the source while stuck (§5.8). |
| `SourcePullForce` | float N | 0 | Force on the source's pull body towards the target while stuck (§5.7). |
| `MaxLength` | float px | 1000 | Rope snaps when the source–target distance exceeds it (§5.3); also scales the lerps. |
| `MinPullDistance` | float px | 200 | Source pull needs a longer rope; base of the target pull's lerp (§5.7, §5.8). |
| `MaxAngle` | float deg | 360 | Snap when the rope turns away from the launch direction by more; only checked when < 180 (§5.3). |
| `SnapOnCollision` | bool | true | Snap when the straight line between the ends crosses a level wall or another submarine (§5.4). |
| `SnapWhenNotAimed` | bool | true | Handheld only: snap when the holder stops aiming (§7.2). |
| `SnapWhenWeaponFiredAgain` | bool | true | Turret only: firing another rope projectile snaps this one (§4.3). |
| `BarrelLengthMultiplier` | float | 0.9 | Client drawing only: how far along a turret barrel sprite the rope starts (§11.2). |
| `TargetMinMass` | float kg | 30 | The target must be heavier than this for the source pull (§5.7); static/kinematic targets count as infinitely heavy. |
| `LerpForces` | bool | false | Scale source/target forces by rope length (§5.7, §5.8). |
| `IncreaseForceForEscapingTargets` | bool | true | Multiply the collider pull on a character moving away (§5.8). |
| `SnapAnimDuration` | float s | 1.0 | Duration of the snap animation; the component deactivates when it ends (§5.2). |

### 2.2 Client-only attributes

These exist only in the client build (a dedicated server does not know them, so a status
effect or conditional naming them does nothing there).

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `SpriteWidth` | int px | 5 | Line thickness (§11.3). |
| `SpriteColor` | colour | 255,255,255,255 | Tint of the line and the end sprites. |
| `Tile` | bool | false | Repeat the sprite along the line instead of stretching it (§11.3). |
| `Origin` | vector | 0.5,0.5 | Where on the target's sprite the rope ends, relative (0..1) (§11.2). |
| `BreakFromMiddle` | bool | true | Snap animation retracts both halves, and the end sprite stays (§11.4). |
| `ReelSoundPitchSlide` | vector | 1.0,1.0 | Reel sound pitch range; X raised to ≥ 0.25, Y lowered to ≤ 4.0 when set (§12). |

### 2.3 Child elements

- `<Sprite>` (the line texture), `<StartSprite>`, `<EndSprite>` — client sprites; the
  element names are matched case-insensitively; a missing `<Sprite>` texture draws a
  plain coloured line.
- `<SnapSound>`, `<ReelSound>` — client round sounds (`world-audio.md` §5). Attributes
  on these elements are sound attributes only: a `ReelSoundPitchSlide` written on
  `<ReelSound>` (as the coilgun harpoon and railgun harpoon do) is **ignored**; the rope
  keeps the default 1,1 (§14).
- `<StatusEffect>` — ordinary component status effects (`status-effects.md`); they join
  the item's lists, so an `Always` effect here runs as the item's `Always` effect. The
  rope itself applies only its `OnUse` effects (at attach, §4.1).

### 2.4 Runtime state (not saved, not in the submarine file)

Source (launcher item, limb, or any positioned entity), target (an item), launch
direction (optional vector), snapped flag, snap timer, ray timer, current rope length
(px), "reeling in" flag. A loaded rope has no source, so its first update deactivates it.

The snapped flag is exposed by name as the boolean property `snapped` (readable and
writable by status effects and conditionals, `status-effects.md` §16.9,
`conditionals.md` §11). It is not an XML attribute: `snapped="true"` in the `<Rope>`
element is ignored.

## 3. Ends, positions and bodies

### 3.1 Ends

- **Source**: set by attach. When the source is a **limb**, the limb remembers this rope
  as its attached rope (one per limb; a later attach overwrites it), and the launch
  direction is computed once: angle = limb body's world rotation − (sprite orientation −
  π/2) × the character's facing direction (±1); direction = (cos, sin) of that angle.
  Sprite orientation = the limb's `SpriteOrientation` in degrees → radians, or the
  ragdoll's `SpritesheetOrientation` when the limb's value is NaN. For any other source
  the launch direction is **not** touched (it stays from an earlier attachment, or empty).
- **Reset of the source**: a limb source forgets the rope only if it still points to
  this rope; the source is cleared.
- **Target**: the rope's own projectile item in every vanilla caller.
- **User** (read each update): the user of the projectile component on the rope's item
  (`projectiles.md` §4); none if the item has no projectile component.

### 3.2 Rope start position (logic)

World position of the source, except:
- a non-removed **turret** item: (rect left + transformed barrel x, rect top −
  transformed barrel y) — the barrel pivot (`turrets.md` §3.2);
- otherwise a non-removed item with a **ranged weapon**: item world position + the
  weapon's transformed barrel position (barrel offset × item scale, x mirrored when the
  body faces left, rotated by the body angle; sim → px).

Used for the length and angle checks and the force direction. The collision ray and the
non-character source pull use the source's plain world position instead (§5.4, §5.7).

### 3.3 Body to pull ("pull body")

For an end E:
1. E is an item inside a **character inventory** whose owner exists → that owner's
   collider (removed owner → none).
2. E is an item whose projectile is **stuck** → by the stick body's owner: structure →
   its submarine's body (none if the structure has no submarine); submarine → its body;
   item → that item's body; limb → the limb's body; anything else (level wall, character
   collider) → none.
3. E is an item with a body → its body.
4. E is an item with static-body fixtures (`<StaticBody>`, e.g. turrets) inside a
   submarine → the submarine's body.
5. E is a limb → its body. Otherwise none.

### 3.4 Target mass (for `TargetMinMass`)

By the owner of the projectile's stick body: limb → that limb's ragdoll mass (sum of limb
masses, `ragdoll.md` §2.8); character → the character's mass (same value); item → the
stick body's mass; anything else (structure, submarine, level) → +∞. Then, if the stick
body is **not dynamic** (static or kinematic) → +∞.

## 4. Attaching

### 4.1 Attach (source, target)

1. Target := target; source := source (§3.1).
2. Snapped := false through the flag rules (§7.1): on the authority this resets the snap
   timer and, if the flag really changed, queues a server event.
3. Apply the rope's `OnUse` status effects with delta time 1 and world position = the
   rope item's world position (no character, no user).
4. Active.

Nothing else is reset: the ray timer, the launch direction of non-limb sources and the
"current length" keep their old values.

### 4.2 Callers

| Caller | Source | When |
|---|---|---|
| Ranged weapon fire (`handheld-weapons.md` §3.3 step 4) | the weapon item | right after each round is shot |
| Turret launch (`turrets.md` §8 step 4.7) | the turret item | after the projectile hand-off |
| Status-effect item spawn (`status-effects.md` §10.1, positions This/Target) | the source body's **limb** (only when the effect's source body belongs to a limb; for limb attack effects it is the attacking limb) | when the spawned item appears, before it is launched; **[server]** then queues a rope event explicitly (§10) |
| **[client]** rope event (§10) | the entity / limb named by the server | on receipt |

### 4.3 The previous rope when firing again

- **Ranged weapon**: before shooting a round, if the round differs from the weapon's last
  projectile, the last projectile's rope snaps — always, regardless of
  `SnapWhenWeaponFiredAgain` (handheld weapons support only one rope, the one on the last
  projectile).
- **Turret**: per launch iteration, only when the **new** projectile has a rope and the
  last projectile's rope has `SnapWhenWeaponFiredAgain` set, the last one snaps. With it
  off (coilgun harpoons) a turret can hold several ropes at once.

## 5. Update (one tick, `TickSet::Items`)

Order inside one update:

1. **[client]** Reel sound bookkeeping with the **previous** update's reeling flag (§12).
2. Reeling flag := false. Read the user (§3.1).
3. **Validity** (§5.1). 4. **Snapped** (§5.2). 5. **Length and angle** (§5.3).
6. **[client]** Invalidate the item's cached visible size (§11.1).
7. If the target has no projectile component → stop (forces need a projectile).
8. **Collision ray** (§5.4).
9. Force direction d := (target world position − rope start position), normalised when
   its length > 0.001 (else the raw vector); current length L := that length (px).
10. **Projectile pull** (§5.5).
11. If the projectile is **not stuck** → stop.
12. Target mass m_T (§3.4). **Character flags** (§5.6). **Source pull** (§5.7).
    **Target pull** (§5.8).

### 5.1 Validity

If there is no source or no target, the target is removed, the source is a removed
entity or a removed limb, or the user exists and is removed: reset the source (§3.1),
clear the target, inactive, stop. No snap, no sound, no event.

### 5.2 Snapped

If snapped: snap timer += dt; when it reaches `SnapAnimDuration` (≥) → inactive. Stop.
(With f32 dt = 1/60: 0.5 s → 30 updates, 1.0 s → 61 updates.)

### 5.3 Length and angle snaps

- Distance² from the rope start (§3.2) to the target's world position > `MaxLength`² →
  snap (§7.1), stop.
- If `MaxAngle` < 180 and that distance² > 2500 (50 px): if no launch direction exists,
  it becomes the current rope vector (so an item source can never fail this on the first
  check); angle = arccos(clamp(dot of the two **normalised** vectors, −1, 1)) in degrees;
  angle > `MaxAngle` → snap, stop.

### 5.4 Collision ray (`SnapOnCollision`)

Ray timer += dt; only when it **exceeds** 0.2 s (f32: on the 13th update) a ray is cast;
after a clear ray the timer is reset to 0 (so one ray every 13 updates). A hit snaps
(timer not reset; the rope is snapped anyway).

Ray: from the source's **world position** (not the barrel) to the target's world position,
in sim units, closest-hit query (`Submarine.PickBody` rules: zero-length rays (< 0.01 m)
hit nothing, sensors ignored, fixtures with no category or the Item category ignored),
category filter Level | Wall (a fixture passes when its categories are Wall or Level or
both). A fixture is **ignored** when:
- for any body in the projectile's hit list whose owner is a structure (→ its
  submarine) or a submarine: the fixture's body belongs to a map entity of that
  submarine, or is that submarine's body;
- with *target sub* := the stick body's submarine if the projectile is stuck to a
  submarine body, else the target item's submarine: the fixture's body is a map entity
  with a submarine equal to the target sub or the source's submarine, or the fixture's
  body is the target sub's or the source's submarine body.

Everything else blocks: level walls and level objects with Wall/Level fixtures, other
submarines (and docked ones that are separate submarines), map entities without a
submarine.

### 5.5 Projectile pull

If |`ProjectilePullForce`| > 0.001 and the projectile item has a body: force
−d × `ProjectilePullForce` (towards the source) through the capped force helper with the
default cap 64 m/s (§5.9). Applied while flying and while stuck (a stuck projectile is
joined to its target, so the force also reaches the target).

### 5.6 Character flags

If there is a user and the projectile's launcher is **none or has a holdable component**
(handheld weapons, status-effect spawns; not turrets):
- the user is marked **holding a rope**;
- if the stick body belongs to a character (limb or collider), that character is marked
  **dragged by a rope**;
- if the user is in water, the user is marked **hanging on a rope**: this also resets
  all its pull joints, clears its on-ground flag and turns its collider levitation off
  (every tick while it lasts).

Flags and their consumers: §8.

### 5.7 Source pull

Only if |`SourcePullForce`| > 0.001, m_T > `TargetMinMass` and L > `MinPullDistance`,
and the source has a pull body S (§3.3):

**(a) S belongs to a character and there is a user** (a held weapon: S = the holder's
collider):
- Reeling := (user in water **and** user ragdolled) **or** (user not in water **and**
  the stuck-to character exists and is not incapacitated). Not reeling → nothing.
  (A swimmer reels by ragdolling while still aiming; on land the pull only happens
  towards a living, conscious target and only as a "feel" force.)
- F := `SourcePullForce`, × 0.1 when the user is not in water. Length factor
  k := inverse_lerp(0, `MaxLength` / 2, L) (clamped to 0..1). Force := F × k with
  `LerpForces`, else F. Apply d × force to S (cap 64 m/s).
- With the target's pull body T (§3.3) present:
  - target is a character: only if T's and S's velocities are both non-zero:
    - u_T := normalised v_T; m := dot(normalised v_S, u_T). If m < 0 (moving apart):
      apply v_T × min(5 × mass_T, 250) × mass_S × (−m) × (1 − k) to S.
    - f := dot(d, u_T). If f > 0 (target moving away along the rope): apply
      d × |v_T| × mass_S × 25 × f × k to S.
    - Ragdoll catch-up: δ := distance (m) from S to the user's main limb. If δ > 1:
      strength := lerp(10, 64, inverse_lerp(1, 10, δ)); move the main limb towards
      S's position + (sin(−θ_S), cos(−θ_S)) × 0.4 m with that strength (`ragdoll.md`
      §3.2 `MoveToPos`, pulling from the pull joint anchor).
  - target is not a character: apply v_T × mass_S to S (lets the user follow a moving
    submarine).
  (mass_X = body mass, θ_S = S's rotation, all forces through the capped helper with
  cap 64 m/s.)

**(b) Any other S** (turret → submarine body, limb, free item): distance D := source
**world position** to target world position (px); force := lerp(0, `SourcePullForce`,
inverse_lerp(0, `MaxLength` / 2, D)) with `LerpForces`, else `SourcePullForce`; apply
d × force to S (cap 64 m/s).

### 5.8 Target pull

Only if |`TargetPullForce`| > 0.001 and the user is **not ragdolled** (no user counts as
not ragdolled):
1. T := the target's pull body (§3.3); none → stop.
2. v_max := 16 m/s (64 × 0.25); P_max := `MaxLength` / 3; P_min := `MinPullDistance`.
3. If a character is stuck: ragdolled or unconscious (dead counts) → if it is **not in
   water**, v_max := 4.8 m/s (64 × 0.075); otherwise (not ragdolled and not unconscious;
   a paralysed character counts here) → P_min := 50, P_max := 200.
4. P_min := max(P_min, 50). L < P_min → stop. P_max := max(2 × P_min, P_max).
5. Force := lerp(0, `TargetPullForce`, inverse_lerp(P_min, P_max, L)) with `LerpForces`,
   else `TargetPullForce`. Apply −d × force to T with cap v_max.
6. If a character is stuck and it has a collider: reeling := true (also out of water and
   in the air); if the character is in water or on the ground:
   - multiplier := 1; if it is not ragdolled, not incapacitated and
     `IncreaseForceForEscapingTargets` is set: a := dot(normalised target movement,
     d) (target movement = the character's `TargetMovement`, `animation.md` §4; a zero
     movement normalises to NaN, the comparison fails and the multiplier stays 1); if
     a > 0: multiplier := max(|target movement| × max(ln(mass / 10), 1) × 2.5 × a, 1)
     (mass = the character's mass, natural log);
   - apply −d × force × multiplier to the collider with cap v_max.

### 5.9 Capped force helper (as used here)

Owned by `physics.md` §6.6, which now states the same exact rule (one helper for every
capped force in the game, not a rope-specific variant). The exact rule matters for every rope force: non-dynamic
bodies and invalid caps ignore the force; |F|² < 0.01 is ignored; Δv := F / mass × step
(f32 1/60); if |v + Δv| > cap: when F points along the current velocity (dot > 0) the
added velocity is clamped to max(cap − |v|, 0); else when F points along the new
velocity it is clamped to cap + |v|; slowing forces are otherwise not limited. The
(possibly reduced) force is then accumulated on the body for the next physics step.

### 5.10 Broken item update

When the rope item's condition is 0 and the item runs broken updates, the rope only
advances the snap timer (§5.2) — no checks, no forces.

## 6. Length model

There is no rope length variable, no reeling in or out by input or signal, and no reel
speed. "Reeling" means the source pull (§5.7) or target pull (§5.8) is acting; it stops
by itself below the minimum pull distance and the rope never limits the distance
(`MaxLength` only snaps it). `MinPullDistance` is the only "rest length".

## 7. Snapping

### 7.1 The snapped flag

Setting the flag (directly, by `Snap`, by a status effect writing `snapped`, by attach):
1. Unchanged value → nothing.
2. **[client in multiplayer]** → nothing (clients never change it locally; only the
   server event does, §10).
3. **[server]** if the rope item is not removed, queue a rope event (it is written later
   with the state at send time).
4. Store. False → snap timer := 0. True with both ends present and different →
   **[client, i.e. single player]** play the snap sound at the source's and at the
   target's world position (§12).

### 7.2 Every snap trigger

| Trigger | Where | Condition |
|---|---|---|
| Too long | rope update §5.3 | distance > `MaxLength` |
| Turned away | rope update §5.3 | `MaxAngle` < 180, distance > 50 px, angle > `MaxAngle` |
| Obstacle | rope update §5.4 | `SnapOnCollision` and a blocking fixture on the line |
| Projectile unsticks | `projectiles.md` §10 | stick target removed, prismatic joint slid too far, joint broken (`JointBreakPoint`), dropped by a character, component removed |
| New round | `handheld-weapons.md` §3.3 | a different round is fired from the same ranged weapon |
| Fired again | `turrets.md` §7.2 step 9 | new projectile has a rope, old rope has `SnapWhenWeaponFiredAgain` |
| Not aimed | holdable update (`Items`) | weapon in the holder's hands, not aiming (aim input up, no aim position, the holder cannot aim, or usage blocked by another ranged weapon), `SnapWhenNotAimed`, and the rope item is **not** in an inventory |
| Not in hands | holdable update | weapon equipped but not in a hand slot |
| Weapon dropped | holdable drop (`inventory.md` §8.3) | always |
| Enemy AI new attack | AI attack-limb change | the previous attack limb's attack has `SnapRopeOnNewAttack` (default **true**; all 45 vanilla uses are `True`) → its limb's rope; choosing the same limb again while that attack's cooldown ≤ 0 also snaps it. Every AI state change clears the attack limb, so it snaps too |
| Enemy AI releases targets | on damage ≥ the AI's damage threshold, or entering the Hiding state | the attack limb's rope and the ropes of every held item |
| Human AI combat | each combat act while the bot is holding a rope and its post-shot aim hold has run out | the rope of the first inventory item (recursive) whose holdable has a rope |
| Status effects | `snapped="true"` property effects (vanilla timers, §14) | |

What does **not** snap a rope: moving the weapon from the hands into a plain (`Any`)
inventory slot (unequipping makes the holdable inactive, so it stops checking; the rope
keeps pulling, with the holder's collider as the source body, until another trigger), the target dying, the projectile flying without sticking (only the
vanilla delayed effects snap that).

### 7.3 Reset without snapping

The validity rule (§5.1) silently detaches the rope when an end or the user is removed.

### 7.4 What a snapped rope does

No checks, no forces, no character flags; the snap timer runs and the component
deactivates after `SnapAnimDuration` (§5.2). The client draws the snap animation (§11.4).
Items themselves are not removed by the rope; vanilla removes them with status effects
(§14).

## 8. Character rope flags

Three flags per character controller, each with a "set this tick" companion:
**holding a rope**, **hanging on a rope**, **dragged by a rope**. The rope update
(`Items`) sets both the flag and its companion (§5.6). At the end of every animation
controller update (`Animation` stage, after the controller update, `animation.md` §2),
each flag whose companion is not set is cleared, then all companions are cleared. A
humanoid in simple physics clears all three flags directly (`animation.md` §5 step 10).
Characters that do not run their animation update keep their flags.

Consequence: a flag set in tick N's item stage stays set through tick N+1's character
stage and is cleared in tick N+1's animation stage unless the rope set it again in
between.

Consumers (owned by the specs named):

| Flag | Effect |
|---|---|
| hanging | stun reads the health stun, not 1.0, while ragdolled (`ragdoll.md` §9.1, `character-health.md` §10.1); "knocked down or ragdolled" and the talent "ragdolled" condition ignore a hanging ragdoll; toggling ragdoll does not set the 0.2 s lock and does not fire the OnRagdoll talent hook (`ragdoll.md` §9.3); floor standing ignored (`ragdoll.md` §6.3); levitation off (`ragdoll.md` §6.5; humanoid `animation.md` §5 step 2, fish §16.2 step 4); **[client]** network correction tolerance 0.01 instead of 0.2 for remote characters (`physics-body-net.md` §8.2) |
| holding | can aim while ragdolled, but only when also hanging (a ragdoll that is not hanging is "knocked down or ragdolled" and cannot aim, so on land ragdolling still snaps via "not aimed"); cannot run (`animation.md` §4.1); the holdable aims at the rope item (the target position is the rope item's position relative to the holder's space, `animation.md` §12.2) instead of the cursor; **[client]** ranged weapon crosshair hidden; human AI combat snaps (§7.2) |
| dragged | **[server]** a dead character's position updates are not slowed down: normally a dead character's update interval is doubled with a minimum of 0.1 s; while dragged by a rope it keeps the live interval (character network spec) |

## 9. AI hooks (for the AI spec)

- Item cleanup objective: never picks up an item whose rope is active and not snapped.
- Enemy AI and human AI snaps: §7.2.

## 10. Network

Rope event (server → client, item component event; framing and byte parity belong to the
network spec):
1. snapped (message boolean);
2. if not snapped: target entity id (u16; null id when none); source: a non-removed
   entity → its id (u16) and limb index 0 (u8); a limb whose character is not removed →
   the character's id and the limb's index in that character's limb array (u8);
   otherwise the null id and 0.

Queued: by the flag rule on the server (§7.1) and by the status-effect spawn path after
attaching (§4.2). A **fresh** rope attached by a weapon or turret produces **no** rope
event (its flag was already false); clients attach it themselves when they replay the
same launch (ranged weapon use from synced input, turret launch event). A reused
projectile whose rope was snapped before does produce one.

Client read: snapped flag := the value **directly** (no setter: no sound, no timer reset,
no activation). If not snapped: read the ids; the target must be an existing item (else
stop). Source: a character with a valid limb index → attach to that limb **and** mark
that source character as dragged by a rope (one-cycle flag); any other positioned
entity → attach to it; unknown → nothing. Attaching on the client applies the rope's
`OnUse` effects again (their `snapped` writes are ignored on clients).

Clients run the full update and its forces (prediction); their own snap triggers do
nothing (§7.1 step 2), so a client keeps pulling until the server's event arrives.

## 11. Drawing (client rendering hook)

The rope is a drawable component of its item; it draws every frame regardless of being
active (`map-entity-prefabs.md` §4.8).

### 11.1 Visibility and draw size

Draw size = (|target draw x − start x|, |target draw y − start y|) × 2.2, with the
logic start position (§3.2); zero without both ends. Used for the item's visible
extents; recomputed whenever the update invalidates the cache (§5 step 6).

Nothing is drawn when the target is none or removed, the target is in an inventory, or
the source is a removed limb or a removed entity.

### 11.2 Start and end points (draw space, y down)

- Start: the start position of §3.2 using **draw** (interpolated) positions — item draw
  position for items, the limb body's draw position for limbs — then y negated. For a
  turret source: plus the unit vector at the firing rotation × barrel sprite height ×
  barrel sprite relative origin y × item scale × `BarrelLengthMultiplier` (only with a
  barrel sprite), minus the turret's recoil offset (`turrets.md` §13).
- End: target draw position + R(target body angle) · o, with o := target sprite size ×
  target scale × (`Origin` − (0.5, 0.5)), o.x negated when the target body faces left;
  R rotates counter-clockwise in world space; then y negated. (Requires the target to
  have a body; every vanilla rope item has one.)

### 11.3 The line

Depth: with a line sprite, min(item draw depth + (line sprite depth − item sprite
depth), 0.999); without one, item sprite depth + 0.001. Colour: always `SpriteColor`
(an override colour passed to the item draw is **not** used for the line).

- No line texture → a solid line of the given width.
- **Stretched** (`Tile` false): one textured quad from start to end.
- **Tiled**: s := sprite width (px); for x = 0, s, 2s, … while x ≤ length − s: a quad
  from start + dir × (x − 5) to start + dir × (x + s) (each piece is s + 5 long and
  overlaps the previous by 5 px); then, if length − x > 0, a last quad from
  start + dir × (x − 5) to the end.

A textured quad from a to b: destination rectangle at (trunc a.x, trunc a.y) with
width trunc |b − a| and height = line width, the whole sprite source rectangle stretched
into it, rotated by atan2(b − a) about (0, source height / 2) (the line is centred on
a–b), no flip.

### 11.4 Snap animation

s := 1 − snap timer / `SnapAnimDuration`; width := trunc(`SpriteWidth` × s); w := vector
from the start point to the target's draw position (not the end point). If width > 0:
with `BreakFromMiddle`, h := s / 2 and draw end − w × h → end; always draw start →
start + w × h (h = s without `BreakFromMiddle`). So the rope shrinks back towards the
source (and towards the end when breaking from the middle) while thinning.

### 11.5 Start and end sprites

Angle := atan2 of (end − start) in draw space. The start sprite is drawn at the start
point; the end sprite at the end point, only while not snapped or with
`BreakFromMiddle` (so after snapping an end sprite stays visible until the item goes
away). Colour: the override colour if given, else `SpriteColor`; depth min(item draw
depth + (sprite depth − item sprite depth), 0.999); scale 1; their own origins.

## 12. Sounds (hook; playback owned by `world-audio.md` §6.7)

- Snap sound: §7.1 step 4. Derived consequence: in multiplayer clients never play it
  (the event read bypasses the setter); single player plays it twice.
- Reel sound: driven by the reeling flag of the previous update (source reeling §5.7 a,
  or target pull reaching a character collider §5.8 step 6), not snapped; looped at the
  source's world position; gain from inverse_lerp(`MinPullDistance`, `MaxLength`, L^1.5),
  pitch lerp over `ReelSoundPitchSlide` by inverse_lerp(`MinPullDistance`, `MaxLength`,
  L), L = the last computed length. Otherwise faded out. Removing the component fades
  it out and releases the sprites.

## 13. Constants

| Constant | Value | Use |
|---|---|---|
| Ray interval | > 0.2 s (13 updates at f32 1/60) | §5.4 |
| Angle check minimum | 2500 px² (50 px) | §5.3 |
| Force normalisation threshold | 0.001 px | §5 step 9 |
| Force "non-zero" threshold | 0.001 | §5.5–§5.8 |
| Land source force factor | 0.1 | §5.7 a |
| Counter-force multiplier, cap | 5, 250 | §5.7 a |
| Same-direction multiplier | 25 | §5.7 a |
| Catch-up distances, strengths, offset | 1–10 m, 10–64, 0.4 m | §5.7 a |
| Max body velocity | 64 m/s | all caps |
| Target pull caps | 64 × 0.25 = 16, 64 × 0.075 = 4.8 m/s | §5.8 |
| Absolute minimum pull distance | 50 px | §5.8 |
| Live target max pull distance | 200 px | §5.8 |
| Escape multiplier constant | 2.5; mass factor max(ln(mass/10), 1) | §5.8 |
| Draw size margin | × 2.2 | §11.1 |
| Tile overlap | 5 px | §11.3 |
| Depth cap | 0.999; no-sprite offset 0.001 | §11.3 |
| Reel pitch limits | 0.25 … 4.0 | §2.2 |

## 14. Vanilla values

Masses: body size × item scale (`physics.md` §3.2).

| Item (file) | Launched by | Projectile / pull | Source / target / projectile force | Max length | Other rope attributes | Rope status effects |
|---|---|---|---|---|---|---|
| `spear`, `alienspear`, `spearunique` (weapons.xml) | `harpoongun` (handheld, `launchimpulse` 20) | spear impulse 5 / 5 / 20; body 160×10, scale 0.5, density 12 / 30 / 30 → 0.48 / 1.2 / 1.2 kg | 300 / 150 / 5 | 1500 | `snaponcollision` false, `targetminmass` 10, `lerpforces`, `snapanimduration` 0.5, width 3, tiled, origin 0.05,0.5, pitch 1.0–2.25 | OnUse: snap after 1 s unless stuck (checked always) |
| `guardianspear` (alienitems.xml) | `guardianhookcannon` (Fractal Guardian's handheld) | impulse 25; 70×20, scale 0.5, density 20 → 0.7 kg | 0 / 300 / 5 | 1000 | `targetminmass` 0, `lerpforces`, `SnapWhenNotAimed` false, snap anim 0.5, width 8, tiled, origin 0.30,0.5, pitch 1.0–2.25 | snap after 1 s unless stuck; snap after 45 s; remove 1 s after snapping |
| `coilgunharpoon` (coilgun.xml) | coilgun turret (`launchimpulse` 80) | impulse 0; 160×10, scale 0.5, density 20 → 0.8 kg | 20000 / 20000 / 5 | 8000 | `IncreaseForceForEscapingTargets` false, `lerpforces`, `BarrelLengthMultiplier` 0.85, `SnapWhenWeaponFiredAgain` false, width 8, tiled, origin 0.05,0.5; pitch attribute on `<ReelSound>` (ignored → 1,1) | snap after 20 s; remove 1 s after snapping while the projectile is active (And with `IsActive`); snap after 5 s unless stuck |
| `coilgunharpoonstrong` (coilgun.xml, variant of the above) | coilgun with `coilgunharpoonbox_strong` (enemy sub tethers) | as parent | **200000** / 20000 / 5 | 8000 | `MinPullDistance` **2000**, `snaponcollision` false, width 16 | the variant's first `<StatusEffect>` merges into the parent's first (`content-packages.md` §5.3): snap after **60 s**; the others inherited |
| `railgunharpoon` (railgun.xml) | railgun turret | impulse 50; 215×30, scale 0.5, density 30 | 60000 / 80000 / 10 | 8000 | `IncreaseForceForEscapingTargets` false, `lerpforces`, `BarrelLengthMultiplier` 0.3, width 10, tiled, origin 0.05,0.5; pitch on `<ReelSound>` (ignored) | as `coilgunharpoon` |
| `tonguetendon` (alienitems.xml) | Latcher "Tongue" limb attack (OnFailure, delay 0.2 s, spawn This, rotation Collider) | impulse 60; circle r 100, density 10 → 31.42 kg; sticks to structures | 0 / 200000 / 0 | 5000 | `maxangle` 60, `snaponcollision` false, `lerpforces`, `breakfrommiddle` false, width 256 tiled, end sprite | snap after 14 s; remove 1 s after snapping; snap after 3 s unless stuck |
| `tonguetendoncharacter` (alienitems.xml) | Latcher "CharacterTongueAttack" limb | as above; sticks to characters | 0 / 500 / 0 | 3000 | `maxangle` 60, `lerpforces` false, others as above | snap after 5 s; remove 1 s after snapping; snap after 3 s unless stuck |
| `fleshguntendon1` (thalamusitems.xml) | `fleshgun1` turret | impulse 50; circle r 10, density 35 | 0 / 40000 / 10 | 10000 | `snaponcollision` true, width 30, tiled, end sprite; defaults otherwise (no lerp) | snap after 300 s; remove 1 s after snapping; snap after 5 s unless stuck; OnDeath (= item broken): snap + gore |

Related data: the coilgun and railgun harpoon projectiles apply a "drag" affliction to the
use target while `snapped` is false and the target's mass is below 200 (projectile
`OnActive` effect with conditionals). No vanilla grappling hook exists; the only "hang"
use is a harpoon gun spear stuck while the shooter is in water (§15.1).

## 15. Worked examples

Human collider (`Human` ragdoll: radius 30, height 110, limb scale 0.5, density 10):
r 0.15 m, h 0.55 m, capsule mass 10 × (0.3 × 0.55) + 2 × 10 × π × 0.15² = 3.06372 kg.
Crawler collider (radius 50, height 120, limb scale 0.65): 11.70661 kg. Ragdoll masses
(sum of limbs, from the install test in `ragdoll.md` status): human 10.8, crawler 23.1,
hammerhead 197.8 kg. dt = 1/60.

### 15.1 Harpoon gun spear into a submarine hull, swimmer reels in

1. Fire: impulse (20 + 5) × 0.48 kg → 25 m/s (`projectiles.md` §5). Attach: source =
   the harpoon gun, target = the spear; OnUse: delayed "snap unless stuck" fires after
   61 ticks (`status-effects.md` §8) unless the spear sticks first (the checked-always
   condition then removes the entry).
2. Flight: projectile pull 5 N backwards → Δv = 5 / 0.48 / 60 = 0.17361 m/s per tick
   (slowing, not capped). No collision ray (`snaponcollision` false).
3. The spear sticks to the submarine's outer hull (stick body = the submarine body,
   dynamic) at L = 600 px from the barrel. m_T = +∞ > 10; L > 200 → source pull allowed.
4. Flags: user exists, launcher has a holdable → holding; user in water → hanging.
5. Not ragdolled: reeling false → no source force. Target pull: user not ragdolled;
   T = the submarine body; P_min = max(200, 50) = 200; L ≥ 200; P_max = max(400,
   1500/3 = 500) = 500; force = 150 × inverse_lerp(200, 500, 600) = 150 × 1 = 150 N on
   the submarine (cap 16 m/s; negligible for a submarine).
6. The player ragdolls while holding aim (allowed while holding a rope): reeling true.
   F = 300 (in water); k = inverse_lerp(0, 750, 600) = 0.8 → 240 N towards the spear on
   the collider: Δv = 240 / 3.06372 / 60 = 1.30560 m/s per tick before drag. Submarine
   at rest → v_T × mass_S = 0 → ignored (|F|² < 0.01). Submarine drifting at (2, 0) m/s →
   extra (6.127, 0) N. Target pull now skipped (user ragdolled).
7. Next update's reel sound: gain = inverse_lerp(200, 1500, 600^1.5 = 14696.9) = 1;
   pitch = lerp(1.0, 2.25, inverse_lerp(200, 1500, 600) = 0.30769) = 1.38462.
8. At L = 300 px: k = 0.4 → 120 N. At L ≤ 200 px the source pull stops.
9. Releasing aim: holdable sees "not aiming", `SnapWhenNotAimed`, spear not in an
   inventory → snap; single player plays the snap sound at the gun and at the spear;
   width trunc(3 × (1 − t/0.5)) is 2 from t ≈ 0.17 s and 0 from t ≈ 0.33 s (nothing
   drawn from then on); component inactive after 30 updates.

### 15.2 Spear into a fleeing crawler (target pull)

Shooter underwater, not ragdolled; spear stuck in a crawler limb at L = 800 px; the
crawler swims straight away along d with target movement 4 m/s.
1. m_T = 23.1 > 10; L > 200; shooter in water and not ragdolled → no source force.
2. Flags: holding (shooter), dragged (crawler), hanging (shooter).
3. Target pull: live target → P_min 50, P_max max(100, 200) = 200; inverse_lerp(50,
   200, 800) = 1 → 150 N on the stuck limb (cap 16 m/s).
4. Collider (in water): a = 1; mass factor max(ln 2.31 = 0.837, 1) = 1; multiplier =
   max(4 × 1 × 2.5 × 1, 1) = 10 → 1500 N on the crawler collider: Δv = 1500 / 11.70661
   / 60 = 2.13554 m/s per tick towards the shooter (opposes the 4 m/s velocity, so the
   cap does not cut it). Reeling true → reel sound, pitch lerp(1, 2.25, 0.46154) =
   1.57692.
5. Same shot on land (shooter not in water, crawler alive): source reeling with
   F = 300 × 0.1 = 30, k = inverse_lerp(0, 750, 800) = 1 → 30 N on the shooter's
   collider (Δv 0.16320 m/s per tick); the velocity terms run only while both bodies
   move.

### 15.3 Coilgun harpoon on a hammerhead (submarine pulled)

1. Launch: impulse 80 × 0.8 kg → capped at 60.8 m/s. Firing a second harpoon does not
   snap the first (`SnapWhenWeaponFiredAgain` false).
2. Stuck in a hammerhead limb at D = L = 3000 px. m_T = 197.8 > 30, L > 200.
3. No character flags (launcher is a turret).
4. Source pull, branch (b): S = the submarine body (turret static fixtures); force =
   20000 × inverse_lerp(0, 4000, 3000) = 15000 N along d on the submarine.
5. Target pull (gunner not ragdolled, or no gunner): live target → full 20000 N on the
   limb (cap 16 m/s); collider (in water) × 1 (escaping increase off).
6. Collision ray every 13 updates from the turret's world position; the own submarine
   is ignored, a level wall in between snaps the rope.
7. Auto-snap after 1201 ticks (20 s); removal 61 ticks after snapping while the
   projectile is still active. `coilgunharpoonstrong`: source force 200000 × k, but none
   below 2000 px; auto-snap after 3601 ticks (60 s).

### 15.4 Latcher tongue on a submarine

1. The Tongue limb's attack fires its OnFailure effect 0.2 s later: spawn
   `tonguetendon` at the limb; attach to the limb (launch direction = (cos, sin) of the
   limb angle; sprite orientation 90° → offset 0); **[server]** rope event; launch with
   impulse 60 × 31.4159 kg → 60 m/s; user = the Latcher.
2. While the rope is longer than 50 px, a direction more than 60° from the launch
   direction snaps it.
3. Stuck on a hull structure: T = the structure's submarine body. Source pull 0. Target
   pull with lerp: P_min 200, P_max max(400, 1666.67) = 1666.67; at L = 1000:
   200000 × 800 / 1466.67 = 109090.9 N towards the Latcher (cap 16 m/s). Projectile pull
   0.
4. Flags: launcher none → the Latcher is holding, and hanging when in water
   (levitation off, pull joints reset each tick).
5. Snaps: after 841 ticks (14 s); after 181 ticks (3 s) if still not stuck; when the
   Latcher picks another attack or changes AI state; when hit hard enough.
6. Draw: 256 px wide line, tiles of 480 px (+5 overlap), end sprite at the tendon; on
   snap the line retracts towards the Latcher over 1 s and the end sprite disappears
   (`breakfrommiddle` false).

### 15.5 Drawing a spear rope

Spear sprite 168 × 11, scale 0.5, rope origin 0.05: o.x = (0.05 − 0.5) × 168 × 0.5 =
−37.8 px → the rope ends 37.8 px behind the spear centre (mirrored when facing left).
Rope length 600 px, line sprite 174 px wide, tiled: pieces [−5, 174], [169, 348],
[343, 522], then leftover 78 → [517, 600]; each 3 px thick. Depth = item draw depth +
(0.57 − 0.55).

## 16. Edge cases and quirks to reproduce

- Clients ignore every local change of the snapped flag (§7.1); only events change it.
  A client's snap timer is never reset by an event, so a reused rope that snaps again
  may skip its snap animation on clients (visual).
- The client event read marks the **source** character as dragged by a rope (§10).
- The launch direction of item sources persists across attachments (§3.1); only matters
  with `MaxAngle` < 180 on an item-launched rope (none in vanilla).
- The ray timer and the current length are not reset on attach.
- A projectile stuck to a character's collider (not a limb) has no target pull body →
  no target pull; its mass still counts for the source pull.
- With a ragdolled user the target pull is skipped entirely (also for turret gunners).
- The source pull branch (b) measures the distance from the source's world position
  (turret centre), while d uses the barrel pivot.
- A ranged weapon equipped in a non-hand equip slot snaps its rope; moving it from the
  hands to a plain (`Any`) inventory slot does not (§7.2).
- The line ignores the draw override colour; end sprites keep drawing after a snap with
  `BreakFromMiddle`.
- `ReelSoundPitchSlide` on `<ReelSound>` has no effect (coilgun/railgun harpoons).
- A rope without a projectile component on its target only does the length/angle snaps.

## 17. What Abyssal must reproduce exactly vs. may change

Exact: the attach callers and their snap-before-fire rules, the update order, every snap
condition (including the 13-update ray, the angle rule and the f32 timers), the three
force formulas with their caps and conditions, pull-body and target-mass selection, the
character flag lifecycle and its consumers, the network event layout and the client
read rules (attach and drag-flag side effect). May change: drawing details (tile
overlap, truncation) only if a screenshot parity test still passes; the client snap
sound in multiplayer and the stale client snap timer are presentation-only (see
Decisions).

## 18. Test plan

Hand-written fixtures: a "launcher" item with a ranged weapon and a holdable (barrel
offset), a turret item with a static body on a submarine body, a projectile item with a
rectangle body, a `<Rope>` and a `<Projectile>`, a humanoid character fixture (collider
3.06 kg), a creature fixture with limbs, a static level wall, a second submarine body.

1. **Parse**: defaults of §2.1/§2.2; `snapped="true"` attribute ignored; pitch slide
   clamped (0.1,5 → 0.25,4); `<ReelSound ReelSoundPitchSlide=…>` ignored.
2. **Attach**: OnUse effects applied once per attach with the item position; no rope
   event for a fresh rope; event for a re-attached snapped rope; limb source sets the
   limb's attached rope and launch direction (sprite orientation 90° and NaN cases).
3. **Validity**: removing the target, the source limb or the user deactivates without a
   snap or sound.
4. **Length / angle**: snap at `MaxLength` + 1 px; no angle check at 49 px; 61° vs 60°.
5. **Ray**: rays on updates 13, 26, …; a level wall between → snap; own submarine, the
   target's submarine and submarines in the hit list ignored; a third submarine snaps.
6. **Projectile pull**: 5 N on 0.48 kg → Δv 0.17361 m/s per tick, applied unstuck.
7. **Source pull**: §15.1 numbers (240 N, Δv 1.30560); land factor 0.1 with a live and
   with an incapacitated target; velocity terms with chosen velocities; catch-up move
   when the main limb is 2 m away (strength lerp(10, 64, 1/9) = 16.0); branch (b) with a
   turret (§15.3: 15000 N on the submarine body).
8. **Target pull**: §15.2 numbers; ragdolled target out of water capped at 4.8 m/s;
   P_min/P_max rules for live and dead targets; zero target movement → multiplier 1;
   skipped with a ragdolled user.
9. **Mass gate**: spear in a 2 kg item → no source pull (2 < 10); static stick body → ∞.
10. **Flags**: set in `Items`, visible in the next `Characters`, cleared in the next
    `Animation` when not renewed; turret launches set none.
11. **Snap triggers**: each row of §7.2 with a fixture; the snap timer deactivates after
    30 updates at 0.5 s.
12. **Network**: write/read round trip of the event for item and limb sources and the
    null cases; the client read sets the flag without sound and marks the source
    character dragged.
13. **Drawing (client hook)**: tile segments of §15.5; snap animation endpoints at
    s = 0.5 with and without `BreakFromMiddle`; end point offset with facing left.
14. **Parity (install, `#[ignore]`)**: load the vanilla rope items and compare §14,
    including the variant merge of `coilgunharpoonstrong` (60 s timer). In the original,
    log rope length and the shooter collider velocity per tick for a harpoon reel
    (§15.1 set-up) and compare.

## 19. UNVERIFIED (needs the running game)

- Swimmers reel only while ragdolled (§5.7 a): derived; check in single player that
  holding aim alone does not move the swimmer and that ragdolling does.
- Multiplayer clients never hear the snap sound (§12): derived; check with a dedicated
  server and a client firing a harpoon gun until it snaps.
- Moving a harpoon gun from the hands into a plain inventory slot keeps the rope
  pulling (§7.2): derived; check in single player.
- Exact reel trajectory (water drag and the ragdoll interplay): needs the per-tick trace
  of test 14.

## Decisions for the user

**Decided (user, 2026-12-21):** 1 — play the snap sound on the client when the event flips the snapped flag; 2 — reset the client snap timer on the event. Both are client-side presentation only (no protocol change); implement with multiplayer (phase 6).

1. **Client snap sound in multiplayer** (§12): the original never plays it on clients.
   Reproduce the silence (strict parity) or play it on the client when the event flips
   the flag (better feedback, no protocol change)?
2. **Stale client snap timer** (§16): reproduce (snap animation may be skipped for a
   reused spear on clients) or reset the timer on the event? Visual only.

## Ledger notes (to apply)

- `S/Items/Components/Rope.cs` — studying, reference: "Rope data, ends and launch
  direction, attach, update order, length/angle/ray snaps, projectile/source/target pull
  formulas, pull bodies and target mass, character rope flags, snapped flag rules.
  (spec: docs/specs/ropes.md §2–§8)"
- `C/Items/Components/Rope.cs` — studying, reference: "Client attributes, sprites,
  draw size, start/end points, tiled line, snap animation, end sprites, reel/snap
  sounds, client event read (attach, drag flag on the source). (spec:
  docs/specs/ropes.md §2.2, §10–§12)"
- `V/Items/Components/Rope.cs` — studying, reference: "Rope event write: snapped, target
  id, source id + limb index. (spec: docs/specs/ropes.md §10)"
- `S/Items/Components/Holdable/Holdable.cs` — add to notes: "Rope of the last
  projectile; aim at the rope item while holding a rope; snap when not aimed, not in
  hands, dropped. (spec: docs/specs/ropes.md §7.2, §8)"
- `S/Items/Components/Holdable/RangedWeapon.cs` — add to notes: "Snap the previous
  round's rope, attach the new one. (spec: docs/specs/ropes.md §4)"
- `C/Items/Components/Holdable/RangedWeapon.cs` — add to notes: "Crosshair hidden while
  holding a rope. (spec: docs/specs/ropes.md §8)"
- `S/Items/Components/Turret.cs` — add to notes: "Snap when fired again, attach. (spec:
  docs/specs/ropes.md §4)"
- `S/Items/Components/Projectile.cs` — add to notes: "Unstick snaps the rope. (spec:
  docs/specs/ropes.md §7.2)"
- `S/StatusEffects/StatusEffect.cs` — add to notes: "Spawned rope items attach to the
  source limb, server event. (spec: docs/specs/ropes.md §4.2)"
- `S/Characters/Animation/Ragdoll.cs`, `S/Characters/Animation/AnimController.cs`,
  `S/Characters/Animation/HumanoidAnimController.cs`,
  `S/Characters/Animation/FishAnimController.cs` — add to notes: "Rope flags (holding,
  hanging, dragged), their per-cycle reset, hang side effects. (spec:
  docs/specs/ropes.md §5.6, §8)"
- `C/Characters/Animation/Ragdoll.cs`, `S/Characters/Character.cs`,
  `S/Characters/Talents/Abilities/AbilityConditionals/AbilityConditionDataless/AbilityConditionRagdolled.cs`
  — add to notes: "Rope flag consumers. (spec: docs/specs/ropes.md §8)"
- `V/Characters/CharacterNetworking.cs` — add to notes: "Dead character position
  interval doubled (min 0.1 s) unless dragged by a rope. (spec: docs/specs/ropes.md §8)"
- `S/Characters/Limb.cs`, `S/Characters/Attack.cs`, `S/Characters/AI/EnemyAIController.cs`,
  `S/Characters/AI/Objectives/AIObjectiveCombat.cs`,
  `S/Characters/AI/Objectives/AIObjectiveCleanupItems.cs` — add to notes: "Limb attached
  rope, SnapRopeOnNewAttack, AI snaps and cleanup filter. (spec: docs/specs/ropes.md
  §7.2, §9)"
- `S/Map/Submarine.cs` — add to notes: "PickBody category filter and custom predicate as
  used by rope rays. (spec: docs/specs/ropes.md §5.4)"
- `S/Physics/PhysicsBody.cs` — add to notes: "Capped force rule used by ropes. (spec:
  docs/specs/ropes.md §5.9)"
- `C/GUI/GUI.cs` — add to notes: "Textured line quad (truncated rectangle, centred
  origin). (spec: docs/specs/ropes.md §11.3)"

## Implementation status (Abyssal)

Implemented from this spec only (2026-12-21) in `crates/abyssal-sim/src/sim/ropes/`
(`rules.rs` data and formulas, `mod.rs` the component, update, snaps and flags), with hooks in
`sim/weapons/ranged.rs` (snap the last round's rope, attach), `weapons/turret.rs` (§4.3 turret
rule and attach), `weapons/projectile.rs` (unstick snaps), `weapons/hold/mod.rs` (not aimed,
not in hands, dropped; aiming while ragdolled when holding and hanging),
`weapons/mod.rs` (rope and projectile in activation order), `effects/props.rs`
(`snapped` read and written through the setter). Client: `crates/abyssal/src/view/items/ropes.rs`
(line, tiles, snap animation, start/end sprites) and `view/audio/ropes.rs` (snap and reel
sounds).

Done: §2 data (`ReelSoundPitchSlide` only from `<Rope>`, clamped); §3 ends, start position
(turret barrel pivot, held ranged weapon barrel), pull bodies, target mass; §4.1 attach with
`OnUse` effects; §4.3 both rules; §5 the whole update (validity, snap timer, length/angle,
13-update ray, projectile/source/target pulls with the §5.9 capped helper, character flags
with the hang side effects); §7 the flag setter and the triggers of handheld weapons, turrets,
projectiles and effects; §8 flags and their reset after the animation stage; §11 drawing;
§12 sounds (single player).

Deviations: the turret start point's barrel length and recoil offset are not added when
drawing (§11.2), the end offset is rotated by the body angle without the facing-left mirror,
and a limb source's sprite orientation is taken as 90° (§3.1). The turret's "previous
projectile" is the last entry of its active projectile list. The ray ignores hidden-space
interior bodies by height. Ropes are created on an item the first time one is attached.

Spec contradictions settled 2026-12-21, code changed the same day:
- §5.9 / `physics.md` §6.6: `physics::limit_force` now follows the exact rule for every
  caller (trigger on |v + Δv|, clamp to max(cap − |v|, 0) along the motion, cap + |v| for a
  turning or reversing force, |F|² < 0.01 dropped, range check after clamping). The
  rope-local copy is gone; ropes use the shared helper on dynamic bodies.
- §1 order: each rope keeps whether its projectile joined the update list first
  (`Rope::projectile_first`, set when the rope activates and cleared when the projectile
  activates while the rope is active); `weapons::update_weapons` runs the two in that order.
  Handheld weapons and turrets: projectile, then rope; a rope attached to a resting
  projectile, or a projectile re-fired during the snap animation: rope first.
- Install test: the spear came loose through the slide rule because the prismatic stick
  joint had limits ±max translation. The limits are now 0 and 0 (`projectiles.md` §10); the
  Humpback spear stays stuck for 120 ticks of reeling and pulls the crawler about 340 px.

Not yet (hooks): the status-effect spawn caller with limb sources and its event (§4.2), enemy
and human AI snaps (§7.2, §9), the network event and client read (§10), the two multiplayer
decisions (snap sound, stale timer; hook at `ropes::set_snapped`), flag consumers outside
aiming (stun, "knocked down", running, holdable aiming at the rope item, crosshair, network
tolerance, dead-character update interval), broken item updates (§5.10).

Tests: unit tests in `ropes/rules.rs` (§2 parsing, §5.9 helper, §15.1, §15.2, §15.3 (b),
§15.4 target pull, catch-up, angle, §15.5 tiles, snap pieces); `crates/abyssal-sim/tests/ropes.rs`
(fired spear attaches, sticks in a wall, pulls the sub body, holding flag, snap when not aimed
with the event, 30-update snap animation; `MaxLength` snap; `snapped` property; activation
order); `physics.rs` `force_limit` (the §6.6 cases);
`view/items/ropes.rs` (quad); ignored install test `tests/ropes_install.rs` (§14 values;
Humpback harpoon spear stays stuck while it reels a crawler in).

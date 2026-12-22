# Holdable items: holding, aiming, placement in the hands, wall attaching (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the generic **holdable**
item component of the original (`<Holdable>` and the components derived from it,
`<MeleeWeapon>` and `<Throwable>`): its data, what it does every update while an item is
held in the hands or worn in a head or clothes slot, how the animation controller places a
held item and the holding hands after the physics step (hold and aim positions, angles,
handles, two-handed items, smoothing, swing noise, equip rotation, the pusher body), its use
and secondary use, attaching to walls (placement position, rules, limits, network), and the
sounds it triggers.

Not here (linked): picking up, timed detaching, equip/unequip bookkeeping and dropping
(`inventory.md` §6.9, §7.2–§7.4, §8.3); weapon behaviour on top of the hold pose
(`handheld-weapons.md`: ranged §3, melee wind-up and swing §4, throwing §5); hand and arm IK,
aim source, aim wobble and the per-tick controller (`animation.md` §7.2, §12); attach state of
level resources and the attach-target lookup (`level-resources.md` §8); loading attached
state from `.sub` files (`submarine-format.md` §3.3.3); the HUD prompt (`character-hud.md`
§13.5); camera offset (`camera.md`); stat values (`character-info.md` §4.7); sound playback
(`world-audio.md` §6).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§17 says how).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Items/Components/Holdable/Holdable.cs` (data, handles, construction, equip, unequip,
  update, swing noise, equip rotation, use, secondary use, attach position, attach rules,
  attach/detach, flip, load, save)
- `C/Items/Components/Holdable/Holdable.cs` (placement preview, HUD prompt hook, attach
  request write, attach state read)
- `V/Items/Components/Holdable/Holdable.cs` (attach state write, attach request read)
- `S/Items/Components/Holdable/Pickable.cs` (base: picker, picking, network prefix)
- `S/Characters/Animation/AnimController.cs` (`HoldItem` queue, post-physics placement,
  aim branch, hold position, hand IK call, rotation smoothing, pusher, aim wobble, shoulder
  joints)
- `S/Characters/Animation/HumanoidAnimController.cs` (aim source; aiming flags cleared)
- `S/Items/Components/Holdable/MeleeWeapon.cs`, `.../Throwable.cs` (their hold calls)
- `S/Characters/Character.cs` (`CanAim`, `HeldItems`, smoothed cursor position)
- `S/Networking/NetConfig.cs` (cursor smoothing for remote players)
- `S/Items/Item.cs` (`FlipX`, `CanBeUnheld`, `IsStuckInHandSlot`)
- `S/Map/Structure.cs` (`GetAttachTarget`), `S/Map/Submarine.cs` (grid size, `RectContains`)
- `S/Items/ItemPrefab.cs` (default interact distance)
- `S/Characters/Params/Ragdoll/RagdollParams.cs` (limb sprite orientation)
- Install data: `Content/Items/Weapons/weapons.xml` (revolver, SMG),
  `Content/Items/Tools/tools.xml` (wrench, flashlight, welding tool),
  `Content/Items/Electricity/signalitems.xml` (attachable signal components),
  `Content/Characters/Human/Ragdolls/HumanDefaultRagdoll.xml` (shoulders, hands)

---

## 1. Overview and tick stages

| Part | Tick stage (`TickSet`) |
|---|---|
| Holdable update (status effects, flip, hold request) | `Items` (component update while active) |
| Melee/throwable hold requests | `Items` (their own update, `handheld-weapons.md`) |
| Placement of queued hold requests: item transform, pusher, hand IK | `PostPhysics` (`animation.md` §13) |
| Use (attach) and secondary use (sprite depth, flip) | `Characters` (character control, `interaction.md` §10.1) |
| Attach request (multiplayer) | client: `Characters`; server: network read, applied at once |
| Preview drawing, HUD prompt | client, draw |

Order inside one tick: the item update queues a **hold request**; the humanoid controller
runs (the hands are "disabled" for the stance code only by the previous placement, §6.7);
physics steps; the post-physics pass places the item at the solved hand and sets the IK
torques that the next physics step applies.

---

## 2. Data

### 2.1 `<Holdable>` attributes

Inherited `Pickable`/`ItemComponent` attributes (`slots`, `pickingtime`, `msg`, `pickkey`,
`selectkey`, `characterusable`, required items, …) are in `inventory.md` §6.2, §7.2 and
`interaction.md` §1.3. `characterusable` defaults to **true** for holdables (read in the
constructor). "Saved" = written to saves and `.sub` files and read back from them.

| Attribute | Default | Saved | Meaning |
|---|---|---|---|
| `holdpos` | 0,0 | no | px → sim (÷100, **not** × item scale). Item centre relative to the holding shoulder when not aiming (x forward, y up, rotated with the hold angle, §6.2 step 7). (0,0) = "no hold pose": the item hangs from the hand (§6.2 step 6). |
| `aimpos` | 0,0 | no | Same, while aiming. (0,0) = the item cannot be aimed (§5.2). |
| `holdangle` | 0 | no | Degrees → radians. Item angle relative to the torso (or hand, §6.2) when not aiming. |
| `aimangle` | 0 | no | Degrees → radians. Added to the aimed angle. |
| `handle1` | 0,0 | no (read directly) | px → sim. Point of the item (item frame, before item scale) held by the **right** hand. |
| `handle2` | = `handle1` | no (read directly) | Point held by the **left** hand. Missing → copy of `handle1`. |
| `aimable` | true | **yes** | Aiming points the item at the cursor; false → aiming holds it along the torso (§6.2 step 4). |
| `controlpose` | false | no | While aiming, the item marks the character as aiming (head and arm poses, `animation.md` §9, §6) and damps the torso in still water (§6.2 step 4). |
| `usehandrotationforholdangle` | false | no | When not aiming, the angle follows the holding hand instead of the torso, and the hands are not IK'd (§6.2). |
| `swingamount` | 0,0 | no | px → sim; amplitude of the swing noise (§5.4). |
| `swingspeed` | 0 | no | Noise speed. |
| `swingwhenholding`, `swingwhenaiming`, `swingwhenusing` | false | no | When the noise applies (§5.4). |
| `equiprotationdegrees` | 90 | no | Degrees; start offset of the equip animation (§5.5). The attribute is the property name `equiprotationdegrees`; there is **no** `equiprotation` attribute (an element writing `equiprotation` is ignored like any unknown attribute). |
| `equiprotationduration` | 0.15 | no | Seconds of the equip animation. |
| `cameraaimoffset` | 0 | **yes** | Camera offset while aiming (`camera.md` §4). |
| `disableheadrotation` | false | no | Read; **nothing reads it** in this version (no effect). |
| `disablewhenrangedweaponequipped` | false | no | Use, aim and secondary use refused while any held item has a `RangedWeapon` (§7). |
| `canbeunheld` | true | **yes** | false → the item is stuck in the hand (`inventory.md` §8.1 step 1; set by swappable prostheses, `prosthetics.md` §5.7). |
| `canpush` | true | **yes** | The pusher may push characters (§6.5). |
| `blocksplayers` | false | no (read directly) | Create a pusher body (§6.5). |
| `attachable` | false | no | Can be attached to walls (§8). Forces the component's HUD on when equipped. |
| `attached` | false | **yes** | Current attach state. Reads false while the item is in any inventory. |
| `attachedbydefault` | true | no | Attach when placed in the submarine editor or when a map lacks the saved state (§8.6). Forced false when `attachasidentifier` is set. |
| `reattachable` | true | no | Can be attached again after detaching. |
| `attachestofloor` | false | no | Only attachable where a floor is under the aimed point (§8.1). |
| `limitedattachable` | false | no | Limited by the attacher's saved stat `MaxAttachableCount` (§8.2). |
| `maxattachedpersub`, `maxattachedperhull`, `maxattachedperoutpostmodule`, `maxattachedperoutpost` | −1 | no | Limits (§8.2); −1 = none. |
| `allowattachinsidedoors` | true | no | false → doors block attaching over them (§8.2) and the placement ray does not ignore sensors (§8.1). |
| `allowattachinginotherteamssubs` | true | no | false → refused in submarines of another team. |
| `disallowattachingovertags` | "" | **yes** | Tags or identifiers of items that must not be overlapped (§8.2). |
| `disallowattachingoversize` | 0,0 | **yes** | px; size used in the overlap test instead of the item rect (§8.2). |
| `allowingamespritedepthediting` | false | no | Scroll changes the sprite depth while placing (§7.2). |
| `allowingameflipping` | false | no | Use toggles a horizontal flip while placing (§7.2). |
| `minspritedepth`, `maxspritedepth` | 0.6, 0.9 | no | Range of the in-game depth edit. |
| `spritedepthwhendropped` | 0.55 | no | Draw depth while detached (`map-entity-prefabs.md`). |
| `msgwhendropped` | "" | **yes** | Text tag shown while detached (§8.5). |
| `attachasidentifier` | "" | no | Attaching spawns this prefab instead (§8.4). Unused in vanilla. |
| `attachtags` | "" | no | Tags given to the spawned item. |

Children: `<statvalue stattype="…" value="…">` (summed per stat type; a value of 0 is a
content warning) → held-item stat values (`character-info.md` §4.7); `<StatusEffect>` and
`<Sound>` as for every component; `<RequiredItem>`; a `<Conditional>` directly under
`<Holdable>` is **not read** (`conditionals.md` §1).

Vanilla 1.15.40.0 does not set `equiprotationdegrees`, `equiprotationduration`,
`canbeunheld`, `attachasidentifier`, `attachtags`, any `maxattached…` or
`allowingameflipping` in content; `usehandrotationforholdangle` appears 6 times (5 true).

### 2.2 Components that are holdables

The holdable family is exactly three components: `Holdable` (itself a `Pickable`) and the
two that extend it, `MeleeWeapon` and `Throwable` (they read every attribute above and add
their own, `handheld-weapons.md` §4.1, §5.1). Only these queue hold requests and get a hold
pose (§5, §6).

Not holdables, although the reference keeps several of them in the same source folder:
`RangedWeapon` and `Sprayer` (which extends `RangedWeapon`), `RepairTool`, `Propulsion`,
`LevelResource` and `Rope` are plain item components; `IdCard` is a `Pickable` (worn in the
card slot, never held with a pose). An item with one of these is held in the hands **only
through a separate `<Holdable>` (or `<MeleeWeapon>`/`<Throwable>`) element** on the same
item, and every hold value (`aimpos`, `holdpos`, handles, angles) is read from that element,
never from the `<RangedWeapon>`/`<RepairTool>`/… element.

Vanilla 1.15.40.0 survey (items whose element list, after `variantof`, has the component):

| Component | With a holdable | Without | Items without |
|---|---|---|---|
| `RangedWeapon` | 30 | 0 | (`advancedsyringegun` inherits its `<Holdable>` from `syringegun`) |
| `RepairTool` | 11 | 0 | — |
| `Sprayer` | 1 | 0 | — |
| `Propulsion` | 5 | 0 | — |
| `LevelResource` | 39 | 1 | `piezocrystal` (`canbepicked="false"`: never in a hand) |
| `IdCard` | 0 | 3 | `idcard`, `idcardwreck`, `idcardfakesootman` (worn only) |
| `Rope` | 2 | 8 | projectile ropes (`spear`, `alienspear`, `guardianspear`, `coilgunharpoonstrong`) and monster tongues: no hold pose |

"The item's holdable" = the item's **first** component (in component order, i.e. XML
element order) that is one of the three. An implementation that treats the other components
as holdables either places items that the original never poses (ID cards, spears) or, worse,
reads the hold data from the wrong element and gets the defaults (no handles, no `aimpos`):
a crooked or hanging gun.

### 2.3 Handles

- Read in the constructor: `handle1` → handle[0]; `handle2` → handle[1]; a missing
  `handle2` copies handle[0]; a missing `handle1` is (0,0). Units px → sim; **no** flip at
  construction.
- Status effects may set the properties `Handle1`/`Handle2` (px): the value is converted,
  its x negated if the item is currently flipped horizontally; setting `Handle1` also sets
  `Handle2` when the XML did not define `handle2`.
- Flipping the item (§5.1) negates the x of both handles.
- **Scaled handles** = handle × item scale. The holdable's own hold requests use the scaled
  handles; **melee weapons and throwables pass the unscaled handles** (derived; certain; a
  scale-0.5 wrench therefore holds its handle twice as far from the centre as drawn).

---

## 3. State

Per holdable: picker (`inventory.md`), handles, scaled handles (refreshed each held update,
§5.2; zero before the first one), swing phase (0..1), equip rotation timer, attached flag,
original body (the item's body, kept while attached when the item has none), attach target
structure and cell (§8.4), pusher body (optional), in-game flip state, sprite-depth key
timers (up, down), client "attach request sent" flag, "loaded from instance" flag.

Per animation controller (character): the queue of hold requests (one per item, §6.1), the
**previous facing used by placement** (one value shared by all held items, §6.4), the
aiming / melee-aiming flags and their copies from the last controller update (§6.7), the
last right/left hand IK targets (`animation.md` §7.2).

---

## 4. Equip and unequip

Bookkeeping is `inventory.md` §6.9. Holdable specifics:
- Equip resets the equip rotation timer to 0.
- If the item's body is disabled at that moment (just picked up), a hold request is queued
  immediately with dt = **1.0** (so the rotation snaps, §6.4), the current scaled handles
  (zero before the first held update), the hold position, not aiming, the hold angle and the
  current equip offset; the body's draw position is refreshed without interpolation.
- When the item is equipped: body enabled with physics (collisions) disabled; component
  active.
- Unequip (with a picker): body physics enabled, body disabled, component inactive.

### 4.1 Active state (exact rule)

The holdable's **active flag** decides whether its update runs (§5), and so whether its
`OnActive` effects run, and it is inherited by every child component nested in the
`<Holdable>` element (`misc-item-components.md` §1.3; lights: `light-component.md` §4.2).
It is a runtime flag: not saved, false at construction and after load until an equip.

Becomes **true** only in the equip hook (`inventory.md` §6.9), when all hold:
1. the item is in some slot of the character's inventory whose type is not `Any` and is
   part of one of **this holdable's** slot combinations (a holdable with `slots="Any,
   RightHand,LeftHand,Head"` qualifies in `RightHand`, `LeftHand` or `Head`; a rifle whose
   holdable allows `RightHand+LeftHand` does **not** qualify when it is worn in `Bag` by its
   `Wearable`);
2. the item has a body (or gets its original body back after a wall detach);
3. the character then "has equipped" the item (a non-`Any` slot, `inventory.md` §6.9).

Becomes **false**: in the unequip hook (if it has a picker); when dropped (also when
attached to a wall, which drops it first, §8.3); in its update when there is no picker or
the picker no longer has it equipped **and** there is no attach target cell and no owner
(§5.1 step 4). Melee weapons and throwables have their own update and clear the flag when
the item is not in one of the picker's **hands** (`handheld-weapons.md` §4, §5); a melee
weapon also sets it in its equip hook unconditionally and when a swing starts.

While active, the plain holdable's `OnActive` effects run once per item update with
dt and **character = owner** (the picker, else the character owning the root inventory),
whenever the item's body exists and is enabled — in the hands **and** when worn by the
holdable in a head/clothes slot (§5.3), also while the item is broken (its broken update
is the normal update). They run before the hold request, after the update of the
holdable's child components (children come first in component order). They do **not**
run in an `Any`/bag slot, in a container, on the floor, attached, or thrown (inactive or
body disabled).

Vanilla items affected (audit `docs/audits/2026-12-21-items.md` §4 group D): `flashlight`
(contained battery −0.2/s), the shells and torpedoes, bags, `riotshield`, `shellshield`,
`assaultrifle`, `autoshotgun`, `boardingpod`, H&H torpedoes. Worked example:
`light-component.md` §15.1.

---

## 5. Update (each item update while active)

### 5.1 Gates and common work

1. **[client]** The attach request flag clears once the picker is gone or holds neither
   Use nor Shoot.
2. No body, or body disabled (in a bag, attached to a wall) → stop.
3. Owner = the picker, else the character owning the root inventory. With an owner: apply
   `OnActive` effects (dt, owner).
4. No picker, or the picker does not have the item equipped (`inventory.md` §6.9 "has
   equipped"): pusher disabled; if there is no attach cell and no owner → inactive. Stop.
5. **[client]** The controlled picker holding Aim with an attachable, reattachable item →
   the component is drawn (placement preview, §8.7).
6. Swing noise update (§5.4).
7. If the body's facing differs from the picker's: flip the item horizontally (`Item.FlipX`,
   not relative to the sub). The item flip calls every component's flip: the holdable negates
   both handles' x and the body facing. Items whose prefab cannot flip X skip the component
   flips (body facing never changes; the flip is retried every update, harmlessly).
8. Item submarine := picker's.
9. Held in the hands (the picker's held items contain it) → §5.2; else (worn) → §5.3.

### 5.2 Held in the hands: the hold request

1. Equip rotation timer += dt; offset `e` (§5.5).
2. Scaled handles := handles × item scale.
3. **Aim** = Aim input held **and** `aimpos` ≠ (0,0) **and** the picker can aim **and** not
   disabled by a ranged weapon. *Can aim*: (no **primary** selected item, or the primary
   selected item's first `Controller` allows aiming, §6.9; a selected item **without** a
   controller — open cabinet, fabricator, terminal — also forbids aiming; the secondary
   selected item is not looked at here) and not knocked down (stun timer > 1 s or incapacitated) and, when ragdolled,
   both "hanging on a rope" and "holding a rope" hold (`ropes.md` §8).
4. Aim:
   - the picker hangs on a rope and the item's last fired projectile has an unsnapped rope
     (harpoon gun): request (dt, scaled handles, position `aimpos` (no swing), aim on, hold
     angle, relative angle `aimangle + e`, **target** = the rope item's position relative to
     the picker, `ropes.md`);
   - else: request (dt, scaled handles, `aimpos + swing`, aim on, hold angle,
     `aimangle + e`).
5. Not aiming: request (dt, scaled handles, `holdpos + swing`, aim off, hold angle, `e`);
   then, if the last projectile's rope snaps when not aimed and the rope item is not in an
   inventory, snap it.

### 5.3 Worn in a head or clothes slot

Any rope of the last projectile snaps. Equip limb = the head when the item is in a
`Headset`, `Head` or `HealthInterface` slot; the torso for `InnerClothes`/`OuterClothes`;
otherwise none (nothing happens). With a non-removed limb: velocities reset and the item is
**teleported** (no queue, no smoothing) to

- position = limb position − rotate(handle[0] × item scale, limb angle),
- angle = limb angle + hold angle × picker Dir.

The transform is set with the previous transform reset (no interpolation, unlike the
hand placement of §6.2), during the item update, i.e. before the physics step moves the
head. Drawing: `item-sprites.md` §6.10.

The flashlight may be worn on the head this way (`Head` is one of its holdable slots):
the holdable stays **active** (§4.1), so its child lights shine from the item at the head,
pointing in the facing direction (`light-component.md` §5.3, §15.1). With hold angle 0 and
handle (−20, 0) × 0.5 the item centre sits 10 px in front of the head centre along the
head's axis.

### 5.4 Swing noise

With `swingamount` ≠ 0, a picker that is conscious and not stunned: phase := (phase + dt)
mod 1. Swing applies when `swingwhenholding`, or (`swingwhenaiming` and Aim held), or
(`swingwhenusing` and Aim and Shoot held). Then, with p = phase × `swingspeed` × 0.1:

offset = `swingamount` ⊙ (P(p, p) − 0.5, P(p + 0.5, p + 0.5) − 0.5)

P = the noise map of `character-rendering.md` §6.9. Otherwise offset = (0,0). The phase
advances whenever the first condition holds, swinging or not.

### 5.5 Equip rotation

`e` = 0 when `equiprotationdegrees` is (nearly) 0; else lerp(equip rotation, 0,
clamp(timer / duration, 0, 1)). With the defaults: 90° at the equip, falling linearly to 0
after 0.15 s (9 ticks at 60 Hz: 80°, 70°, … after 1, 2, … ticks, since the timer is
advanced before the offset is read).

### 5.6 Hold-request callers (summary)

| Caller | position | aim flag | hold angle argument | relative angle | handles |
|---|---|---|---|---|---|
| Holdable, aiming | `aimpos` + swing | on | `holdangle` | `aimangle` + e | scaled |
| Holdable, not aiming | `holdpos` + swing | off | `holdangle` | e | scaled |
| Equip (§4) | `holdpos` | off | `holdangle` | e | scaled (possibly stale) |
| Melee, winding up (aiming) | `aimpos` + swing | **off**, melee-aim on | wind-up w | `holdangle` + w + `aimangle` + e | **unscaled** |
| Melee, idle | `holdpos` | off | `holdangle` | e | unscaled |
| Melee, swinging | `swingpos` (or `holdpos` without `swing`) | off | w (or `holdangle`) | `holdangle` + e (or e) | unscaled |
| Throwable, winding up/throwing | `aimpos` | off | throw angle | 0 | unscaled |
| Throwable, idle | `holdpos` | off | `holdangle` | 0 | unscaled |

Wind-up and throw angles: `handheld-weapons.md` §4.4, §5.3. Melee and throwables never use
the aim branch of §6.2 (aim flag off); their angle comes from the hold-angle argument.

---

## 6. Placement after physics (`animation.md` §12.2 refined)

### 6.1 Queue

A hold request stores (dt, item, handles, position, aim flag, hold angle, relative angle,
melee-aim flag, optional target). Per character, at most one request per item: a later
request in the same tick replaces the stored one but keeps its place in the order. In
`PostPhysics` the requests are processed in that order, each only if the item's parent
inventory is still owned by this character; then the queue is cleared. A disabled character
does not run the pass, but the queue still holds only the latest request per item.

### 6.2 Placing one item

Inputs: dt, item, handles h[0], h[1], position p (sim), aim, hold angle α, relative angle ρ,
melee aim, target t (optional). `Dir` = the character's facing (±1). Angles in radians.

1. Item has no body, or the item or character is removed → nothing. The **melee-aim flag**
   := melee aim (overwrites; the last placed item decides).
2. Stunned or incapacitated → aim := off.
3. Transformed handles: H[i] = rotate(h[i], item body angle **before** this placement).
   T = torso (else main limb), RH/LH = the right/left hand limbs. *In right hand* = the item
   is the item in the first `RightHand` slot and the right hand exists and is not severed;
   *in left hand* likewise. Neither → nothing. *Climbing* = climbing with |TargetMovement.y|
   > 0.01. *Using a controller* = the primary selected item's first `Controller` does not
   allow aiming, or else the secondary selected item's first `Controller` does not (§6.9);
   a selected item without a controller is **not** "using a controller". τ = torso angle.
4. **Item angle θ**:
   - Aim branch (aim on, not climbing, not using a controller, stun ≤ 0, p ≠ (0,0), not
     incapacitated): target t, default = the character's smoothed cursor position (sim, §6.8).
     Direction d = (t − aim source) × Dir when the item's holdable is aimable, else the
     torso's forward axis (cos τ, sin τ) (not multiplied by Dir). α := atan2(d.y × Dir, d.x)
     − τ × Dir + aim wobble (`animation.md` §12.2). θ = τ + α × Dir.
     If the holdable controls the pose: unless the item is in the left hand while a
     different right-hand item also controls the pose: when TargetMovement = 0 and in water,
     the torso's angular velocity loses 10 % and a force −0.5 × torso velocity is applied
     to it; the **aiming flag** is set.
   - Otherwise: with `usehandrotationforholdangle`: θ = (right hand angle if in right hand,
     else left hand angle) + α × Dir; else θ = τ + α × Dir.
5. No right and no left shoulder joint → nothing more (the item is not moved). Shoulder =
   the joint between Torso and RightArm (else Head–RightArm, else RightArm–Hand/Forearm, else
   Torso–RightHand); likewise left. Its world anchor A (anchor on body A, the torso for
   humans; mirrored with the facing) is the **hold base**, initially the right shoulder's
   (else left's).
6. **Hanging pose** (p = (0,0), or climbing, or using a controller): hold base := hand pull
   anchor − H[i] of the holding hand (right if in right hand, else left), and
   θ := hand angle + (α − hand sprite orientation + π/2) × Dir. Hand sprite orientation =
   the limb's `spriteorientation` (degrees → rad), or the ragdoll's
   `spritesheetorientation` when unset (vanilla human hands: unset → 180° → π, so
   θ = hand angle + (α − π/2) × Dir). The hands are **not** disabled and **not** IK'd: the
   arm keeps its stance-code pose and the item follows the hand.
7. **Hold pose** (otherwise): if in right hand: base := right shoulder anchor (if it exists)
   and the right hand is marked disabled; then if in left hand: base := left shoulder anchor
   (if it exists) and the left hand is disabled — so a **two-handed** item uses the **left**
   shoulder (derived; certain). Then base += rotate((p.x × Dir, p.y), θ).
8. Item velocities reset. **Item position** c = (right hand pull anchor − H[0]) if in right
   hand, else (left hand pull anchor − H[1]) — the anchor as solved by this tick's physics.
   Invalid c → logged, nothing more.
9. **Rotation** (§6.4) → r. The item is moved to (c, r) without resetting its previous
   transform (so it interpolates when drawn); hull and submarine are re-found as for any item
   move.
10. Pusher (§6.5).
11. **Hand IK** when not climbing, not incapacitated, p ≠ (0,0) and (aim on, or
    `usehandrotationforholdangle` off): for i = 0 (right) and 1 (left), if the item is in
    that hand slot and that hand limb exists: hand IK (`animation.md` §7.2) of that hand
    towards **base + H[i]**, arm torque = current params' `armikstrength`, hand torque =
    `handikstrength`, max angular velocity 15 rad/s.

Note on step 11: in the hanging pose (p = 0 or climbing) step 11 does not run. The one
overlap is "using a controller" with p ≠ 0: the base of step 6 is the hand's own anchor − H,
so the IK target is the hand anchor itself (no pull). The item itself is always placed at the
hand where physics left it (step 8); the hand then chases base + H[i] in the next step, so
the item converges on base (= the item centre the data asks for) a few ticks after a pose
change.

### 6.3 What the data means geometrically

For a one-handed item held in the right hand facing right with τ = 0 and no aiming:
item centre → shoulder + rotate(`holdpos`, `holdangle`), item angle → `holdangle`, the right
hand → item centre + rotate(handle[0] × scale, item angle). Facing left everything mirrors:
the shoulder anchor's x and `holdpos.x` are negated, the angle is negated, the item sprite is
flipped and the handles' x are negated (§5.1 step 7).

### 6.4 Rotation smoothing

- target = wrap₀..₂π(θ + ρ × Dir); current = wrap₀..₂π(item body angle).
- r = smooth step from current to target with factor 25 × dt (`animation.md` §1.2; at 60 Hz
  factor 0.41667 → 37.6 % of the gap per tick; dt ≥ 0.04 snaps).
- r := target (snap) when the character's facing differs from the **previous facing used
  by placement**, or |target − current| > π. Note: the comparison is on the [0, 2π)
  values, so crossing angle 0 (e.g. 0.1 → 6.2) snaps instead of turning the short way.
- The previous facing := Dir after each placed item. It is **one value per character**: when
  two items are held and the character turns, only the first placed item snaps; the second
  one smooths (unless its difference exceeds π). Reproduce.

### 6.5 Pusher

Created at construction when `blocksplayers` is true: a dynamic body with the item body's
width, height, radius and density, category ItemBlocking, colliding with Character and
Projectile, rotation free, gravity ignored, initially disabled. Its collision filter accepts
contacts with characters only while the component is active, `canpush` is true and the
character is not the picker; anything else always collides.

In §6.2 step 10: stunned or incapacitated character → pusher disabled. Otherwise, if
disabled: enable, reset velocities, place it at (c, θ) (the **unsmoothed** angle without
ρ); if enabled: target (c, r), move to target with draw lerp (`physics-body-net.md` §8.5:
teleport ignoring contacts; draw offset kept when within 10 m). Dropping or §5.1 step 4
disables it. Vanilla: 2 items (`creatureloot.xml`, `securityofficer_talent_items.xml`).

### 6.6 Aim source and wobble

Aim source and wobble are `animation.md` §12.2 (human aim source: collider position +
up(collider angle) × shoulder height). The wobble is 0 for healthy hands without worn
`AimWobble` stats.

### 6.7 Flags for the controller

The aiming flag (§6.2 step 4) and the melee-aim flag (step 1) are set during `PostPhysics`
of tick N; the humanoid controller of tick N+1 reads them ("aiming": head looks at the
cursor, arm swing suppressed, swim steering, `animation.md` §3.7, §6, §9, §10) and at its end
copies them to "was aiming" (read by AI and other systems as "is aiming") and clears them
(`animation.md` §5 step 15). The "disabled" mark on the hands (step 7) is cleared at the
same point, so the stance code of tick N+1 does not move hands holding an item in the hold
pose. In the hanging pose the hands are free.

### 6.8 Smoothed cursor

Every character update: for the locally controlled character and on a server the smoothed
cursor = the cursor (sub-local px); for other characters on a client: error = cursor −
smoothed; if |error|² > 1000 px² the error is 0, else × 0.7; smoothed = cursor − error.
(Only visual on clients; the server aims with the raw cursor.)

### 6.9 Controllers and aiming

There is no attribute for this. Each `Controller` component derives an "allows aiming" flag
from its `limbposition` children (`machines` spec for the rest of the element), at
construction:

- starts **true**;
- for every child element named exactly `limbposition` (lower case: the name test is
  case-sensitive, other spellings are skipped silently) whose `limb` parses as a limb type
  (case-sensitive enum names; an invalid name is a content error and the child is skipped):
  if its `allowusinglimb` (bool, default **false**) is false and the limb is one of
  `RightHand`, `RightForearm`, `RightArm`, `LeftHand`, `LeftForearm`, `LeftArm`, the flag
  becomes **false**;
- it is never set back to true. A later reload of the limb positions (component reset,
  test-mode load) can only turn it off; with prefab data it gives the same result.

Only an item's **first** `Controller` (component order) is consulted, both by *can aim*
(§5.2 step 3) and by *using a controller* (§6.2 step 3). Primary and secondary selection
are `interaction.md` §1.1.

| Situation (holding a revolver, Aim held) | *Can aim* | *Using a controller* | Result |
|---|---|---|---|
| Nothing selected | yes | no | Aim branch (§14.8 (1)). |
| Primary selection: controller that allows aiming (button, lever, valve, switch, alien button, surveillance centre, defendable position) | yes | no | Aim branch. |
| Primary selection: controller that forbids aiming (periscope, deconstructor, clown crate, boarding pod, `opdeco_bunkbeds`, `opdeco_bunks1`) | **no** | yes | Not aiming; hanging pose (§6.2 step 6). |
| Primary selection without a controller (open cabinet, fabricator, navigation terminal) | **no** | no | Not aiming; ordinary hold pose with `holdpos` (§14.2 if `holdpos` is 0 → hanging). |
| Secondary selection: chair (`op_cafeteriachair`, `opdeco_chair1/2`, `opdeco_officechair`, `opdeco_wheelchair2`: hand positions with `allowusinglimb="true"`) | yes | no | Aim branch while seated. |
| Secondary selection: bed that forbids aiming (`bunk`, `bunkwrecked`, `opdeco_hospitalbed`, `opdeco_prisonbed`) | yes | **yes** | The aim request is queued (aim on), but placement takes the hanging pose; the aiming flag (§6.7) is not set. |

Vanilla controllers that forbid aiming (1.15.40.0): `periscope` (railgun/coilgun stations,
also the legacy railgun file), `deconstructor`, `clowncrate`, `boardingpod`, `bunk`,
`bunkwrecked`, `opdeco_bunkbeds`, `opdeco_bunks1`, `opdeco_hospitalbed`,
`opdeco_prisonbed` (the four `opdeco_` beds have a second controller without limb
positions; the first one decides). All others allow aiming.

---

## 7. Use and secondary use

### 7.1 Use (`interaction.md` §10.2; per tick while the input is held)

1. Disabled by a ranged weapon (`disablewhenrangedweaponequipped` and some held item has a
   `RangedWeapon`) → fails.
2. Not attachable, or no body (already attached) → succeeds iff there is no user, or the
   user holds Aim and the component is character-usable.
3. Attachable with a user:
   1. Aim not held → fails. Cannot be attached (§8.2, with messages) → fails.
   2. **Multiplayer (client or server)**: the controlled client character sends one attach
      request per press (§9.1); the use fails (no OnUse effects/sound now; the client gets
      them when the server confirms, §9.2). On a server the use of a remote or bot
      character also just fails: attaching in multiplayer happens only through the request.
   3. **Single player**: drop the item (dropper = user; `inventory.md` §8.1); move it to the
      attach position (§8.1, sub-local) with angle 0 **without** re-finding hull and
      submarine; then current hull := the hull at its world position (searching from the
      current hull); refresh light sources, contained item positions and draw positions of
      the item and its contained items (recursively); **attach** (§8.3); succeed → the item
      use applies `OnUse` effects and plays the `OnUse` sound (§11).
4. Attachable without a user → succeeds.

### 7.2 Secondary use (every tick while Aim is held, `interaction.md` §10.1)

With a user:
- `allowingamespritedepthediting`:
  - ScrollUp down: hit → depth := min(max, depth + 0.01); else if the up timer > 0.5 s →
    depth := min(max, depth + 0.1 × dt). Up timer += dt. Else, if ScrollDown is hit → up
    timer := 0.
  - ScrollDown down: hit → depth := max(min, depth − 0.01); else if the down timer > 0.5 s
    → depth −= 0.1 × dt (≥ min). Down timer += dt. Else, if ScrollUp is hit → down timer
    := 0.
  - Clamp depth to [min, max]. **[client]** "force draw over water" := depth ≤ 0.5.
  - Quirk: releasing a scroll input does not reset its timer; only a hit of the opposite
    input does.
- Can be flipped in game (`allowingameflipping` and the prefab — or the attach-as prefab —
  allows horizontal sprite flipping and flipping): a Use hit toggles the flip state.
Always succeeds (so `OnSecondaryUse` effects and sounds of the item run every tick while
aiming; vanilla holdables have none).

---

## 8. Wall attaching

### 8.1 Attach position (px)

`attachPos(user, world)`; world = world coordinates, else sub-local. Grid G = 16 × 16 px.
`MaxAttach` = 0.95 × 120 = **114 px**; `FloorRay` = 2 × 114 = **228 px**.

1. No user → the item's (world or local) position.
2. Snap = true, except **[client]** for the controlled user while `ShowInteractionLabels`
   (Alt) is held (free placement). (On a server snap is always true, but the server does not
   compute positions, §9.1.)
3. m = cursor world − user world, length clamped to ≤ 114. S = the user's submarine position
   when world and the user is in a submarine, else (0,0). U = user world (world) or user
   position (local). A = U + m.
4. half = (item rect width, height) / 2. Grid offset o = (−(half.x rem 16), half.y rem 16)
   (remainder with the sign of the dividend).
5. **User inside a submarine**:
   1. Ray (closest hit, `repair-tool.md` §5.1) from the user's local position to local
      position + m + half ⊙ (sign m.x, sign m.y), category Wall, ignoring sensors iff
      `allowattachinsidedoors`, skipping door fixtures. Hit with fraction f:
      A = U + m × f (f of the **padded** ray applied to m); with snap: q = A + o − S;
      A = (floor/ceil to 16 of q.x rounding **towards the user** (floor when m.x > 0, ceil
      when m.x < 0, nearest when 0), same for y with m.y) − o + S.
   2. Correction: for the directions (−1,0), (1,0), (0,1), (0,−1) in this order: ray from
      A − S to A − S + dir ⊙ half, category Wall | Platform (sensors ignored); hit with
      fraction f → correction −= half ⊙ dir × (1 − f). A += correction.
   3. `attachestofloor`: ray from A − S straight down 228 px, Wall | Platform; hit → A =
      hit point + (0, rect height / 2) + S; no hit → return **(0,0)** (an unusable point).
6. **Outside, a level loaded**: for the cells near A (level cell lookup, search depth 2,
   `level-resources.md` §8.2), solid cells only, their solid edges in order: the first edge
   that intersects the segment user world → A moves A to the intersection; stop at the first
   found.
7. No snap → A. Snap → q = A + o − S; result = (round(q.x / 16) × 16, `attachestofloor` ? q.y
   : round(q.y / 16) × 16) − o + S, round = round half to even.

### 8.2 Can it be attached (`canAttach(user, show messages)`)

Also returns the list of overlapping items (for the preview).

1. Not attachable, or not reattachable → no. Submarine editor → yes.
2. `attachestofloor` and the item has no current hull → no.
3. P = user ? attachPos(user, world) : item world position.
4. **Overlap** (only when `disallowattachingovertags` is non-empty or
   `allowattachinsidedoors` is false):
   - hulls = the current hull's connected hulls (search depth 5, closed gaps **not**
     ignored, including itself); no current hull → no hull filter;
   - size = the item rect size, or `disallowattachingoversize` × item scale when set, or the
     attach-as prefab's size × its scale; half of it, minus 4 px per axis, floored at 0;
   - every other item, skipping: itself; items with an enabled dynamic body; items outside
     the hulls; items that neither carry a disallowed tag/identifier nor are a door
     (doors count only when `allowattachinsidedoors` is false). Its rectangle = its world
     rect; if it has a holdable: skipped unless attached; with a non-zero
     `disallowattachingoversize` of **its own** the rectangle is that size × **this** item's
     scale centred on its world position (integer halves);
   - overlap when P ± size is not separated from the rectangle on either axis; any overlap
     → no.
5. With a user: prefab id = attach-as id, else own; target structure =
   `GetAttachTarget(P)` (§8.4); attach sub = its submarine, else the item's; attach hull =
   the hull at P, else the item's current hull.
   1. `allowattachinginotherteamssubs` false and the attach sub's team ≠ the user's →
      message `itemmsgcannotattachotherteam` (red) → no.
   2. Per-sub limit: a player sub uses `maxattachedpersub`, an outpost
      `maxattachedperoutpost`; when ≥ 0: count items with the prefab id in the attach sub
      that are not detached holdables (items without a holdable count; the item in hand is
      in an inventory, so it reads as detached); count ≥ limit → message
      `itemmsgtotalnumberlimited` / `itemmsgtotalnumberlimitedoutpost` + " (count/limit)" → no.
   3. `maxattachedperhull` ≥ 0: no attach hull → no; else count over the attach hull and its
      linked hulls (hidden included); message `toomanyattachedinhull`.
   4. `maxattachedperoutpostmodule` ≥ 0 and the attach hull's sub has outpost modules: the
      module containing the target structure or hull (hallway entities count as a module of
      their own when the hull or structure is a hallway entity); count items in its hulls;
      message `toomanyattachedinmodule`.
   5. `limitedattachable`: user without character info → warning, no; limit = the user's
      saved stat `MaxAttachableCount` for the prefab id (bots counted in multiplayer); 0 →
      message `itemmsgrequiretraining` (always shown to the controlled user) → no; count in the
      attach sub ≥ limit → `itemmsgtotalnumberlimited` → no.
   Messages appear only when asked and for the controlled character; texts from the install.
6. The item has a current hull and P is strictly inside that hull's world rect → **yes**.
7. Else yes iff a structure accepts attachments at P (§8.4) or an attach cell exists within
   **100** px (`level-resources.md` §8.2 rule with distance 100).

### 8.3 Attaching (`AttachToWall`)

Attach-as items: §8.4. Otherwise (the full sequence is `level-resources.md` §8.1 step 2):
**[client]** force-draw-over-water off and draw depth offset 0; original body disabled and
its angle set to 0 at its position (no contacts); if the item's body faced left, flip the
item back; body facing := right; the item loses its body; draw position refreshed without
interpolation and lights moved to the static transform; attach targets (§8.4); contained
items moved to the item; display message, pick key and required items restored to the
"attached" values (those loaded from the prefab or save); in-game properties applied (fully
initialised items only): the edited sprite depth (**[server]** property event) and the flip
state when flippable (**[server]** flip event); attached := true (refreshes the active
sprite, `item-sprites.md`); the "attached" listeners run except on multiplayer clients
(they run it when reading the server's state).

### 8.4 Attach targets; attach-as

- `GetAttachTarget(world point)`: among all structures whose prefab has `allowattachitems`
  and that have **no** physics bodies (background walls), those whose world rect contains
  the point (edges inclusive); the one with the lowest sprite depth (first found on ties).
- After attaching, for an item outside every hull and submarine: a target structure in a
  submarine re-parents the item to that submarine (position made sub-relative); with no
  structure: the attach cell within **150** px; a destructible cell that is destroyed while
  it is no longer solid drops the item (wires dropped) — `level-resources.md` §8.2.
- **Attach-as** (`attachasidentifier`, authority only; a multiplayer client does nothing):
  spawn the other prefab at the item's position and submarine (components' "loaded" hooks
  run after optional suppression of always-spawned contents), network spawn; if it has a
  holdable: copy sprite depth and flip state as allowed and attach it; apply in-game
  properties; tags := `attachtags`; attach targets; outpost module bookkeeping; finish
  initialisation; queue the original for removal; attached := true; listeners. Unused in
  vanilla.

### 8.5 Detaching

Picking an attached item is a timed pick with the attached-state message and required
items (e.g. wrench, 5 s; `inventory.md` §7.4, `interaction.md` §11.1). On success
`DeattachFromWall`: attached := false; attach cell and structure cleared; **[client]** draw
depth offset := `spritedepthwhendropped` − sprite depth; required items cleared; display
message := the `msgwhendropped` text (input names substituted; the raw value when it is not
a text tag), or empty; pick key := Select; lights re-checked; "detached" listeners if it was
attached. `CanBeDeattached`: `inventory.md` §7.4.

### 8.6 Construction and load

- Construction of an attachable item that belongs to a submarine: while the submarine loads
  → attach, then attached := false (the saved flag decides later); in the submarine editor
  with `attachedbydefault` → attach; otherwise (spawned mid-round) → detach.
- Item loaded (not during a map load) and map loaded → refresh: a map item whose holdable
  had no saved element (a mod made it attachable later) attaches when attached by default;
  attached → attach; else restore the original body (moved to the item, enabled when not in
  an inventory) and detach. Details and the `.sub` side: `submarine-format.md` §3.3.3,
  `level-resources.md` §8.1, §8.3.

### 8.7 Preview and prompt (client hooks)

While the controlled picker aims with an active attachable item: compute `canAttach`
without messages; overlapping items drawn tinted red (alpha 0.7, depth 0); the attach
position (local, + the item's or target structure's submarine draw position); a 14-cell grid
around the character (alpha 0.4, white or red) unless free placement; the item sprite (or
its first "use when attached" contained sprite; for attach-as the other prefab's) at the
position, colour × indicator × alpha (0.8 with depth editing, 0.5 otherwise), the item's
sprite depth without the dropped offset, flipped by the in-game flip state (flippable) or by
the item's own flip with the left-facing correction; a 5 px red square at the point. Prompt
text: `character-hud.md` §13.5.

---

## 9. Network (byte layout belongs to the networking spec; fields in order)

### 9.1 Client → server (attach request; only for attachable items with an original body)

f32 x, f32 y (attach position, sub-local sim units), f32 sprite depth, bool flip state.

Server: refused silently unless the client may access the item, it is attachable, not
attached and the position is finite. Depth := clamp(received, min, max) when depth editing
is allowed; flip state := received when in-game flipping is allowed. Reach: offset = received
position − the client character's position (px); for floor attachers with offset.y < 0,
offset.y := min(offset.y + 228, 0); |offset| > 1.5 × 114 = **171 px** → warning, refused.
**The server does not run §8.2** (it trusts the client's check). Then: drop without
dropping wires, move to the position (angle 0, no hull re-find), current hull := hull at the
world position, attach (§8.3), the item's "used" listeners, a holdable state event for the
attached item (with the attacher), the character inventory event, server log. The server
applies no `OnUse` effects for this attach.

### 9.2 Server → client (holdable state)

Pickable prefix: u16 active picker id (0 = none; `inventory.md` §13.7). Then bool "attach
data"; only for attachable items with an original body: bool attached, f32 x, f32 y
(original body position, sim), u16 submarine id (0 = none), u16 attacher id (0 = none).

Client: prefix (picker 0 → stop picking, else start the timed pick for that character);
then with attach data:
- attached and not attached locally: drop (wires kept), move to the position (angle 0,
  forced into that submarine), attach, `OnUse` sound with the attacher, `OnUse` effects (dt
  = one step, character and user = attacher), "attached" listeners;
- not attached but attached locally: drop connected wires, restore and enable the original
  body, inactive, detach;
- otherwise (not attached either way): move to the position (forced submarine).

Server writes this event when an attachable item is picked (detached) and after an attach.

---

## 10. Dropping

`inventory.md` §8.3 (rope snaps, wires dropped, attachables get the original body back and
detach, pusher off, body on, placed at the holding hand: hand + ((hand − arm).x / 2,
(hand − arm).y / 2.5)).

**Which hand.** The hand is not remembered anywhere: it is read from the inventory while
the item is **still in it**. Order of one drop:
1. the generic item drop moves the body to the dropper's position (`inventory.md` §8.2);
2. every component's drop runs; the holdable's drop asks the picker's inventory whether the
   item is in **any** `LeftHand` slot. Yes → left hand and left arm limbs; no → right hand
   and right arm limbs;
3. only then the item is removed from the inventory (the holdable's drop removes it itself
   at its end; the generic drop removes it afterwards if it is still there).

Consequences:
- A **two-handed** item is in both hand slots, so it is placed at the **left** hand (SMG,
  rifles, welding tool…); a one-handed item at the hand whose slot holds it.
- If the item is no longer in a left-hand slot when the drop runs (already removed, or it was
  never in a hand: worn items, items dropped from a backpack slot), the **right** hand is
  used.
- A hand or arm limb that is missing or removed → the picker's position. A **severed** limb
  is not removed: a hand that was cut off still counts, so an item dropped by a severing is
  placed at the flying hand (`ragdoll.md` §9.5 drops the hand's items while that limb still
  exists).
- An implementation that removes the item from the slot before it runs the holdable's
  placement must take the hand decision first (or pass it along); deciding afterwards always
  gives the right hand.

**Draw depth [client].** Detaching happens on every drop of an attachable holdable, not only
when it comes off a wall, and at load for one that lies about (§8.5, §8.6). So every attachable
item that is not attached is drawn at `spritedepthwhendropped` (default 0.55) instead of its own
sprite depth, plus the tie-break of `map-entity-prefabs.md`; attached ones and items that cannot
be attached keep their sprite depth. The placement preview uses the sprite depth. Vanilla: 110
holdables set the attribute.

Example (two-handed SMG dropped, facing right; limb positions illustrative, near the
§14.8 (2) pose): left hand limb (0.548, 1.395), left arm limb (0.430, 1.420) → offset
((0.548 − 0.430)/2, (1.395 − 1.420)/2.5) = (0.059, −0.010) → the item appears at (0.607,
1.385), rotation 0, velocities zero. The same SMG in the right hand only would use the
right hand and arm.

---

## 11. Sounds

The holdable has no dedicated sound channel; it uses the generic item component sounds
(`world-audio.md` §6.3, §6.6, §6.7):
- **Attach**: `OnUse` — single player through the item use (§7.1 step 3.3); multiplayer
  client when the server's state confirms the attachment (§9.2). No sound on a refused
  attach (only the red message).
- **Detach**: it is a pick → `OnPicked`; multiplayer clients play the UI pick sound when
  the inventory has room (`inventory.md` §7.4).
- **Held**: `OnActive` loops of the holdable play while it is active (equipped and updated);
  `OnSecondaryUse` sounds would play every tick while aiming (none in vanilla).
- Weapon sounds: `handheld-weapons.md` / `world-audio.md` §6.7 (ranged `OnUse`, melee
  status-effect hits, throwable effect sounds). Drop impacts: item impact sound
  (`world-audio.md` §6.8).

- **Plain use** of a non-attachable holdable (§7.1 step 2): the generic `OnUse` sound every
  tick the use succeeds (Use + Aim held); a looping `OnUse` sound keeps playing while used
  and stops when use stops (`world-audio.md` §6.5).

Vanilla sounds directly on holdable-type components (install survey): `harmonica` and
`accordion` (`<Holdable>`, `OnUse`, the instrument loops), `volatilecompoundn`
(`<Throwable>`, `OnBroken`). Weapons and tools carry theirs on the `RangedWeapon`,
`RepairTool`, … components or in status effects. No vanilla item has an attach or detach
sound; the feature is the generic trigger above.

---

## 12. Saving

Saved properties: `attached`, `aimable`, `cameraaimoffset`, `canpush`, `canbeunheld`,
`disallowattachingovertags`, `disallowattachingoversize`, `msgwhendropped` (plus the
pickable ones). An attachable item writes its **attached-state** display message and
required items (the values remembered at load or attach), not the detached ones it may
currently show; the live values are restored after writing.

---

## 13. Constants

| Value | Meaning |
|---|---|
| 114 px | max attach distance (0.95 × default interact distance 120) |
| 228 px | floor ray length; also the downward reach allowance on the server |
| 171 px | server reach limit (1.5 × 114) |
| 16 × 16 px | attach grid |
| 4 px | overlap tolerance per axis |
| 100 px / 150 px | attach cell distance for `canAttach` / after attaching |
| 0.6, 0.9 | default depth edit range |
| 0.01 / 0.1 per s / 0.5 s | depth step per hit / continuous speed / hold delay |
| 90°, 0.15 s | default equip rotation and duration |
| 0.1 | swing phase speed factor |
| 25 | rotation smoothing factor (× dt) |
| 15 rad/s | hand IK max angular velocity |
| 0.1, 0.5 | still-water torso damping (angular fraction, velocity force factor) |
| 1000 px², 0.7 | remote cursor smoothing threshold and factor |

---

## 14. Worked examples

Common setup: vanilla human (`HumanDefaultRagdoll.xml`, jointscale 0.5), standing, torso
centre T = (0, 0) with torso angle τ = 0, healthy hands (wobble 0), equip animation finished
(e = 0), no swing. Shoulder anchors on the torso (px × 0.5 / 100): right
SR = (−0.05197, 0.21503), left SL = (−0.05186, 0.21640) facing right; facing left their x is
negated. Hand sprite orientation π (unset → spritesheet 180°). Arm reach
(upper 0.2839 + fore 0.2884 − 0.01) = 0.5623 m (`animation.md` §7.3). Positions in metres
relative to T.

### 14.1 Revolver aimed (right hand)

Revolver: scale 0.5, `aimpos` 70,5 → (0.70, 0.05); `holdpos` 0,0; `handle1` −25,−7 → scaled
(−0.125, −0.035); `aimangle` 0; `controlpose` true. Cursor 45° up-forward of the aim source.

Facing right: d = (1,1); α = atan2(1, 1) − 0 = π/4; θ = π/4. Base = SR + rotate((0.70, 0.05),
π/4) = SR + (0.45962, 0.53033) = (0.40765, 0.74536). With the item already at π/4:
H[0] = rotate((−0.125, −0.035), π/4) = (−0.06364, −0.11314); right hand IK target =
(0.34401, 0.63223) (0.5752 m from the shoulder → clamped to full reach, straight arm).
Target rotation = π/4 = 0.78540. Item centre = right hand anchor + (0.06364, 0.11314).

Facing left, cursor mirrored (t − source = (−1, 1)): d = (−1,1) × (−1) = (1, −1);
α = atan2(−1 × −1, 1) = π/4; θ = 0 + π/4 × (−1) = −π/4. Base = (0.05197, 0.21503) +
rotate((−0.70, 0.05), −π/4) = (−0.40765, 0.74536). Handles flipped: (0.125, −0.035);
H[0] = rotate(·, 7π/4) = (0.06364, −0.11314); IK target (−0.34401, 0.63223). Target rotation
wrap₀..₂π(−π/4) = 5.49779; the flipped sprite points the barrel up-left.

### 14.2 Revolver idle

Not aiming: p = `holdpos` = (0,0) → hanging pose. θ = hand angle + (0 − π + π/2) × Dir. A
hanging hand has angle ≈ 0: facing right θ = −π/2 → target 4.71239 (barrel down); facing
left θ = +π/2 → 1.57080, sprite flipped → barrel down. No IK, hands not disabled. Item
centre = hand anchor − rotate((−0.125, −0.035), body angle): at 3π/2 that is
hand + (0.035, −0.125) (the gun hangs below the hand).

### 14.3 Flashlight

`holdpos` 30,−50 → (0.30, −0.50); `aimpos` 60,0; `handle1` −20,0 → scaled (−0.10, 0);
`holdangle` 0; scale 0.5.
- Idle facing right: θ = 0; base = SR + (0.30, −0.50) = (0.24803, −0.28497); hand IK target
  = (0.14803, −0.28497) (hand disabled, IK on: hold pose). Target rotation 0.
- Idle facing left: base = (0.05197 − 0.30, 0.21503 − 0.50) = (−0.24803, −0.28497); handle
  (0.10, 0) → target (−0.14803, −0.28497); θ = 0, sprite flipped.
- Aimed right at a cursor level with the aim source: θ = 0; base = SR + (0.60, 0) =
  (0.54803, 0.21503); IK target (0.44803, 0.21503) (0.50 m: elbow slightly bent).
- Worn in the `Head` slot (§5.3): item = head position − rotate((−0.10, 0), head angle) =
  head + (0.10, 0) for an upright head facing right (handle flips with the facing:
  head − (0.10, 0) facing left); angle = head angle. No queue, no IK.

### 14.4 Wrench (melee weapon, unscaled handle)

`aimpos` 40,5 → (0.40, 0.05); `holdpos` 0,0; `handle1` −8,0 → (−0.08, 0) **unscaled**;
`holdangle` 60° = π/3.
- Idle: hanging pose, θ = hand angle + (π/3 − π/2) × Dir: facing right with hand angle 0 →
  −π/6 → target 5.75959; facing left → 0.52360. Item centre = hand + rotate((0.08, 0), …)
  sign as above.
- Wind-up complete (w = π/4, `handheld-weapons.md` §4.4), facing right: aim flag off →
  θ = τ + w = π/4; base = SR + rotate((0.40, 0.05), π/4) = (0.19552, 0.53323); target
  rotation = wrap(π/4 + (π/3 + π/4 + 0 + 0)) = 5π/6 = 2.61799 (raised behind the head); IK
  target = base + rotate((−0.08, 0), 5π/6) = (0.26480, 0.49323). The melee-aim flag is set.

### 14.5 Two-handed SMG

`slots` RightHand+LeftHand; `holdpos` 40,−10 → (0.40, −0.10); `aimpos` 45,−10; `handle1`
−30,−15 → scaled (−0.15, −0.075); `handle2` 26,5 → (0.13, 0.025); `holdangle` −35°; scale 0.5.
Idle facing right: θ = −35° (−0.61087). Base starts at SR, then — item also in the left
hand — **SL**: base = SL + rotate((0.40, −0.10), −35°) = (−0.05186, 0.21640) +
(0.27030, −0.31135) = (0.21844, −0.09495). With the item at −35°: H[0] = (−0.16589, 0.02460),
H[1] = (0.12083, −0.05409); right hand target (0.05255, −0.07035), left hand target
(0.33927, −0.14904). Both hands disabled. Item centre = right hand anchor − H[0]. Target
rotation 5.67232 (325°).
Aimed right, cursor level: θ = 0; base = SL + (0.45, −0.10) = (0.39814, 0.11640); targets
right (0.24814, 0.04140), left (0.52814, 0.14140) (left arm at full reach).

### 14.6 Equip rotation and smoothing

Revolver drawn into the right hand while Aim is already held, facing right. The equip
request (§4) is not aiming and the revolver has no hold position → hanging pose with dt 1:
target = hand angle − π/2 + 90° = hand angle (≈ 0: gun level), snapped. Next tick (equip
timer 1/60 s, e = 80°) the aim branch gives θ = π/4 and target = π/4 + 80° = 125° = 2.18166;
|target − current| ≈ 2.18 < π → smoothed: 0 + 0.37616 × 2.18166 = 0.82066. Each further
tick e drops by 10° and the rotation closes 37.6 % of the remaining gap; at e = 0 (tick 9)
the target is π/4 and the gun settles on it.

### 14.7 Attach position

Signal component (sprite 32 × 32 px, scale 0.5 → rect 16 × 16; `attachable`, `aimpos`
85,−10, `handle1` 0,0): user at local (1000, 500) inside a hull, cursor 300 px to the right
(m clamped to (114, 0)), no wall hit by the ray from (1000, 500) to (1122, 500) (padding
(8, 0)): A = (1114, 500). half = (8, 8); o = (−8, 8); q = A + o = (1106, 508); snapped
(round(69.125) × 16, round(31.75) × 16) = (1104, 512); minus o → **(1112, 504)**. No
correction when no wall or platform lies within 8 px of that point in the four directions.
It is attachable there if (1112, 504) is strictly inside the user's hull (§8.2 step 6).

### 14.8 Full-body poses (reference screenshots of the original)

Three user screenshots of the original (captain, standing, facing **left**) show: (1) a
revolver aimed: one arm straight towards the crosshair, the gun level at shoulder height;
(2) a two-handed gun aimed: gun level at chest height, rear hand close with a bent elbow,
front arm almost straight along the barrel; (3) the **captain's pipe** (hotbar slot 1 is the
selected one) held to the mouth: elbow low and forward, forearm up to the face — this is
the **aim pose of a non-aimable holdable**, not an idle gun. The numbers below reproduce
all three, plus the idle gun. Facing left is the exact mirror (x negated, angles negated,
sprites flipped), so only facing right is computed unless stated.

**Body frame** (standing still, vanilla human, Walk params, floor y = 0, collider and torso
x = 0, healthy, no swing, equip animation over, item already at its target angle):
- torso centre T = (0, 1.25) (`torsoposition` 2.5 × jointscale 0.5), torso angle
  τ = −5° × Dir = −0.08727 (`animation.md` §6.6; the crouch extra angle is not subtracted
  while aiming);
- collider centre (0, 1.125) (bottom 0.70 above the floor + r 0.15 + h/2 0.275); aim source
  = (0, 1.40) (+ h/2);
- right shoulder = T + rotate((−0.05197, 0.21503), τ) = **(−0.03303, 1.46874)**; left
  shoulder = T + rotate((−0.05186, 0.21640), τ) = **(−0.03280, 1.47010)**;
- arm lengths upper u = 0.2839, fore f = 0.2884 (`animation.md` §7.3); IK clamp c ≤ u + f −
  0.01 = 0.5623;
- **limb angle convention** for human arms (sprite orientation π): a limb at angle φ points
  along (sin φ, −cos φ) from its upper joint — φ = 0 hangs straight down, φ = π/2 points
  forward-right. Hand IK (`animation.md` §7.2): armAngle = atan2(v) + π/2 for v = target −
  shoulder; upper-arm target = armAngle − B_u × Dir, forearm target = armAngle + B_f × Dir,
  hand → forearm angle; B_u = acos((u² + c² − f²)/(2uc)), B_f = acos((f² + c² − u²)/(2fc)).
- Head (aiming flag set by `controlpose`, or `fixedheadangle` false): target angle =
  angle((cursor − head) × Dir), clamped to the neck limits (−20°…45°) offset by τ
  (`animation.md` §12.3). The torso does **not** turn towards the cursor on foot (only the
  swim code steers it, `animation.md` §9).

**(1) Revolver aimed, cursor level with the aim source, 5 m ahead** (right hand: the
inventory puts a `Any,RightHand,LeftHand` item into the right hand when it is free):
- d = (1, 0) → α = 0 − τ × Dir = 0.08727 → θ = τ + α = **0** (gun level).
- Base = right shoulder + (0.70, 0.05) = (0.66697, 1.51874); handle (−0.125, −0.035) →
  right-hand IK target **(0.54197, 1.48374)**.
- v = (0.57500, 0.01500), |v| = 0.5752 → c = 0.5623 (fully stretched); armAngle = 1.59688;
  B_u = 0.18871, B_f = 0.18573 → upper arm → **1.40817**, forearm → **1.78261** (elbow
  bent only 21° because of the −0.01 clamp); elbow ≈ (0.2471, 1.4228), hand ≈ (0.5291,
  1.4834).
- Item centre = hand anchor + (0.125, 0.035) ≈ (0.654, 1.518): the gun is level, 5 cm above
  the shoulder line, at the end of the straight arm — screenshot (1). Target rotation 0
  (facing left: 0 with the sprite flipped, barrel pointing left).
- The left hand is free: the standing code lets it hang (`animation.md` §6.9).
- Head: cursor − head = (5, −0.2) → −0.040 rad (inside the clamp): looking along the gun.

**(2) Two-handed SMG aimed, cursor level** (`aimpos` 45,−10; handles (−0.15, −0.075) and
(0.13, 0.025) scaled; the item occupies both hand slots):
- θ = 0. Base uses the **left** shoulder: (−0.03280 + 0.45, 1.47010 − 0.10) = (0.41720,
  1.37010).
- **Right hand takes `handle1`**: target (0.26720, 1.29510); from the right shoulder v =
  (0.30023, −0.17364), c = 0.34683 → armAngle 1.04644, B_u 0.93011, B_f 0.90946 → upper arm
  **0.11634** (almost hanging), forearm **1.95591** (forward and 22° up); elbow ≈ (−0.0001,
  1.1868), hand ≈ (0.2672, 1.2951) — the rear hand at the grip with a deeply bent elbow.
- **Left hand takes `handle2`**: target (0.54720, 1.39510); from the left shoulder v =
  (0.58000, −0.07500), |v| 0.5848 → c = 0.5623: stretched along the barrel, armAngle 1.44220, upper
  arm **1.25349**, forearm **1.62793**.
- Gun level, centre 10 cm below the shoulders — screenshot (2). Both hands are disabled for
  the stance code. Target rotation 0.

**(3) Captain's pipe aimed** (`captainspipe`: `aimable="false"`, `aimpos` 28,10,
`handle1` 10,−5 → scaled (0.05, −0.025), scale 0.5, `requireaimtouse`):
- Not aimable → d = the torso axis (cos τ, sin τ) → α = atan2(sin τ, cos τ) − τ = 0 → θ = τ
  = −0.08727 (the pipe follows the torso tilt, not the cursor).
- Base = right shoulder + rotate((0.28, 0.10), τ) = (0.25462, 1.54396) (pipe centre at
  mouth height, head centre 1.60); handle rotated (0.04763, −0.02926) → right-hand target
  **(0.30225, 1.51470)**.
- v = (0.33528, 0.04596), c = 0.33842 → armAngle 1.70703, B_u 0.94886, B_f 0.92741 → upper
  arm **0.75817** (43° forward of hanging), forearm **2.63444** (pointing up and forward);
  elbow ≈ (0.1622, 1.2626), hand ≈ (0.3022, 1.5147) — screenshot (3).

**(4) Revolver idle** (Aim released; `holdpos` 0,0): hanging pose. The arm is not IK'd:
the standing code (`animation.md` §6.9) relaxes it — upper arm towards angle ≈ 0, elbow
towards its joint limit (5°), wrist towards 0 — so the hand hangs about 0.56 m below the
shoulder at angle h ≈ 0…0.09. Item angle = h − π/2 × Dir (≈ −1.48 facing right): barrel
pointing down, a little forward; item centre = hand anchor − rotate((−0.125, −0.035), θ) ≈
hand + (0.046, −0.122): the gun hangs below the hand at the side. (An idle SMG instead has
`holdpos`: hold pose at −35°, §14.5.)

**What an implementation must not do** (each produces a crooked pose):
- measure `aimpos`/`holdpos` from the aim source, the torso or the collider — the base is the
  **shoulder joint's anchor on the torso** (left shoulder for two-handed items);
- forget τ: θ is τ + α × Dir with α measured relative to the torso (aimable items still end
  exactly on the cursor direction, but non-aimable ones tilt with the torso);
- place the item at the IK target or at the base — the item goes to the **solved hand
  anchor − rotated handle**, the hand is pulled to base + rotated handle;
- rotate the handles with the target angle instead of the item's current angle, or forget to
  negate their x when the item flips;
- scale `aimpos`/`holdpos` by the item scale (only handles are scaled, and not for melee
  weapons and throwables);
- IK both hands for a one-handed item, or IK in the hanging pose;
- give the second hand `handle1` — the left hand always takes `handle2` (= `handle1` when
  not defined);
- skip the −0.01 reach clamp or the "same revolution" shift of the arm angle in hand IK.

---

## 15. Edge cases and quirks to reproduce

- Two-handed items use the left shoulder (§6.2 step 7).
- One "previous facing" per character for all held items (§6.4).
- Smoothing compares [0, 2π) values: crossing 0 snaps.
- Melee weapons and throwables use unscaled handles (§2.3).
- Melee wind-up counts twice in the item angle (once as α, once in ρ) (§14.4).
- The equip request may use zero handles (first equip).
- The pusher's first placement uses the unsmoothed angle without ρ.
- The server does not validate attach rules, only reach (§9.1); it applies no `OnUse`
  effects for multiplayer attaches.
- Sprite depth timers are not reset by releasing the scroll input (§7.2).
- Floor attachers outside a floor get (0,0) as the attach position (§8.1 step 5.3).
- `disableheadrotation` has no effect.
- An item whose prefab cannot flip X never changes its body facing (§5.1 step 7).
- An item stays where physics put the hand; only the hand IK moves it towards the data
  pose (§6.2 note).

---

## 16. Test plan

Hand-written fixtures (no install data):
- **Test human ragdoll**: torso, waist, head, both arms with forearms and hands (hand
  `spriteorientation` unset, ragdoll `spritesheetorientation` 180), shoulder anchors
  (−10, 43) / (−10, 43.3) px, jointscale 0.5 — enough for §6.
- **Test items**:
  1. `test_pistol`: `<Holdable slots="Any,RightHand,LeftHand" controlpose="true"
     aimpos="70,5" handle1="-25,-7"/>`, body 72 × 40, scale 0.5;
  2. `test_lamp`: `<Holdable slots="Any,RightHand,LeftHand,Head" holdpos="30,-50"
     aimpos="60,0" handle1="-20,0"/>`;
  3. `test_bar`: `<MeleeWeapon slots="Any,RightHand,LeftHand" aimpos="40,5" handle1="-8,0"
     holdangle="60"/>`;
  4. `test_rifle`: `<Holdable slots="Any,RightHand+LeftHand" holdpos="40,-10"
     aimpos="45,-10" handle1="-30,-15" handle2="26,5" holdangle="-35"/>`;
  5. `test_panel`: attachable `<Holdable attachable="true" aimpos="85,-10" pickingtime="5"
     pickkey="Use">` with a `<RequiredItem>`, body 31 × 25;
  6. `test_floorbox`: attachable with `attachestofloor="true"`;
  7. `test_shield`: `blocksplayers="true"`;
  8. `test_swing`: `swingamount="0,3" swingspeed="0.5" swingwhenaiming="true"`.

Tests:
1. Hold geometry: §14.1–§14.5 numbers (base, IK targets, target rotations) for both facings,
   given fixed limb transforms (unit tests on the placement function).
2. Hanging pose: no IK, hands not disabled, angle from the hand (§14.2, §14.4 idle).
3. Two-handed: left shoulder base, both hands disabled, handle2 default copy.
4. Rotation smoothing: 37.6 % per tick; snap on facing change; second item does not snap;
   snap when crossing 0.
5. Equip rotation 90° → 0 in 9 ticks; equip request snaps (dt 1).
6. Queue: two requests for the same item in one tick keep the first's order and the last's
   values; requests for an item dropped before the pass are skipped.
7. Swing noise values from P for given phases; phase advances without swinging flags.
8. Aim gating: `aimpos` 0 → never aims; can-aim rules; stun disables the aim branch in
   placement; ranged weapon disables `disablewhenrangedweaponequipped` items.
9. Worn on head: teleport position/angle, flips with facing.
10. Attach position: §14.7; wall ray with padding fraction; rounding towards the user; the
    four-side correction; floor attach and the (0,0) result; banker's rounding at .5.
11. `canAttach`: overlap with tolerance 4; other team; per-sub, per-hull and limited
    counts; strict hull containment; structure and cell fallbacks.
12. Attach/detach state: body removed/restored, messages and required items swapped, depth
    offset, flip-back on attach, save writes the attached-state message.
13. Network round trip: request fields, server reach check 171 px (floor allowance), state
    fields and the three client cases.
14. Sounds: `OnUse` once on a single-player attach; once on a client on confirmation; none
    on refusal.
15a. Full-body poses of §14.8 (1)–(4) on the vanilla-shaped test human: IK target, upper
    arm / forearm target angles and item angle within 1e−4; mirrored values facing left.
15b. Controllers (§6.9): fixture controllers with (i) no `limbposition`, (ii) a `RightHand`
    position without `allowusinglimb`, (iii) the same with `allowusinglimb="true"`, (iv) only
    a `RightFoot` position, (v) a `LimbPosition` (wrong case) hand child, (vi) a blocking
    second controller after an allowing first one → allows aiming: yes, no, yes, yes, yes,
    yes. Then each row of the §6.9 table: *can aim*, *using a controller* and the pose
    branch taken; a selected item with no controller forbids aiming but keeps the hold pose.
15c. Family (§2.2): an item with `<RangedWeapon>` before `<Holdable>` takes its hold data
    from the `<Holdable>`; an item with only `<RangedWeapon>`, `<RepairTool>`, `<IdCard>` or
    `<Rope>` queues no hold request.
15d. Active state (§4.1): `test_lamp` with an `OnActive` effect `Condition="-0.2"` on a
    contained fixture battery and a child `<LightComponent>`: hotbar → inactive, no drain,
    child off; right hand → active, drain 0.2/60 per tick with character = picker, child
    on; `Head` slot → active (drain, child on); dropped → inactive; a rifle-like fixture
    with `<Holdable slots="RightHand+LeftHand">` + `<Wearable slots="Bag">` worn in `Bag` →
    the holdable stays inactive. Broken item (condition 0) in the hand → effects still run.
15d. Drop hand (§10): one-handed in the right slot → right hand; in the left slot → left
    hand; two-handed → left hand; item already removed from the slots → right hand; a
    severed (not removed) left hand still used; missing arm limb → picker position.
15. **Parity (install, `#[ignore]`)**: vanilla revolver, flashlight, wrench, SMG and a
    signal component load with the §14 values; screenshot parity of a human holding each
    (idle and aiming, both facings) once the renderer draws held items.

---

## 17. UNVERIFIED (running-game checks)

1. Visual result of §14: the user's screenshots of the original confirm §14.8 (1) revolver
   aimed, (2) two-handed gun aimed and (3) the pipe at the mouth (all facing left). Still to
   capture: an idle revolver and an idle SMG (§14.8 (4), §14.5), facing both ways, with the
   item body debug draw to compare angles numerically.
2. §6.4 second-item no-snap when turning with two revolvers: dual-wield, turn quickly, watch
   the left-hand gun lag for a few frames.
3. §5.5 equip animation: frame-capture drawing a revolver while aiming.
4. §4.1 / §5.3 head-worn flashlight: hold two items, quick-equip a flashlight (it goes to
   the head), check that it shines forward and that the battery drains (hover the
   flashlight's battery slot after a minute: −12 condition).

---

## Decisions for the user

None.

---

## Ledger notes (to apply)

- (2026-12-21, applied) `S/` and `C/` `Holdable.cs`: active-state rule and worn-slot
  lights/drawing (spec: docs/specs/holdable.md §4.1, §5.3; light-component.md §4.2;
  item-sprites.md §6.10).
- `S/Items/Components/Holdable/Holdable.cs` — studying, reference: "Data, handles,
  equip/unequip, update and hold requests, worn placement, swing noise, equip rotation, use
  (attach), secondary use (depth/flip), attach position, attach rules and limits,
  attach/detach, attach-as, construction/load refresh, flip, save. (spec:
  docs/specs/holdable.md §2–§8, §12)"
- `C/Items/Components/Holdable/Holdable.cs` — studying, reference: "Placement preview,
  attach request write, attach state read with OnUse sound/effects. (spec:
  docs/specs/holdable.md §8.7, §9)"
- `V/Items/Components/Holdable/Holdable.cs` — studying, reference: "Attach state write,
  attach request read with reach check (no attach rules). (spec: docs/specs/holdable.md §9)"
- `S/Characters/Animation/AnimController.cs` — add to notes: "HoldItem queue and
  post-physics placement in full: aim branch, hanging vs hold pose, left shoulder for
  two-handed items, rotation smoothing with shared previous facing, pusher, IK. (spec:
  docs/specs/holdable.md §6)"
- `S/Items/Components/Holdable/MeleeWeapon.cs`, `.../Throwable.cs` — add to notes: "Hold
  request arguments, unscaled handles. (spec: docs/specs/holdable.md §5.6)"
- `S/Map/Structure.cs` — add to notes: "GetAttachTarget. (spec: docs/specs/holdable.md §8.4)"
- `S/Networking/NetConfig.cs` — add to notes: "Remote cursor smoothing. (spec:
  docs/specs/holdable.md §6.8)"

---

## Implementation status (Abyssal)

Implemented (2026-12-20) from this spec only, in
`crates/abyssal-sim/src/sim/weapons/hold/` (`mod.rs`, `place.rs`, `attach.rs`, `tests.rs`)
with the data in `crates/abyssal-content/src/prefabs/weapons.rs` (`HoldableDef`, `AttachDef`,
`WeaponDefs::holdable`).

- §2: every attribute of §2.1 is parsed (`equiprotationdegrees`, `handle2` with the copy rule,
  `controlpose`, `usehandrotationforholdangle`, the attach attributes). "The item's holdable"
  is the first `Holdable`/`MeleeWeapon`/`Throwable`. Every item with a holdable-family
  component carries the weapons module's `Weapon` component, so tools (extinguisher, welding
  tool, plasma cutter, flashlight) are placed and drawn like weapons.
- §4: equip resets the equip timer and queues the dt-1 equip request with the stale scaled
  handles.
- §5: hold requests of plain holdables (aim gating with *can aim*, `disablewhenrangedweapon
  equipped`), melee weapons (wind-up, idle, swing; unscaled handles) and throwables (§5.6
  table); swing noise (§5.4, noise map P), equip rotation (§5.5); worn placement in head and
  clothes slots (§5.3, teleport, handle flipped with the facing).
- §6: the per-character queue (§6.1), placement (`place::place`: aim branch with torso angle,
  non-aimable items along the torso, hand-rotation hold angle, hanging pose with the hand's
  sprite orientation, hold pose from the shoulder joint's anchor A, left shoulder for
  two-handed items, item centre at the solved hand anchor − H, IK targets base + H[i] with the
  current params' `armikstrength`/`handikstrength`, max ω 15), rotation smoothing with the
  shared previous facing (§6.4), the aiming and melee-aiming flags copied to "was aiming" and
  cleared at the end of the humanoid controller (§6.7), hands disabled in the hold pose,
  still-water torso damping. A swinging melee weapon's own body follows the placed item
  (velocities reset).
- §7.1: use of an attachable (single player: drop, move, attach; OnUse effects and sound via
  the generic `Used` event) and of a plain holdable (Aim + character-usable).
- §8.1: attach position inside a submarine (padded wall ray, rounding towards the user,
  four-side correction, floor attachers, banker's rounding); outside without a level only the
  clamp and the snap.
- §8.2: overlap with disallowed tags and doors (4 px tolerance), per-sub and per-hull limits,
  strict hull containment.
- §8.3: attaching removes the free body, sets `attached`, moves the rect; detaching is the
  existing timed pick; dropping gives the body back (§10 via `sim::item_bodies`).
- §10: drop position at the holding hand: hand + ((hand − arm).x / 2, (hand − arm).y / 2.5),
  left hand when it was held only in the left hand.
- §11: `OnUse` of a successful holdable use plays the component's `OnUse` sound
  (`view/audio/mod.rs`, from the tick's `InteractionEvent::Used`).
- §12: `hold::saved_attributes` gives the saved attributes (no save writer exists yet).

The aim wobble (§6.6) is `place::wobble`, from the hands' damage and the `AimWobble` stat of what is
worn on them (once per sprite on the limb), with the game time (2026-12-22).

The pusher (§6.5): `weapons/hold/pusher.rs` (2026-12-22; a body of its own per held shield, taken away while its
holder is out of action).

Hooks / not yet: the rope cases (§5.2 step 4, §5.3), remote cursor smoothing (§6.8, no
network), secondary use (§7.2 depth editing and flipping), attach-as prefabs, structures with
`allowattachitems`, level cells, outpost modules, other teams, `limitedattachable` (refused:
no `MaxAttachableCount` stat), the attached-state message/required-item swap (§8.3, §8.5),
the multiplayer attach request/state (§9), the placement preview (§8.7), "controllers that
allow aiming" (every selected controller blocks the aim branch: the spec does not say which
controllers allow aiming).

Tests: `hold/tests.rs` (§14.1–§14.5 both facings, §14.6 smoothing and equip rotation, §14.8
(1)–(4) full-body poses with IK angles, queue order §16.6, stun/climbing gates, swing
bounds), `hold/attach.rs` (§14.7, wall hit rounding, floor attacher, banker's rounding,
side correction), fixture tests in `tests/weapons.rs` (plain holdable pose, attach, drop at
the hand), install test `weapons_install.rs::vanilla_holdables_load_with_the_worked_example_values`.
Screenshots of the poses were not taken (a viewer was running on the 4 GB GPU).

**Applied (2026-12-20, follow-up):**
- §6.9: `ControllerDef::allows_aiming` (`controller_allows_aiming`: exact `limbposition`
  name, exact limb enum names, `allowusinglimb` default false); *can aim* looks only at the
  primary selection (no controller → forbidden); *using a controller* = the primary's first
  controller, else the secondary's, forbids aiming. Tests: content
  `controllers_that_allow_aiming` (15b i–v), fixture `selected_controllers_and_aiming`
  (table rows: nothing, lever, periscope, cabinet, bed as secondary).
- §2.2: the holdable family is `Holdable`, `MeleeWeapon`, `Throwable` only; hold data comes
  only from them. Tests: content `holdable_family_is_three_components` (15c); install test
  (extinguisher, welding tool, plasma cutter keep their pose through their `<Holdable>`).
- §10: the drop hand is decided in `drop_item` before the slots are cleared: any left-hand
  slot → left (two-handed items drop at the left hand); severed (not removed) hands and arms
  still give the position; no hand or arm → the picker's position. Test:
  `two_handed_items_drop_at_the_left_hand` (15d).
- §2.1 `characterusable` defaults to **true** for `Holdable`, `MeleeWeapon` and `Throwable`
  (content `ComponentInteraction`, `ThrowableDef`); before, plain holdable and throwable uses
  never succeeded (flares and glowsticks did not light).
- §7.2: the holdable's secondary use succeeds every tick while aiming (component contained
  requirements first, `interaction.md` §10.2), so `OnSecondaryUse` effects run: the captain's
  pipe smokes (tobacco −4/s), food and drinks are consumed. Install test
  `weapons_install.rs::vanilla_usable_items_fire_their_use_effects` (sweep of every vanilla
  item with `OnUse`/`OnSecondaryUse` effects on its holdable, ranged, pickable or wearable
  components, and the pipe).

**Spec answers (2026-12-20) to the implementation's open points; code to change:**
- *Controllers that allow aiming* — now §6.9 (derived from `limbposition` children; first
  controller only). Change: *can aim* must look at the **primary** selection only and must
  also refuse a selected item **without** a controller; *using a controller* must be true
  only for a controller that forbids aiming (primary, else secondary). Today every selected
  controller blocks the aim branch, so chairs, buttons and levers wrongly stop aiming and
  open cabinets/terminals wrongly allow it. Tests §16 15b.
- *Holdable family* — §2.2: only `Holdable`, `MeleeWeapon`, `Throwable`. Change: the content
  list that also counts `rangedweapon`, `repairtool`, `sprayer`, `levelresource`, `idcard`
  and `rope` as holdables must drop them; hold data must come only from the three elements
  (no hold request for an item that has none of them). Tests §16 15c.
- *Drop hand* — §10: the hand is decided while the item is still in the slots; any
  `LeftHand` slot → left, so **two-handed items drop at the left hand**. Change: the current
  rule "left hand when it was held only in the left hand" must become "left hand when it is
  in any left-hand slot", decided before the slot is cleared. Tests §16 15d.
- *`equiprotationdegrees`* — confirmed (§2.1): the attribute is `equiprotationdegrees`;
  `equiprotation` does not exist; vanilla sets neither. The current code is right; no change.

**§4.1 active rule applied (2026-12-21):** `HoldState::active` = equipped in one of the
holdable's own non-`Any` slot combinations (every slot of the combination holds the item;
melee weapons and throwables count only hand slots) and the prefab has a body
(`hold::equipped_in_own_slots`, `sync_active` each item update). A change switches the
inheriting child components at once (lights, misc parts). The holdable's `OnActive`
effects run while active and placed (also when broken) with the owner as character
(`effects/triggers.rs`), so the flashlight drains its battery only in a hand or on the head;
the worn placement (§5.3) runs only while active (a diving suit worn in `OuterClothes` is no
longer teleported to the torso by its two-handed holdable). Real-ragdoll pose test:
`tests/hold_poses_install.rs` (flashlight idle, revolver and SMG aimed level, captain's pipe,
both facings).
Measured on the real vanilla ragdoll (2026-12-21, `hold_poses_install`): every item angle is
as predicted (flashlight idle and pipe = torso angle τ ≈ ∓0.05 rad, revolver and SMG aimed
level = 0, both facings); item centres: flashlight idle 2 px, SMG 4 px, revolver **9 px
below** the §14.8 (1) prediction (the hand does not reach the stretched IK target against
gravity). Checked against the reference 2026-12-22: arm angles, stiffnesses (100, 100 and 10 ×
strength × mass) and the rotation torque are the same there. That torque is proportional to the
error, so a stretched arm hangs until torque and weight balance; the prediction of §14.8 (1) leaves
the weight out and is about 9 px too high for a one-handed, stretched pose. Nothing to change in
the hand IK. UNVERIFIED only as a picture: the original's screenshot of §14.8 (1).

# Light component (`LightComponent`): state, power, placement and per-frame light (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the **light item
component** of the original in full: its data, the on/off and active state (including the
state it inherits from a parent component such as a `Holdable`, a `Wearable` sprite or a
`Sonar`), the per-tick brightness from power, low-voltage and EMP flicker, when it is
switched off because of where its item is (held, worn, contained, loose, thrown, attached,
static), the light source it owns (position, offset, rotation, mirroring, cone textures),
what the client draws for it every frame, its signals, network and sounds, and worked
examples with install data.

Not here (linked): the light map itself, light volumes, shadow casting, blending,
brightness animation formulas, culling and the light limit (`world-rendering.md` §4);
turret lights rotated with the barrel (`turrets.md` §13); limb lights of characters
(`character-rendering.md` §7); the signal inputs in detail (`signal-components.md` §20);
power grids and voltage (`power.md` §4–§5); component conditionals (`conditionals.md`
§8.1); status effects (`status-effects.md`); plant light for planters (`growables.md` §10);
the AI target it feeds (`ai-core.md` §4); sound playback (`world-audio.md` §6).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing here has been compared with the running game yet
(§17 says how).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Items/Components/Signal/LightComponent.cs` (attributes, on/off, active override,
  static-light check, visibility in inventories, per-tick update, flicker and zap,
  signals, AI target, drop refresh)
- `C/Items/Components/LightComponent.cs` (light source state and colour, transform from
  parent body / turret / item body / item, light sprite drawn on the item, flips, client
  prediction, network read)
- `V/Items/Components/LightComponent.cs` (debounced state event, network write)
- `C/Map/Lights/LightSource.cs` (light source parameters read from the same element,
  `Update(time)` brightness animation, rotation and direction, sprite drawing, the
  flashlight recalculation special case)
- `C/Map/Lights/LightManager.cs` (per-frame positioning of body-attached lights, culling,
  priority, timer update)
- `S/Items/Components/ItemComponent.cs` (active flag, change event, parent and
  `InheritParentIsActive`, `<IsActive>` elements, default update)
- `S/Items/Item.cs` (component update loop, update list, load-time inheritance,
  `GetRootInventoryOwner`, `RootContainer`, `FindParentInventory`)
- `S/Items/Components/Power/Powered.cs` (voltage, min voltage, OnActive gating)
- `S/Items/Components/Holdable/Holdable.cs` (active while equipped, drop, light refresh on
  attach and detach)
- `S/Items/Components/Wearable.cs` (lights nested in wearable sprites, limb parent body)
- `S/Items/Components/Turret.cs` (child lights detached from the turret's active state)
- `S/Map/Explosion.cs` (EMP flicker timer)
- `S/Physics/PhysicsBody.cs` (draw position and rotation, facing)
- `S/Screens/GameScreen.cs` (light manager update in the tick)
- `C/Items/Item.cs` (drawable components drawn with the item)
- `L/Extensions/ColorExtensions.cs` (colour × number)
- Install data: `Content/Items/Tools/tools.xml` (`flashlight`, `flare`, `glowstick`,
  `handheldsonar`), `Content/Items/Electricity/lights.xml` (`lamp`, `emergencylight`,
  fluorescent lamps), `Content/Items/Electricity/signalitems.xml` (`alarmbuzzer`),
  `Content/Items/Electricity/poweritems.xml` (power distributor lights),
  `Content/Items/SearchLight/searchlight.xml`, `Content/Items/Diving/divinggear.xml`
  (diving suits, underwater scooter), `DLC/Home & Harbor/Content/Items/Prosthetics/
  Prosthetics.xml` (`flashlighteyes`), `Content/Lights/lightcone.png`,
  `Content/Sounds/sounds.xml` (`zap`, `zap_buzz`)

---

## 1. Overview

A light component is a **powered** component (`power.md` §2.2) that owns one **light
source** on the client. The shared part (server and client alike) keeps the on/off state,
the active flag and a smoothed **brightness** (0…1) driven by power. The client part turns
that into the light source's enabled flag and colour, places the light source at the item
(or at the body it follows), and the light map draws it (`world-rendering.md` §4).

| Part | When | Where |
|---|---|---|
| On/off, active flag, inherited active state | whenever set (signals, status effects, parent changes, equip) | shared |
| Brightness, flicker, zap, visibility rules | item update, each tick while active (§5) | shared (zap sound client) |
| Light source enabled + colour | with every brightness or state change | client |
| Light source transform (offset, rotation, mirroring, parent body) | each tick in the update; on flips, drops, attach, scale change | client |
| Position of body-attached light sources | each frame, before the light map (§9.1) | client |
| Blink / pulse / flicker animation (`CurrentBrightness`) | light manager update, first thing in the tick (§9.2) | client |
| Light map, light sprite, light sprite on the item | each frame | client |

---

## 2. Data

### 2.1 Component attributes

Names are data-format facts (read case-insensitively, `xml-reading.md`). "Instance" =
always taken from the sub or save element when present (`map-entity-prefabs.md` §4.8,
`submarine-format.md` §3.3.2).

| Attribute | Type | Default | Saved | Meaning |
|---|---|---|---|---|
| `Range` | float | 100 | yes, instance | Light radius in px. Clamped 0…4096 when set. |
| `LightColor` | colour | `255,255,255,255` | yes, instance | Colour; alpha scales intensity. Setting it clears the remembered `set_color` text (§10). |
| `IsOn` | bool | false | yes, instance | On/off (§4.1). |
| `CastShadows` | bool | true | yes, instance | Shadowed light volume (`world-rendering.md` §4.4). |
| `DrawBehindSubs` | bool | false | yes, instance | Background light; never casts shadows. |
| `Flicker` | float | 0 | no | 0…1; Perlin flicker amount (§8.2). |
| `FlickerSpeed` | float | 1 | no | Flicker speed. |
| `PulseFrequency` | float | 0 | yes | Hz, clamped 0…60. |
| `PulseAmount` | float | 0 | yes | 0…1. |
| `BlinkFrequency` | float | 0 | yes | Hz, clamped 0…60. |
| `IgnoreContinuousToggle` | bool | false | no | `signal-components.md` §20. |
| `AlphaBlend` | bool | true | no | Also draw the light sprite on the item with alpha blending (§9.4). |
| `LightOffset` | vector | `0,0` | no | Offset of the light from the item centre, px **before** item scale (§7.1). |
| `LightSpriteScale` | float | 1 | yes | **[client]** extra scale of the light sprite. |
| `ZapSoundTag` | string | `zap` | no | Sound tag of a low-voltage zap (§13). |
| `PlantLight` | float | 0 | yes | Plant light amount (hook, `growables.md` §10). |
| `PowerConsumption`, `MinVoltage`, `Voltage`, `VulnerableToEMP`, … | | | | `power.md` §2.2. Min voltage reads 0 while power consumption ≤ 0. |
| `InheritParentIsActive` | bool | true | no | Generic; for nested lights (§4.2). |
| `IsActiveConditionalComparison` | And/Or | And | no | Generic (`conditionals.md` §8.1). |

The component's `IsActive` is **not** saved for lights: the light hides the powered
component's saved active flag behind its own (§4.1), so saves carry only `IsOn`.

### 2.2 Light source parameters read from the same element

The light source is built from the **same XML element** (`world-rendering.md` §4.1 table).
Of its parameters, these matter for item lights and are not component properties:

| Attribute | Default | Meaning for item lights |
|---|---|---|
| `directional` | false | Shadow casters entirely behind the light are dropped; the texture is not changed (`world-rendering.md` §4.4). Use a cone texture for a cone. |
| `rotation` | 0 | Degrees. A **fixed extra rotation** of the texture and of the shadow direction, on top of the component's runtime rotation (§7.3). |
| `offset` | `0,0` | Texture-pixel shift of the override texture origin (and of the light sprite origin, rotated by `rotation`). Not the same as `LightOffset`. |
| `scale` | 1 | Light sprite scale factor. |
| `castshadows` | true | Read again by the light source (same value as the component's). |
| `comparison` + `<Conditional>` children | And, none | Light-source conditionals (§4.6). |
| `<LightTexture texture origin>` | `Content/Lights/pointlight_bright.png` when `texture` is empty | Override texture. Its origin matters: the texture range is range × (1 + max(|origin.x − 0.5|, |origin.y − 0.5|)). |
| `<Sprite>` / `<LightSprite>` (`alpha`) | none | Light sprite (glow on the lamp); `alpha` overrides its alpha. |
| `<DeformableSprite>` | none | Deformable light sprite. |

The light source's own `color` and `range` parameters are overwritten by the component
(§8.1); flicker, flicker speed, pulse and blink are copied from the component when the
light source is built and whenever the component's property changes.

---

## 3. State

Per component (shared): `isOn`; active flag (generic, §4); brightness `b` (0 at
creation, not saved); EMP flicker timer (0); time of the last `toggle` signal; last
`set_color` text; parent body (set only by a wearable sprite, §6.5); link to the item's
`Turret`, if any (found after load).

Per component (client): light source (enabled flag, colour, position, rotation, sprite
effects, parent submarine, parent body, offset from body, current animated brightness);
colour multiplier `m` (the brightness last passed to the light source); last state
received from the server and a prediction-reset timer (§11).

---

## 4. On/off and the active flag

### 4.1 `IsOn` and `IsActive` are tied together

- **Setting `IsOn` = v**: nothing happens if `isOn` already equals v **and** the active
  flag already equals v. Otherwise active := v and `isOn` := v; **[client]** the light
  source is enabled iff v and the item's condition > 0, with brightness `b` if enabled
  (else 0); on a server the state change is queued for the network (§11).
- **Setting the active flag** = v (from anywhere: parent inheritance, `<IsActive>`
  conditionals, status effects writing `IsActive`, signals of the generic component, the
  turret, the client network read): nothing happens if it already equals v. Otherwise the
  powered active flag := v (an inactive powered component also zeroes its current
  consumption) **and `isOn` := v**; **[client]** light source enabled := v with brightness
  `b` if v (else 0).
- So for lights `IsOn` and the active flag move together, except in the static case of
  §4.3, which clears only the active flag. A child light switched off by its parent
  therefore also saves `IsOn="False"`.
- Construction: active := `IsOn` (from the prefab or instance value).
- Item load (`S/Items/Item.cs`): after all components exist, every child whose
  `InheritParentIsActive` is true takes its parent's active flag (so `isOn` too); then
  each component's "item loaded" hook runs (§4.3).

### 4.2 Child lights (nested in another component)

A light element nested inside another component element is a **child** of that component
(`misc-item-components.md` §1.3). With `InheritParentIsActive` (default true):
- the light's active flag follows **every change** of the parent's active flag, at the
  moment of the change (so `isOn` follows too, §4.1);
- while the parent is inactive the light's own `<IsActive>` conditionals are **not**
  evaluated (`conditionals.md` §8.1), so the light stays off;
- while the parent is active the conditionals decide, every item update.

Vanilla parents of lights (survey, vanilla + Home & Harbor): item top level 506; `Turret`
16 (all with `InheritParentIsActive="false"`, `turrets.md` §13); wearable sprites 11
(diving suits, exosuits, `clownexosuit`, `pucs`, `slipsuit`, `flashlighteyes`,
`thermaleyes`); `RepairTool` 6 (welders and cutters, drawn by the repair-tool view);
`Holdable` 6 (`flashlight` ×2, `underwaterscooter`, `cargoscooter`, `flashlighteyes` ×2);
`Controller` 5; `Steering` 4; `Sonar` 3 (`handheldsonar`, `sonarmonitor`); others 5.

**Holdable parents**: the holdable is active exactly while it is equipped in one of its
own slot combinations (`holdable.md` §4.1). So a light nested in a `<Holdable>` is lit only
while the item is held in a hand **or worn by the holdable in a head/clothes slot**, and
is off on the floor, in a cabinet, in the hotbar or a bag, attached to a wall, or thrown.
This is what the flashlight's XML comment says.

### 4.3 Static lights (not updated per tick)

When the map has loaded (and in the editor when an item loads), and whenever the item's
physics body is enabled or disabled, and when a holdable is dropped or detached, the
component checks whether it needs per-tick updates:

1. Not `isOn` → active := false (generic flag only) and stop.
2. It is **static** if all hold: (no item body, or the body is disabled) and power
   consumption ≤ 0 and it has no parent component and no turret and no `OnActive` status
   effects and no `<IsActive>` conditionals. Then:
   - body := its parent body, else the item body; if (no body or it is disabled) and the
     item is not visible in an inventory (§5.2): `b` := 0, light source off; else `b` := 1,
     light source on with brightness 1 (no fade-in);
   - `isOn` := true; transform refreshed (§7); **[client]** light sub := item's sub;
   - the generic active flag := false (so the item update skips it; `isOn` stays true).
3. Otherwise active := true (per-tick update, §5).

Consequences (derived): a static light (vanilla `emergencylight`, neon signs, unpowered
decorative lights) is fully bright from load and never fades, zaps or follows EMP flicker
(§12) while it stays static. A `toggle`/`set_state` signal makes it go through §4.1 (the
early return does not apply because the active flag is false), so after its first switch
it is updated per tick like any other light.

### 4.4 `<IsActive>` conditionals

Children `<IsActive>`, `<IsActiveConditional>`, `<ActiveConditional>` of the light
element: evaluated by the item update **before** the component's update, every tick while
the parent (if any, with inheritance) is active, combined with
`isactiveconditionalcomparison`; the result is written to the active flag (§4.1), so it
also switches `isOn` and the light source (`conditionals.md` §8.1). Vanilla: flashlight
battery levels, handheld-sonar LED (`Sonar` `CurrentMode` = `Active`), junction-box and
power-distributor warning lights, reactor and nav-terminal lights, docking-port lights.

### 4.5 Broken item

While the item's condition is 0 the item update calls the broken update instead (no
`UpdateWhenBroken`): the light source is disabled with brightness 0. `b`, `isOn` and the
active flag are not changed, so the light comes back (fading from the old `b`) after a
repair.

### 4.6 Light-source conditionals

`<Conditional>` children of the light element are read by the light source as its own
conditionals, but they are evaluated only for light sources built with a conditional target
(limb lights of characters, `character-rendering.md` §7). An item light's source has none,
so they never switch an item light. No vanilla or Home & Harbor item light has such a child
(survey). Use `<IsActive>` (§4.4) instead.

---

## 5. Per-tick update (active, item not broken)

### 5.1 Steps

Runs in the item update (`game-loop.md` §2 step 13, `status-effects.md` item loop), in
component order (children before their parent, `misc-item-components.md` §1.3):

1. If the item has an AI target: when the light is active, the target's max sight range
   := range × 5 if it is ≤ 0; sight range := max(sight range, max sight range × `b`)
   (`b` of the previous tick). Hook: `ai-core.md` §4.
2. `OnActive` status effects of the light with the powered rule: every tick if both
   current and configured power consumption are ≤ 0, else only while voltage > min voltage
   (strict) (`power.md` §5.2). **[client]** The power-on sound rule of `power.md` §5.2
   runs here too.
3. If an effect just made the light inactive → stop (do not switch it back on).
4. **[client]** Light sub := the item's submarine (none outside).
5. Visibility: V := "visible in an inventory" (§5.2); O := the root inventory owner if it
   is a character. If (the item is in a container item **and** not V **and** no O) or (O
   exists and O's invisibility timer > 0): `b` := 0, light source off, stop.
6. Transform refresh (§7).
7. Body B := the parent body (wearable sprite) if set, else the item's body. If (no B or B
   disabled) and not V: `b` := 0, light source off, stop.
8. EMP flicker timer −= dt.
9. Random draws (both **unsynced**, `random.md` §3.1, on server and clients alike):
   r₁ := `Range(0, 1)`; only if r₁ < 0.05: r₂ := `Range(0, min voltage)` (one draw also
   when min voltage is 0, returning 0). If r₁ < 0.05 and (voltage < r₂ or flicker timer
   > 0): **zap**: **[client]** if voltage > 0.1, play the sound tag `ZapSoundTag` at the
   item (hull guess: current hull, §13); `b` := 0. Otherwise: `b` := lerp(`b`, T, 0.1)
   with T = 1 if power consumption ≤ 0, else min(voltage, 1).
10. Light source on with brightness `b` (§8.1).

"Voltage" is the powered component's voltage as a device sees it (`power.md` §4.2): grid
voltage when wired, otherwise the stored voltage that status effects set (batteries in
handheld items) and that decays by dt per tick in the power phase.

### 5.2 "Visible in an inventory" (V)

1. If the item's root inventory owner is a **character** and the item's root container
   (the outermost container item, none when the item sits directly in the character
   inventory) is **not** an item whose `Holdable` is active → V = false.
2. Otherwise V = true iff no inventory up the chain from the item belongs to an item
   container that hides its items (`hideitems`, `item-containers.md`).

Note rule 1 makes V false for every item **directly** in a character inventory (no root
container), held or not. A held or holdable-worn item still shines through step 7: its
body is enabled. V only matters for items without an enabled body.

### 5.3 Where the item is: summary (derived from §4.2, §5.1, §5.2)

| Item situation | Body | Light |
|---|---|---|
| Static item (wall lamp), no container | none | on (static §4.3 or per tick) |
| Held in a hand | enabled | on (subject to power/conditionals; child lights need the holdable active) |
| Holdable worn in `Head`/`Headset`/`HealthInterface`/clothes slot (`holdable.md` §5.3) | enabled | **on**, follows the item (§7) |
| Wearable worn: light nested in a wearable sprite | item body disabled, parent body = limb | **on** while the wearable is active, follows the limb (§6.5) |
| In a hotbar/`Any` slot or a bag slot of a character | disabled | off (V false) — but `OnActive` effects still run (step 2 comes first) |
| Inside an item in a character inventory (rifle on the back, toolbox in a bag) | disabled | off (V false unless the outermost item is a held/active holdable and nothing hides items) |
| In a cabinet/crate that hides items | disabled | off |
| On a shelf/rack that shows its items (`hideitems="false"`) | disabled | on, at the item (body draw position) |
| Loose on the floor, floating, thrown in flight | enabled | on (child lights of a holdable: off, parent inactive) |
| Attached to a wall (attachable holdable) | static / none | on (top-level lights); child lights of the holdable off |
| Owner character invisible (invisibility timer > 0) | — | off |
| Item hidden (editor layer hidden, hidden-in-game) | — | **[client]** light source always disabled |

So the two statements of earlier specs are reconciled as follows: lights of items
**contained in other items** of a character inventory (and of items in containers that
hide items) are off; lights of **worn** items are **on** — both holdables worn in a head
or clothes slot and lights nested in wearable sprites. A worn wearable's light is off only
while the wearable is not worn (then its parent is inactive).

---

## 6. Worked rules for parents

### 6.1 Holdable

Active rule: `holdable.md` §4.1. Equip → children active (→ `isOn`); unequip, drop,
attach → children inactive. Each item update the child light's conditionals run first,
then its update (§5), then the holdable's update (its own `OnActive`, e.g. battery drain).

### 6.2 Throwable / top-level lights on holdables

Lights that are **not** nested (flare, glowstick, alien flare, ritual lantern, molotov,
signal components) do not depend on the holdable. A flare is switched on by its own use
effect (`IsOn="true"`) and then burns wherever it is: in the hand, thrown, on the floor,
and also in the hotbar or a bag (light hidden by §5.1 step 5/7, but its `OnActive`
condition loss still runs in step 2).

### 6.3 Turret

Lights that are children of a `Turret` have `InheritParentIsActive="false"` in vanilla;
the turret switches them through its signals and rotates them with the barrel
(`turrets.md` §13). Their light source is positioned at the barrel (§7.2).

### 6.4 Sonar

The handheld sonar's LED is a child of `Sonar`. The sonar is active from construction
(`sonar.md` §2), so the LED inherits active (its prefab `IsOn="false"` is overridden by the
parent's flag when the sonar's constructor activates it, and again at load), and its
conditional `CurrentMode = Active` decides each tick (`sonar.md` §13).

### 6.5 Wearable sprites

A light element nested in a wearable's `<sprite>` belongs to that wearable sprite; its
parent component is the `Wearable`. When the wearable sprite is equipped on a limb, the
light's **parent body** := that limb's body; when unequipped, none. The wearable's active
flag (true while worn) is inherited. Position and rotation then follow the limb (§7).

With several lights in one sprite the original has the earlier ones more than once in the item's list of
components (`net-entity-events.md` §4.1). It updates and saves such a light as often as it is in the list.
Abyssal has it once; only the numbers of the wire follow the original.

---

## 7. Light source transform (client)

### 7.1 Offset

o₀ := `LightOffset` × item scale. If o₀ ≠ 0: negate x if the item is flipped in X, negate y
if flipped in Y, then rotate by −(item rotation in radians) (i.e. the item's visual
rotation). Otherwise o := 0.

### 7.2 Position source (first match)

1. **Parent body** (wearable sprite): the light follows that body, offset o.
2. **Turret**: position := (item rect left + transformed barrel position x, item rect top −
   transformed barrel position y) + o, sub-local (`turrets.md`).
3. **Item body** (any physics body, enabled or not): the light follows the item body,
   offset o.
4. Otherwise: position := item position (sub-local) + o.

"Follows a body" means: each frame, before the light map is built, the body's draw
transform is refreshed (interpolated, `physics-body-net.md` §2) and the light position :=
body draw position (world) + o, minus the light sub's draw position when the light has a
sub (positions of lights in a sub are sub-local). So a held or thrown light moves smoothly
with the interpolated body, every frame.

### 7.3 Rotation and sprite effects

With a followed body B (cases 1 and 3):
- light rotation R := B's **draw rotation** if B faces right (Dir > 0), else B's draw
  rotation − π;
- sprite effects := none (facing right) / flip vertically (facing left) if B is enabled;
  if B is disabled, the item's sprite effects (its X/Y flips).

Without a body (cases 2 and 4): R := −(component runtime rotation) − item rotation
(radians); sprite effects := the item's sprite effects. The component runtime rotation is
set only by turrets.

R is set in the transform refresh (each tick of §5.1 step 6, and on the events of §7.4),
**not** per frame. B's draw rotation at that moment is the value of B's last draw refresh,
i.e. the interpolated rotation of the last frame drawn before this tick (derived quirk: a
held light's direction lags the drawn item by up to one frame plus one tick when it turns
fast). Abyssal reproduces it by having the view keep, per light-following body, the draw
rotation of the last frame drawn and latching R from it when a new tick arrives.

The cone direction used for drawing and for directional shadow culling is the angle
R − (light-source `rotation` parameter), measured counter-clockwise in world space (y up);
textures are drawn rotated by −R + `rotation` in screen space (`world-rendering.md` §4.4).
A cone texture with origin (0, 0.5) (`lightcone.png`) has its apex at the light position
and opens toward +x of the texture, so the cone points along R.

### 7.4 Other transform refreshes

- Item flipped in X / Y (sub editor, in-game flip of an attachable, the holder turning):
  if the prefab can flip on that axis and there is a light sprite, the light sprite
  effects toggle that flip; then the transform is refreshed.
- Item scale changed: light sprite scale := item scale (× `LightSpriteScale` at
  construction); position := parent body position or item position; refresh.
- Holdable dropped (`Drop` hook of the light): refresh. Holdable attached to a wall or
  detached: the item body's draw transform is reset without interpolation, then every
  light of the item refreshes, then §4.3 runs again.
- Item moved by the editor or by a sub move: the light position moves by the same amount.

### 7.5 Holder facing and flip timing

A held item is mirrored inside the holder's flip (`animation.md` §15 step 3) — body facing
negated in the same tick the character turns — so from the next transform refresh its
light rotation uses draw rotation − π. A holdable worn on the head flips in its own next
update (`holdable.md` §5.1 step 7), one tick after the character. Wearable-sprite lights
follow the limb, which flips with the ragdoll (`ragdoll.md` §4; all vanilla human limbs
flip), so their R also gains −π when the wearer faces left.

---

## 8. Colour and brightness

### 8.1 Colour of the light source

When the light source is switched on with brightness `x` (§4.1, §5.1 step 10): colour :=
C × `x`, per channel **including alpha**, each product clamped to 0…255 and truncated to a
byte (`L/Extensions/ColorExtensions.cs`); the multiplier `m` := `x`. C = the turret ammo's
light colour for this light's identifier when the item has a turret with an active ammo
item that defines one (`turrets.md` §2.2), else `LightColor`. Setting `LightColor` while
the light is on sets colour := C × `m` (on) or transparent (off). A received `set_color`
re-applies the colour with `m` (§10).

### 8.2 Per-frame animation (`CurrentBrightness`)

The animated factor a ∈ [0, 1] of blink, pulse and flicker is computed by the light
manager from a global timer (`world-rendering.md` §4.2; flicker uses the cached noise map
`M`, `perlin-noise.md` §3). It is recomputed in the **tick** (game-loop step 1), for every
light source that was in the previous frame's drawn list and is enabled; lights that were
culled keep their old factor until drawn again.

The light's contribution therefore scales with `b` (folded into the colour bytes) × a
(applied at draw time); for non-shadow lights the colour is multiplied by a again
(`world-rendering.md` §4.4).

### 8.3 Effective colour formula (for tests)

colour bytes c = trunc(clamp(C × b)), per channel; shadowed volume intensity =
c.rgb × (c.a / 255) × a / 255.

---

## 9. What the client draws per frame

### 9.1 Light map entry

For each light source that is enabled and has (colour alpha ≥ 1 and range ≥ 1) or a light
sprite alpha override: position it (§7.2 follow rule), skip it if above the level's top,
cull it against the view with its effective range (texture range, or larger light sprite
or tiled size), give it a priority (range × 2 if it belongs to the controlled character's
sub × 10 if it casts shadows × alpha × multiplier) and apply the shadow-casting light
limit (`world-rendering.md` §4.5). Volumes, non-shadow textures and light sprites:
`world-rendering.md` §4.4–§4.5.

The light volume of a moving light is recalculated when it moves more than 10 px from
where it was last calculated or turns by more than 0.02 rad, otherwise the old volume is
translated; at most 5 recalculations per frame (`world-rendering.md` §10). Special case
(reproduce): a light whose parent body belongs to an item with identifier `flashlight`
**always** requests recalculation.

### 9.2 Timer

The light manager timer t += dt each tick (wraps at 100 000 s); §8.2.

### 9.3 Light sprite in the light map

`world-rendering.md` §4.4 ("Light sprites"): at the light position, origin = sprite origin
+ the rotated `offset` parameter (mirrored by the sprite effects), rotation −R + `rotation`,
scale = item scale × `LightSpriteScale` × `scale`, colour = (light colour rgb, (sprite alpha
override or colour alpha/255) × a).

### 9.4 Light sprite drawn on the item (`AlphaBlend`)

A light with `AlphaBlend` true and a light sprite is a **drawable component** of its item:
it is drawn in the item's own world draw (after the item's sprite and decorative sprites,
drawable components in reverse order), at depth (item draw depth − 0.0001), when (the item
has no body or the body is enabled) and `b` > 0 and `isOn` and the light source is enabled:
- position: the item body's **draw position** when the item has a body (the light offset is
  **not** added in that case — derived quirk of the expression), else item draw position +
  o (§7.1);
- origin: the sprite origin, mirrored on each axis flipped by the light sprite effects;
- colour: C (§8.1) with its alpha replaced by the sprite `alpha` if given, then the
  **alpha** × `b` (the rgb is not scaled, corrected 2026-12-22; not × a);
- rotation −R; scale item scale × `LightSpriteScale`; effects = the light sprite effects.

Held items draw it at the held item's depth (`character-rendering.md` §4.4), so a held
glowstick's glow sits with the item.

---

## 10. Signals

`signal-components.md` §20 (`toggle` with `IgnoreContinuousToggle`, `set_state`,
`set_color`). All go through §4.1 / §8.1. **[client]** After `set_color` the light source
colour is refreshed with the current multiplier and enabled flag. The generic component
inputs (`activate`, `use`, `set_active`, …) do not apply: the light handles only these
three names.

## 11. Network and saving

- Server: every `IsOn` change starts (or restarts) a 0.5 s quiet timer; when it expires and
  the active flag differs from the last sent state, one event with the active flag (1 bit)
  is sent (`signal-components.md` §20). Byte layout: networking spec.
- Client: reading the event sets the active flag (§4.1) and remembers it as the server's
  state. A local `IsOn` change made after a server state was received starts a 1 s timer
  (restarted by further changes); when it expires the active flag is reset to the last
  received server state (prediction correction).
- Saved: `Range`, `LightColor`, `IsOn`, `CastShadows`, `DrawBehindSubs`, `PulseFrequency`,
  `PulseAmount`, `BlinkFrequency`, `LightSpriteScale`, `PlantLight` and the powered fields
  (`map-entity-prefabs.md` §4.8, `submarine-format.md`). `b`, timers and the light source
  state are not saved.

## 12. EMP

An EMP explosion sets the flicker timer of the item's **first** light component to
min(strength × distance factor × 10, 10) s (`power.md` §11, `attacks-and-explosions.md`).
While the timer is > 0 each update zaps with probability 0.05 (§5.1 step 9), so the light
stutters. Only lights updated per tick react (static lights, §4.3, do not).

## 13. Sounds

- **Zap**: §5.1 step 9, tag `ZapSoundTag` (default `zap`: `Zap1…5.ogg`, range 500; the two
  power-distributor lights use `zap_buzz`: `MACHINERY_zap1…5.ogg`, volume 0.2, range 500),
  played at the item world position with the current hull as hull guess, only on clients,
  only when voltage > 0.1. Per update, so a dying lamp buzzes at a tick-rate-dependent
  rate (`world-audio.md` §6, light component row).
- Generic item sounds of the component (`world-audio.md` §6): e.g. `alarmbuzzer`
  (`OnActive` loop while active, blink 2.6 Hz), `flare` (`FlareLoop.ogg` `OnActive` loop);
  `OnActive` sounds start after the component has been active for 0.02 s and stop when it
  turns inactive.
- Ignition sounds belong to the item's use effects (flare and glowstick `FlareIgnite.ogg`
  in the throwable's `OnUse` effect).

## 14. Order per tick and per frame (summary)

Tick (`game-loop.md` §2):
1. Step 1 **[client]**: light manager timer and animated factors (§8.2).
2. Any time during the tick: equip/unequip/drop (inventory, character input), signals,
   status effects → active flag / `IsOn` changes at once (§4.1); child lights follow
   immediately (§4.2).
3. Step 13 power phase: device voltages, stored voltage decay (`power.md` §4).
4. Step 13 item update, per item: `Always`/`OnContained` effects, then per updateable
   component in component order: parent-inactive check, `<IsActive>` conditionals,
   **[client]** sounds, then the update (§5) or the broken update (§4.5).
5. Step 14 animation: held items mirrored when the holder flips (§7.5).

Frame: light map (§9.1, positions of body-following lights refreshed), then the scene
(items draw their alpha-blended light sprites, §9.4), then the light map is multiplied
over the scene (`world-rendering.md` §3.2).

---

## 15. Worked examples (install data; derived)

Common numbers: dt = 1/60 s. Fade-in from `b` = 0 toward T with factor 0.1 per tick:
`b`ₙ = T(1 − 0.9ⁿ): 10 ticks 0.651 T, 22 ticks 0.902 T, 44 ticks 0.990 T.

### 15.1 Flashlight (`flashlight`)

Data: `Scale="0.5"`, body 48×15; `<Holdable slots="Any,RightHand,LeftHand,Head">` with an
`OnActive` effect `targettype="Contained" Condition="-0.2"` requiring a contained
`mobilebattery`; two child lights, both `directional="true"`, `range="800"`,
`powerconsumption="10"` (min voltage 0.5), colour `0.5,0.5,0.5,1.0` → (127, 127, 127, 255),
texture `lightcone.png` origin (0, 0.5) → texture range 800 × 1.5 = 1200:
- light A: `Flicker="0.02"`, `<IsActive targetcontaineditem="true" condition="gt 1.0">`;
- light B: `flicker 0.8`, `flickerspeed 1`, `pulsefrequency 0.1`, `pulseamount 0.5`,
  `<IsActive targetcontaineditem="true" condition="lte 1.0">`.
`<ItemContainer hideitems="true">` with `Containable items="mobilebattery"` and an
`OnContaining` effect `Voltage="1.0" setvalue="true"` on the flashlight (default
`excludebroken`, so only while the battery's condition > 0).

Component order: light A, light B, holdable, item container.

1. **In a cabinet or the hotbar**: holdable inactive → both lights inactive (`isOn` false).
   No light. No battery drain (holdable not updated).
2. **Equipped in the right hand with a full battery (condition 100)**: holdable active →
   both lights active. Each tick: power phase decays the stored voltage to 1 − 1/60 =
   0.98333; light A's conditional (battery condition > 1) → active, light B's → inactive;
   light A: r₁ < 0.05 happens but r₂ ∈ [0, 0.5) never exceeds 0.983, so no zap; `b` →
   0.98333 (fade-in as above: 0.64 after 10 ticks); then the holdable drains the battery
   by 0.2/60 per tick; then the container effect sets voltage := 1. Light colour bytes at
   `b` = 0.98333: (124, 124, 124, 250). Flicker factor a = 1 − 0.02 · M(u, u/2),
   u = t mod 255.
3. **Position and direction**: light A follows the flashlight's body (no `LightOffset`), at
   the body's interpolated draw position each frame, i.e. the cone apex is the **item
   centre**. Facing right: R = body draw rotation; facing left: R − π. Idle pose
   (`holdable.md` §14.3) points the cone along the item's lamp end, aimed it points at the
   cursor.
4. **Battery life**: 99 / 0.2 = 495 s on light A, then the battery's condition is ≤ 1 and
   light B takes over (strong flicker plus a 10 s pulse) for the last 5 s; at 0 the
   container effect stops, the voltage decays by 1/60 per tick to 0 within 1 s, light B
   fades toward the falling voltage and zaps (probability 0.05 × (1 − V/0.5) per tick once
   V < 0.5), then stays dark (`b` → 0). Without any battery: no contained item → both
   conditionals false → dark.
5. **Worn on the head** (both hands busy, quick equip, `inventory.md` §12.3): the holdable
   is active in the `Head` slot (its own combination), so the lights are on; the item is
   placed at the head each update (`holdable.md` §5.3), its body is enabled, so the cone
   follows the item at the head, pointing in the facing direction (R gains −π when the
   head body faces left). Battery drains as when held.
6. **Dropped**: holdable inactive → lights off on the floor (the original's "flashlight
   only shines while held").

### 15.2 Flare (`flare`)

`<Throwable>` `OnUse` effect: `IsOn="true"` on the light when it is off (sound
`FlareIgnite.ogg`). Top-level light: colour (255, 0, 0, 255), `Flicker="0.5"`, range 600,
no power consumption (T = 1), default point texture; `OnActive` effects `Condition="-0.125"`
(item `health="50"` → 400 s of burning), particles only while `PhysicsBodyActive`;
`OnBroken` → `IsOn="false"`; `FlareLoop.ogg` `OnActive` loop.
- Held after use: body enabled → light on, fading in to 1.
- Thrown: same light, moving with the interpolated body.
- Put in the hotbar while burning: light hidden (V false, body disabled) but still active:
  condition keeps falling (step 2 runs before the visibility check) and the loop sound plays.
- Burnt out: condition 0 → `OnBroken` switches it off; broken update keeps the source off.

### 15.3 Glowstick (`glowstick`)

Like the flare: colour (50, 255, 50, 255), range 400, no flicker, `health="20"`,
`OnActive` `Condition="-0.0125"` → 1600 s. It has a light sprite (`tools.png`
374,140,62,20, `alpha="1.0"`): drawn additively in the light map and, with `AlphaBlend`
default true, on the item at item depth − 0.0001 (§9.4) at the body draw position.

### 15.4 Wall lamp (`lamp`)

`lightcolor="1.0,1.0,1.0,0.5"` → (255, 255, 255, 127), range 800, `powerconsumption="5"`,
texture `pointlight_bounce.png` origin (0.5, 0.5), light sprite (additive "top light"),
input `power`. Not static (consumes power) → updated per tick. Grid voltage 1 → `b` → 1.
Power cut: the voltage falls by 1/60 per tick from 1 (`power.md` §4.2); `b` follows the
falling target; once V < 0.5 each tick zaps with probability 0.05 × (1 − V/0.5) and blanks
`b` to 0 (zap sound since V > 0.1); after ~1 s V = 0, `b` → 0 and the lamp is dark.
Brownout at V = 0.25: steady `b` ≈ 0.25 with zaps at 0.025 per tick (≈ 1.5/s).

### 15.5 Emergency light (`emergencylight`)

`lightcolor="255,0,0,25"`, range 250, `IsOn="true"`, `castshadows="false"`, `alphablend`,
no power input. Static (§4.3): on and fully bright from load, never updated, no EMP
flicker until a signal switches it.

### 15.6 Searchlight (`searchlight`)

Light nested in `<Turret>` with `InheritParentIsActive="false"`, `directional="true"`,
`drawbehindsubs="true"` (no shadows), range 2500, `powerconsumption="50"`, cone texture
origin (0, 0.5), `IsOn="true"`. Positioned at the barrel, rotated with it, switched by the
turret's light signals (`turrets.md` §13). Powered: `b` follows min(voltage, 1).

### 15.7 Diving suit helmet light (`divingsuit`)

Nested in the head wearable sprite: range 200, colour (250, 224, 165, 255), power 10,
`IsOn="true"`, texture `divinghelmetlight.png` origin (0.05, 0.5); `OnWearing` effect
`Voltage="1.0"` every 0.1 s while the wearer is alive. Worn: parent body = head limb,
active with the wearable; between the effect's applications the voltage decays to
1 − 6/60 ≈ 0.9, so T ripples between ≈ 0.92 and 1 and `b` smooths it. Facing left: R =
head draw rotation − π. Wearer dead: no voltage → fades out within ~1 s.

### 15.8 Handheld sonar LED (`handheldsonar`)

Child of `Sonar`: colour (120, 255, 120, 255), range 25, power 10, pulse 0.5 Hz amount
0.8, no shadows, conditional `CurrentMode = Active`. Lit while the sonar is in active mode
and the item's body is enabled (held, loose) and a charged battery keeps the voltage up
(`sonar.md` §13).

---

## 16. Test plan

Unit tests (hand-written fixtures, injected unsynced RNG):
1. `IsOn`/active coupling (§4.1): set `IsOn` true/false, set active false → `isOn` false;
   early returns; static case keeps `isOn` true with active false; a signal after that
   re-activates.
2. Child inheritance (§4.2): fixture item `<Holdable><LightComponent IsOn="true"><IsActive
   targetcontaineditem="true" condition="gt 1.0"/></LightComponent></Holdable>` plus a
   container: unequipped → off; equipped → on only with a contained item of condition > 1;
   unequipped again → off and `isOn` false; load with the holdable inactive → off.
3. Static check (§4.3): unpowered top-level light without body → `b` = 1 at load, not in the
   update list; with a body that is disabled and inside a hiding container → off.
4. Update steps (§5.1) with scripted r₁, r₂: zap when r₁ < 0.05 and V < r₂; no second draw
   when r₁ ≥ 0.05; one draw of `Range(0, 0)` when min voltage is 0; lerp values for T = 1,
   T = 0.25; EMP timer forces zaps.
5. Visibility table (§5.3): every row with a fixture.
6. Transform (§7): offset mirrored and rotated; body facing left → R − π; no body → −(rot) −
   item rotation; sprite effects for enabled/disabled bodies; R latched per tick.
7. Colour bytes (§8.1): (127,127,127,255) × 0.98333 → (124,124,124,250).
8. Network (§11): 0.5 s debounce on the server, 1 s client correction.
9. Worked examples §15.1 (battery 100 → light A for 495 s, light B for the last 5 s; the
   drain only while equipped), §15.2 (flare burns in the hotbar), §15.4 (fade after a power
   cut).

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`): spawn `flashlight` + `batterycell`,
equip, run 60 ticks: light A active, `b` > 0.98 × 0.983, battery condition 100 − 0.2;
drop it: both lights inactive; put it on the head: light active and positioned at the head.

Screenshot checks the user can take in the original (also the §17 list):
- S1: flashlight held, facing right and left, idle and aiming, in a dark room (cone
  direction and apex at the item centre).
- S2: flashlight on the head (both hands full): is the item visible, and where does the
  cone point?
- S3: flashlight on the floor and in the hotbar: no light.
- S4: lit flare put in the hotbar: tooltip condition keeps falling; no light visible.
- S5: lamp after cutting its power: fade and zaps for about a second.
- S6: diving suit worn, facing both ways: helmet beam direction.

## 17. UNVERIFIED (running-game checks)

1. §7.3 rotation lag of a held light: record a frame capture while swinging an aimed
   flashlight quickly; the cone should trail the sprite by about a frame.
2. §5.3 head-worn flashlight shines (S2) — derived from the active rule; confirm in game.
3. §15.2 flare keeps burning in the inventory (S4).
4. §4.3 static emergency light ignores EMP flicker: detonate an EMP grenade next to an
   emergency light that was never switched, and next to a lamp.
5. §15.1 step 4 battery timings (stopwatch ~8 min 15 s on a full battery, then 5 s of
   strong flicker).

## Decisions for the user

None.

---

## Ledger notes (applied 2026-12-21)

- `S/Items/Components/Signal/LightComponent.cs`, `C/Items/Components/LightComponent.cs`,
  `V/Items/Components/LightComponent.cs`, `C/Map/Lights/LightSource.cs`,
  `C/Map/Lights/LightManager.cs`: notes appended (spec: docs/specs/light-component.md).

## Implementation status (Abyssal)

Implemented 2026-12-21 from this spec (and, after the user's decision of 2026-12-21, checked
against the reference for behaviour only):

- Simulation: `crates/abyssal-sim/src/sim/lights.rs` (`ItemLights`, `LightState`, API
  `Simulation::item_lights` / `light_zaps`). §4.1 on/off = the powered component's active
  flag; §4.2 children of a `Holdable`/`MeleeWeapon`/`Throwable`/other modelled parent take
  its flag at load and on every change (`lights::parent_changed`), and their `<IsActive>`
  conditionals are skipped while the parent is inactive (`items.rs`
  `apply_active_conditionals`); §4.3 static check at build (body from the prefab, power
  consumption, parent, turret, `OnActive` children, conditionals); §4.5 broken → source off;
  §5.1 steps 3–10 (visibility V and owner rule of §5.2, body-enabled rule, EMP timer, the two
  unsynced draws, zap, fade 0.1 toward min(voltage, 1)), run right after the light's powered
  part in the item loop; §12 EMP timer from explosions (`weapons/explosion.rs`).
  Runtime item records now carry the prefab light values (`submarine.rs`
  `default_item_record`), so spawned lights have their real colour.
- Client: `crates/abyssal/src/view/items/lights.rs`. Lights of items drawn per frame (held,
  worn, thrown, loose, spawned, on shelves) are per-frame lights (no longer baked in the
  static scene); position = the drawn (interpolated) body or held pose + the §7.1 offset;
  rotation §7.3 (− π facing left) with the per-tick latch from the last frame's draw
  rotation; cone textures at their origin, shadowed cones get oriented volume UVs
  (`abyssal-render` `light.wgsl`, `light_volume.rs`: origin, rotation, square half-size
  range × (1 + 2·max|origin − 0.5|)); colour bytes C × `b` (§8.1) with the animation folded
  in (§8.2: volumes × a, plain sprites × a²); culled against the view, sorted by priority
  (§9.1, without the controlled-sub factor), at most 64 per-frame lights. Static scene lamps
  keep their baked light but take `b` (0 while the source is off) from the simulation every
  frame through `WorldFrame::light_power` (renderer brightness = (a, b) per light: volumes
  a·b², plain a²b², light-map light sprites rgb × b / alpha × a, alpha-blended light sprites
  × b). Docking-port lights, junction-box warnings, reactor/nav lights and every powered
  lamp now follow power, `IsOn`, signals and conditionals.
- Tests: `tests/lights_install.rs` (flashlight in hotbar / held / unequipped / on the head /
  dropped with light A and B, battery −0.2/s only while active; emergency light static at
  `b` = 1; unwired lamp on but dark; cargo scooter light; artifact case voltage),
  `tests/weapons.rs::holdable_child_light_follows_the_equip` (fixture). Zap sounds (§13):
  `Simulation::light_zaps` → the view plays `ZapSoundTag` (default `zap`) once per tick.
  `view/items/lights.rs` unit tests (held pose interpolation, offset rotation).

Not done / deviations:
- Lights nested in **wearable sprites** (§6.5) are components since 2026-12-22: they come before
  their wearable in the component order, use power, take signals and effects, follow the wearer
  (`sim/lights.rs`), go out with the wearer's death and are drawn at the limb
  (`view/items/lights.rs`). `exosuit` and `clownexosuit` get their voltage from their own `OnWearing`
  effect. Not reproduced: of two lights in one sprite the original registers the first twice.
- The owner's invisibility timer (§5.1 step 5) is a hook (no invisibility affliction).
- Light sprites of per-frame items: in the light map for all (§9.3) and on the item (§9.4), held
  ones included (2026-12-22, `Simulation::lights_of`, `view/characters/worn.rs`; GPU test
  `a_glowstick_glows_in_the_hand`).
- Per-frame item lights take `range`, `castshadows` and `drawbehindsubs` from the item as saved
  (2026-12-22, `LightView`); items made during a round have the prefab's. The lamps of
  `divingsuit`, `exosuit` and `clownexosuit` are checked with the install
  (`suit_lamps_need_their_fuel_and_a_living_wearer`).
- `directional` occluder culling (§2.2) is not applied (cone textures are 0 behind the apex).
- The 10 px / 0.02 rad volume recalculation rule (§9.1) is not reproduced: per-frame light
  volumes are rebuilt every frame.
- Frame time measured on the Humpback test round (see the agent report of 2026-12-21).
- Turret lights (§6.3) are drawn only by `view/turrets.rs`, at the barrel position; until
  2026-12-22 the per-frame item lights drew each a second time without the barrel's rotation.
- 2026-12-22: lights with colour alpha 0 keep their glow sprite (§9.1); static lamps take
  their colour from the simulation each frame; the flicker reads the cached noise.

# Item sprites in the world: decorative, broken, contained and animated sprites (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
client draws an item's sprites in the world **beyond the resting picture** of
`map-entity-prefabs.md` §4: how decorative sprites animate and switch on and off from
item and component state every tick, how the active sprite changes with condition,
attachment and containers at runtime, upgrade sprites, sprite sheets (engine propeller),
the colours involved, culling, depth and passes, and what (nothing) this does to lighting
and sound. Written in our own words; no code copied. Facts marked "derived" follow from
reading the code and have not been compared on screen.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `L/` = `Libraries/`. Install paths are
relative to the game folder.

## Sources

- `C/Sprite/DecorativeSprite.cs` (attributes, per-entity state, animated offset/rotation/
  scale, noise vector, per-tick state update with random groups, conditionals and blink)
- `C/Items/Item.cs` (sprite state dictionary, active sprite selection incl. contained
  sprites, sprite state init and update, visible extents, `Draw`, `DrawDecorativeSprites`,
  upgrade sprites, sprite colour and inventory icon colour, `IsVisible`)
- `C/Items/ItemPrefab.cs` (broken, decorative, contained, upgrade override sprites, random
  group building, inventory icon), `S/Items/ItemPrefab.cs` (`UseContainedSpriteColor`,
  `UseContainedInventoryIconColor`)
- `S/Items/Item.cs` (`SpriteColor`, `InventoryIconColor`, `ContainerColor`; callers of the
  active-sprite refresh: container change, construction, condition change, map load),
  `S/Items/Components/Holdable/Holdable.cs` (attach state refreshes the active sprite)
- `S/Map/MapEntity.cs` (`UpdateAll` order, `SpriteDepth` clamp), `C/Map/MapEntity.cs`
  (per-tick sprite state update of visible entities, draw depth tie-breaker)
- `C/Map/Submarine.cs` (entity culling: margin, interval, move threshold)
- `S/Screens/GameScreen.cs` (where `MapEntity.UpdateAll` runs; no other caller besides the
  character editor)
- `C/Map/Structure.cs` (structures use the same decorative state update)
- `C/Items/Components/ItemContainer.cs` (decorative sprites of contained items)
- `C/Items/Components/LightComponent.cs` (light sprite draw), `C/Map/Lights/LightManager.cs`
  (what goes into the light map; highlight map, §17 has its own source list)
- `C/Items/Components/Machines/Engine.cs`, `S/Items/Components/Machines/Engine.cs`
  (propeller sprite sheet, frame index, `CurrentBrokenVolume`)
- `S/Sprite/SpriteSheet.cs`, `C/Sprite/SpriteSheet.cs` (cells, frame count, empty frames,
  frame draw)
- `S/Items/Components/Machines/Vent.cs` (`SmoothedTotalOxygenFlow`)
- `C/Items/Components/Repairable.cs` (fake-broken flag, only as the trigger of a refresh)
- `L/BarotraumaLibs/BarotraumaCore/Extensions/ColorExtensions.cs` (colour × colour)
- Install (read only): every `Item` and `Structure` file of `Content/ContentPackages/Vanilla.xml`
  and `DLC/Home & Harbor/filelist.xml` (survey of §10, after variant merge),
  `Content/Items/OxygenGenerator/oxygengenerator.xml`, `Content/Items/Pump/pump.xml`,
  `Content/Items/Engine/engine.xml`, `Content/Items/Button/button.xml`,
  `Content/Items/Materials/minerals.xml`, `Content/Upgrades/UpgradeModules.xml`,
  `Content/Submarines/Humpback.sub` (saved `SpriteDepth`, `SpriteColor`, `Scale` of vents
  and pumps).

Related specs (this spec relies on them and does not repeat them):
- `map-entity-prefabs.md` §2 (sprite element, folder rule), §4.2 (sprite-type children),
  §4.4–4.7 (instance state, active sprite at load, drawing an item, decorative sprite
  attributes, resting values and geometry), §4.8 (components that draw, light sprites,
  ItemContainer), §5 (depth, tie-breaker, passes).
- `character-rendering.md` §5.8 (decorative sprites on limbs; the **animated value
  formulas** there are normative for items too, §5 below), §6.9 (noise map).
- `conditionals.md` §2, §4, §5, §7 (element format, comparisons, item matching).
- `world-rendering.md` §3.2 (passes), §4.5 (light map: light sprites), §9 (culling).
- `game-loop.md` §3 step 7 (sprite state update in the tick).
- `content-packages.md` §5.3 (variant XML merge: variants inherit decorative sprites).
- `repair.md` (fake broken), `upgrades.md` §10 (which upgrade sprites an item gets),
  `engine-steering.md` §4 (engine force, propeller position), `pumps-vents-oxygen.md` §3–4
  (pump and vent properties read by conditionals), `level-resources.md` (attached resources),
  `inventory-hud.md` §5.2 (inventory icon), `random.md` (unsynced stream),
  `world-audio.md` (machine sounds).

---

## 1. What an item draws

In draw order of submission for one item (`Item.Draw`, game screen; all in the item's one
pass, `map-entity-prefabs.md` §5.3):

| # | Part | Owner | Notes |
|---|---|---|---|
| 1 | active sprite (main, broken, or contained sprite) | §6.1; `map-entity-prefabs.md` §4.6 | skipped when the body is disabled |
| 2 | fade-in broken sprite overlay | §6.1 | same branch as 1 |
| 3 | infected sprites (ballast flora) | `ballast-flora.md` §9.2 | static, non-resizable items with an infector whose flora has broken through |
| 4 | decorative sprites of the prefab | §2–§6.3 | same branch as 1 |
| 5 | upgrade decorative sprites | §6.4 | drawn even when 1 is skipped (quirk) |
| 6 | drawable components, **reverse** component order | `map-entity-prefabs.md` §4.8; engine propeller §6.9 | light sprites, wires, doors, contained items, turret parts, … |

Never drawn in the world: `<InventoryIcon>` (§6.8), `<MinimapIcon>`,
`<UpgradePreviewSprite>`, a component's HUD overlays.

There is **no frame animation of item sprites** in the world except the engine's
`<PropellerSprite>` sheet (§6.9; no vanilla engine has one). Decorative sprites are single
frames that move, rotate, scale and blink. A `<DecorativeSprite>` has no `animationspeed`
attribute (none in vanilla either); "speed" attributes are `offsetanimspeed`,
`rotationspeed` and `scaleanimspeed` (§2.1).

---

## 2. The decorative sprite element on items

### 2.1 Attributes

Sprite attributes (`texture`, `sourcerect`, `sheetindex`, `origin`, `depth`, …) follow
`map-entity-prefabs.md` §2.2; bare texture names get the item file's folder (§2.5 there).
Decorative attributes, all read case-insensitively:

| Attribute | Default | Unit / rule |
|---|---|---|
| `offset` | 0,0 | world px before item scale, Y up |
| `randomoffset` | 0,0 | ± amplitude per axis, × a per-item factor in [−1, 1] |
| `offsetanim` | `None` | `None`, `Sine`, `Noise`, `Circle` (enum, case-insensitive) |
| `offsetanimspeed` | 0 | the offset animates only when > 0; rad/s for `Sine`/`Circle`, noise speed for `Noise` |
| `rotation` | 0 | degrees: base angle (`None`), amplitude (`Sine`, `Noise`) |
| `randomrotation` | 0,0 | degrees, range `[x, y]`, lerped by a per-item factor in [0, 1] |
| `rotationspeed` | 0 | degrees/s (sign = direction: positive turns **clockwise on screen**) |
| `rotationanim` | `None` | `None`, `Sine`, `Noise`; `Circle` behaves as `None` |
| `scale` | 1 | clamped to [0, 10] |
| `randomscale` | 0,0 | range; when not (0,0) it **replaces** `scale` (lerp by a per-item factor) |
| `scaleanim` | `None` | `None`, `Sine`, `Noise` (`Circle` = `None`) |
| `scaleanimspeed` | 0 | animates only when > 0 |
| `scaleanimamount` | 0,0 | relative amplitude per axis |
| `fliphorizontally`, `flipvertically` | false | extra flip effects (XOR with the item's) |
| `color` | 255,255,255,255 | multiplied with the item colour (§6.3) |
| `blinkfrequency` | 0 | blinks per second when > 0 (§4.2 step 5) |
| `randomgroupid` | 0 | random group (§4.2 step 2) |

Attributes found on vanilla decorative sprites that **do nothing**: `spritecolor` (9 uses,
H&H holograms; the decorative colour attribute is `color`), `comparison` (2 uses,
`alienmotionsensor`; decorative conditionals are always combined with And), `canflipx`
(4 uses; only the main `<Sprite>` decides flipping), `premultiplyalpha`, `name`
(`map-entity-prefabs.md` §2.2).

### 2.2 Children

Child element names are compared lower-cased:
- `<Conditional>` and `<IsActiveConditional>` → **active conditionals** (the sprite is drawn
  only when all hold);
- `<AnimationConditional>` → **animation conditionals** (the sprite's animation states
  advance only when all hold);
- every other child is ignored.

Each child becomes one or more comparisons (`conditionals.md` §2: every attribute except
the settings attributes is a comparison). All comparisons of all children of one list are
combined with **And**. An empty child (`<AnimationConditional/>`, H&H
`descendantdeconstructor`) adds nothing.

### 2.3 Loading (prefab)

- Decorative sprites are read only from **direct children** of the item element, in
  document order (after the variant merge of `content-packages.md` §5.3: a variant inherits
  its parent's decorative sprites, conditionals and attributes by position, e.g.
  `descendantvent` replaces only texture and source rect of `vent`'s fan and keeps its
  `rotationspeed="360"`, `depth="0.92"` and its `AnimationConditional`).
- An element **without** a `texture` attribute creates no sprite but adds an empty entry to
  its random group (`randomgroupid` read directly). An element with `texture=""` creates a
  sprite that reports the missing-texture error of `map-entity-prefabs.md` §2.2.
- Groups: every entry (also empty ones) is appended to the list of its group id in document
  order. Group 0 holds the ungrouped sprites.
- Textures are lazy: loaded when the first instance initialises its sprite states (§3).

### 2.4 Structures

Structures use the same element, state and per-tick update (§4), with the conditionals
tested directly against the structure (`conditionals.md` §1: conditionals naming an item
component fail). Their geometry is `map-entity-prefabs.md` §3.6. Vanilla animated or
conditional structure decorations: `descendantcleaningapplicance2` (`rotationspeed 400`),
`aliensculpturejove` (three sprites on `LevelDifficulty gt 50/70/80`),
`opdeco_storageseedshelf` (one random group of six).

---

## 3. Per-item decorative state

Each item keeps, **per decorative sprite** (prefab sprites and the sprites of each added
upgrade, §6.4):

| Field | Initial | Meaning |
|---|---|---|
| offset state, rotation state, scale state | 0 | seconds of animation time (wrapped in place when read, §5) |
| random offset multiplier (x, y) | 2 draws in [−1, 1) | × `randomoffset` |
| random rotation factor | 1 draw in [0, 1) | lerp factor for `randomrotation` |
| random scale factor | 1 draw in [0, 1) | lerp factor for `randomscale` |
| active flag | true | result of §4.2 |

- The four draws come from the **unsynced** stream (`random.md`), in the order offset x,
  offset y, rotation, scale, for each decorative sprite in document order, when the
  item's sprite states are initialised (client only, at item creation; again for every
  instance when the prefab is reloaded; for upgrade sprites when the upgrade is added).
  They differ between clients and runs. Abyssal derives them deterministically from the
  entity id as decided in `map-entity-prefabs.md` §4.7 (unsynced values are free).
- The **blink timer** is not per item: it lives on the prefab's decorative sprite and is
  shared by every entity using that prefab (§4.2 step 5).
- Initialisation then refreshes the active sprite (§6.1) and runs the state update once with
  dt = 0 (§4.3).

---

## 4. Per-tick update (client)

### 4.1 When

- Once per fixed simulation tick, in `MapEntity.UpdateAll` after all items have updated
  (`game-loop.md` §3 step 7), with the tick's dt (1/60 s). Conditionals therefore see the
  component and item state **after** this tick's item updates (vent flow, pump flow,
  voltages, fabricator activity).
- Only for entities in the current **visible set** (§7); all map entities before the first
  culling. Items and structures outside the view keep their states frozen; contained items
  are updated through their container (step 8), never on their own.
- Nothing advances while the game screen is not updated (pause) and **never in the sub
  editor** (it does not run `UpdateAll`); editor test mode is the game screen and animates.
  In the editor, active flags are those of the last dt = 0 update (§4.3).
- Server: none of this exists (client-only visuals).

### 4.2 Steps for one item (`UpdateSpriteStates(dt)`)

1. **Contained-sprite behaviour** (`<ContainedSprite decorativespritebehavior>`):
   - if the item currently uses a contained sprite (§6.6) whose behaviour is
     `HideWhenVisible`: every prefab decorative sprite → inactive; **stop** (steps 2–8 are
     skipped, also upgrade sprites and contained items);
   - else, if it uses no contained sprite: if **any** contained sprite of the prefab with
     behaviour `HideWhenNotVisible` is not the active sprite (always true when it uses none):
     every prefab decorative sprite → inactive; **stop**.
   - (A contained sprite with `HideWhenNotVisible` that is the active one continues.)
2. **Random groups**, for each group id with entries: for entry index `i`, skip empty
   entries; in a group with id > 0, if `i ≠ item ID mod (number of entries in the group,
   empty ones included)` → inactive, continue. (Group iteration order does not matter.)
3. Active := true; if any **active conditional** fails (item matching, `conditionals.md` §7)
   → inactive, continue.
4. (Upgrade sprites are not part of groups; see step 7.)
5. **Blink** (only `blinkfrequency` f > 0): prefab timer := (timer + dt × f) mod 1; if the
   timer > 0.5 → inactive, continue. Because the timer is shared per prefab and advanced
   once for every visible, active instance, n visible instances blink n times as fast
   (quirk; no vanilla item or structure uses `blinkfrequency`).
6. **Animate**: if every animation conditional holds: offset, rotation and scale states += dt.
   A sprite that is inactive, blinked off or not animated keeps its states (it resumes from
   the same phase later).
7. **Upgrade sprites**: for each upgrade of the item, each of its decorative sprites (§6.4):
   active := all its active conditionals hold. Nothing else: no groups, no blink, and its
   states **never advance** (upgrade sprites are frozen at their resting values).
8. **Contained items**: run this whole procedure for each item in the item's inventories
   (recursively).

### 4.3 Immediate refresh (dt = 0)

Step 1–8 with dt = 0 also run: at sprite-state initialisation (§3), when the active sprite
becomes a contained sprite (§6.6), and when an upgrade with decorative sprites is added.
They update active flags without animating.

Load-time consequence (derived): sprite states are initialised in the item **constructor**,
after the components exist but **before** `Item.Load` applies the `.sub` values (component
attributes such as `Controller State`, the condition, flips). Loading ends with an
active-sprite refresh, which does not re-run the state update unless a contained sprite
becomes active. So right after loading, the active flags reflect the **prefab defaults**
(full condition, default component values, zero voltage and flow), except for items that
got a contained sprite during loading (refreshed with the state at that moment). In the
game the first tick (§4.1) corrects them; in the **sub editor**, which never runs the
update, they stay at the prefab defaults (e.g. a curtain saved with `State="true"` shows the
`State ne true` sprite). This refines `map-entity-prefabs.md` §4.7 ("evaluate with the loaded
state"), which describes the editor picture (UNVERIFIED §15 item 6).

### 4.4 Properties used by vanilla conditionals

All are read through `conditionals.md` §4.2/§7; component comparisons name the component's
**element name** exactly (`targetitemcomponent`):

| Property | Target | Used by |
|---|---|---|
| `SmoothedTotalOxygenFlow` | `Vent` | vent fans (`pumps-vents-oxygen.md` §4.3 step 6) |
| `Voltage`, `CurrFlow` | `Pump` | pump impeller |
| `Voltage` | `OxygenGenerator`, `Fabricator`, `Deconstructor`, `LightComponent`, `Powered` | generator bubbles, fabricator/deconstructor gears, artifact case, H&H planter |
| `IsActive` | `Fabricator`, `Deconstructor`, `MotionSensor`, `Powered` | gears, alien sensor, speakers |
| `PowerConsumption` | `Powered` | speakers |
| `CurrentBrokenVolume` | `Engine` | broken engine shake (`engine-steering.md`; > 0 only at condition ≤ 10 %) |
| `Charge`, `OutputDisabled` | `PowerContainer` | ethanol generator |
| `State` | `Controller` | lever, curtains |
| `CanBePicked` | `Controller` | valve wheel (false for 0.5 s after each use) |
| `MotionDetected` | `MotionSensor` | alien motion sensor |
| `Attached` | `Holdable` | plants (medical materials) |
| `HasLivingPlant` | `Planter` | hydroponic planter |
| `InCriticalCondition` | `SingularityReactor` | H&H reactor |
| `Condition`, `ConditionPercentage` | item | most machines, Alita, cyber thalamus |
| `condition`, `HasTag` with `targetcontaineditem` | contained items | chaingun/coilgun loaders (ammo belt) |

---

## 5. Animated values

The formulas of `character-rendering.md` §5.8 ("Animated values": offset `Sine`/`Circle`/
`Noise`, rotation `Sine`/`Noise`/continuous, scale `Sine`/`Noise`, the noise vector with the
speed × 0.1 factor and its wrap, the IEEE `mod ∞` cases, the random parts) are **normative
for items**, with these differences:

- the **scale state advances** on items (on limbs it stays 0), so `scaleanim="Sine"` pulses:
  `s · (1 + amount · sin(v·t))`;
- blink and random groups apply (§4.2); on limbs they do not;
- each read wraps the state in place (`t ← t mod period`), so the stored state stays
  bounded except for the continuous rotation (`rotationanim` `None`/`Circle`), whose state
  grows without bound as a 32-bit float advanced by dt every animated tick. Abyssal keeps it
  as an f32 accumulated the same way (exact parity; visible precision loss only after days
  of animated time).

Summary used in the examples (ρ, ω = `rotation`, `rotationspeed` in radians; `P` = noise
map of `character-rendering.md` §6.9; r = random rotation part):

| Mode | Value |
|---|---|
| rotation `None` | ρ + ω·t + r |
| rotation `Sine` | ρ · sin(ω·t) + r |
| rotation `Noise` | ρ · (P(\|ω\|t, \|ω\|t) − 0.5) + r, t wrapped to [0, 1/\|ω\|) |
| offset `Sine` (v > 0) | offset · sin(v·t) |
| offset `Circle` (v > 0) | offset ⊙ (cos v·t, sin v·t) |
| offset `Noise` (v > 0) | offset ⊙ (P(u,u) − 0.5, P(u+½,u+½) − 0.5), u = 0.1·v·t, t wrapped to [0, 10/v) |
| scale `Sine` (v > 0) | s · (1 + amount · sin(v·t)) |

---

## 6. Drawing

### 6.1 Active sprite at runtime and broken sprites

The selection rules are `map-entity-prefabs.md` §4.5 (contained sprite when attached or
contained; else the first non-fade-in broken sprite whose `maxcondition` ≥ the display
condition; display condition 0 while **fake broken**, `repair.md`). They are re-run:
- when the item's container changes (put in / taken out),
- when a `Holdable`'s attached state changes and when an item is loaded or spawned,
- on **every condition change** (condition setter, incl. repairs and network updates),
- when the fake-broken flag flips (psychosis hallucination, client),
- at sprite-state initialisation.

At draw time (each frame), when the display condition is below the item's max condition,
the broken list is walked again (fade-in alpha, draw-time replacement and broken `offset`,
quirks as in `map-entity-prefabs.md` §4.5). The replacement **is stored** as the item's
active sprite (it persists until the next refresh). The broken sprite does not change the
item's depth when the item has a `SpriteDepth` override (vanilla subs save one for almost
every item; Humpback: 907 of its items), but the **relative depths** of fade-in and
decorative sprites are taken against the new active sprite's depth (§6.3, example §12.5).

### 6.2 Main sprite

`map-entity-prefabs.md` §4.6, unchanged at runtime, with: position = the item's draw
position (submarine draw position + rect centre, interpolated with the sub) plus the
level-collapse offset (hook, end-of-campaign effect); body items use the interpolated body
draw position and draw rotation (`physics-body-net.md`).

Colour C(x) for the main sprite: `overrideColor` (highlight passes) if given; else blue in
the editor if the item is in the selection; else the item colour (§6.7) with highlight
(editor: orange × max(alpha/255, 0.1) while highlighted; game: lerp to the item's highlight
colour by (sin(3·time) + 1)/2 when one is set by an event); then × 0.15 in transparent
wiring mode (editor) and × 0.5 if hidden (editor).

### 6.3 Decorative sprites

Drawn for each prefab decorative sprite in **document order** whose active flag is set,
right after the main sprite, from three call sites:

| Call site | Position | `flipX`, `flipY` | rotation passed `R` | depth `D` |
|---|---|---|---|---|
| static item (no body or static body), not resizable | item draw position | item flipped X/Y | −(item rotation) | item draw depth |
| static item, resizable | item draw position | as above | 0 | item draw depth (tiled form) |
| dynamic body, enabled (held, lying loose) | body draw position | body direction < 0, false | body **current** rotation (not interpolated) | item draw depth (held items: hand depth) |
| contained item (`ItemContainer`) | slot position (`map-entity-prefabs.md` §4.8) | root body facing left or container flipped X; container flipped Y | contained item's body draw rotation, 0 without body | contained depth |

Per sprite (non-resizable), with the item scale `k`:
- offset := animated offset (§5) + random offset, rotated by `R` (or by −`R` when exactly
  one of `flipX`, `flipY` is set) if |`R`| > 0.01, then × `k`;
- on each flipped axis, **if the prefab's main sprite can flip on it**: negate that offset
  component, mirror the origin (`origin → source size − origin`) and add the flip effect;
- draw at position + offset with rotation = −`R` + animated rotation, scale = animated
  scale (vector) × `k`, effects = the mirror flips XOR the decorative flips, depth
  `D + (decorative depth − active sprite depth)` (not clamped).
- Mirroring does **not** reverse the rotation direction: a flipped pump's impeller still
  turns counter-clockwise (derived).
- Resizable items: tiled over the item rect moved by the offset, texture scale `k`, no
  rotation, depth min(`D` + decorative − active, 0.999); only when the item colour's alpha
  > 0.

Colour: `C'(decorative color) ⊗ C'(item SpriteColor)` where `C'` is the main sprite's colour
rule of §6.2 **without** the wiring-mode and hidden multipliers (editor quirk: hidden items
draw their decorative sprites at full alpha), and `⊗` is per-channel `a·b/255` truncated to
a byte (alpha included). With `usecontainedspritecolor` and a non-empty inventory, both
factors become the first contained item's `ContainerColor`, so the decorative `color` is
lost (no vanilla prefab uses it). A highlight or override colour replaces both factors.

The visible-extents cache (§7) reads the scale state; that read also wraps the state
(harmless).

### 6.4 Upgrade decorative sprites

Which sprites: `upgrades.md` §10 (`<UpgradeOverride identifier>` list of the item prefab,
else the module's own list; texture paths get no folder). No vanilla module or item defines
any. Drawing differs from §6.3 (quirks, reproduce):
- drawn after the prefab's decorative sprites for every upgrade in the item's upgrade order,
  whenever the item has an active sprite, **even when the body is disabled** (the main and
  decorative sprites are skipped then);
- position = item draw position + offset; offset rotated by −(item rotation), × scale,
  negated on flipped axes (if the sprite can flip), origin **not** mirrored;
- rotation = the animated rotation only (the item's rotation is not applied);
- colour = the main sprite colour of §6.2 (the decorative `color` is ignored);
- effects = the active sprite's effects (instance flips applied) XOR the decorative flips;
- depth `D + (upgrade sprite depth − active sprite depth)`;
- states never advance (§4.2 step 7): offsets, rotations and scales are their resting
  values (`map-entity-prefabs.md` §4.7).

### 6.5 Submission order and ties

Inside one item: main, fade-in, infected, decorative (document order), upgrade sprites,
components (reverse order). The original sorts each batch back to front with an unstable
sort, so sprites with equal depth have no defined order (e.g. the twelve rings of
`joviansystemhologram` all at 0.45). Abyssal sorts stably by (depth descending, submission
order) as `map-entity-prefabs.md` §5.7 already requires.

### 6.6 Contained sprites at runtime

`<ContainedSprite>` (`map-entity-prefabs.md` §4.2, §4.5) replaces the main sprite while the
item is **attached** (`usewhenattached`, first match) or **inside a matching container**
(first match by container identifier or tag). The decision is refreshed on the triggers of
§6.1; when a contained sprite becomes active the sprite states are updated once with dt = 0.
Its `decorativespritebehavior` gates all prefab decorative sprites (§4.2 step 1).

Vanilla: 68 contained sprites in 8 files.
- 39 with `usewhenattached="true" decorativespritebehavior="HideWhenNotVisible"`: minerals
  (`minerals.xml`), plants (`medmaterials.xml`) and alien materials (`materials.xml`). While
  attached to the level they show the rock base plus their random crystal/plant clusters;
  once detached the clusters disappear and the plain item sprite is used.
- Diving suits, PUCS, boarding pod, … : different sprites in vertical/horizontal lockers,
  behind windows, in crate shelves, in depth charge launchers (`allowedcontainertags`),
  `None` behaviour.

### 6.7 Colours

| Property | Default | Saved | Used for |
|---|---|---|---|
| `SpriteColor` | white | yes | main, decorative (× decorative `color`), fade-in, light-sprite-less parts, contained drawing, the world-sprite inventory icon |
| `InventoryIconColor` | white | yes | the `<InventoryIcon>` in inventories (`inventory-hud.md` §5.2) |
| `ContainerColor` | white | yes | colour this item gives its **container** when the container's prefab has `usecontainedspritecolor` (world) or `usecontainedinventoryiconcolor` (icon); first contained item wins |

Prefab attributes set the defaults (`map-entity-prefabs.md` §4.4: prefab properties first,
then `.sub`). Vanilla: `spritecolor` on 180 item prefabs (wires, hardened tools, anomalies,
…), `inventoryiconcolor` on 30 (wires, hardened tools, depleted fuel), `containercolor` on 1
(`nitroglycerin`, white), `usecontainedspritecolor` / `usecontainedinventoryiconcolor` on
none. Saved subs carry instance colours (e.g. Humpback vents `SpriteColor="220,220,220,255"`).

### 6.8 Inventory icon versus world sprite

The world always draws the active sprite (§6.1). Inventories draw the item's override
inventory sprite, else the prefab's `<InventoryIcon>`, else **the active sprite** — so an
item without an icon shows its broken or contained sprite in a slot — with the colour rule
of `inventory-hud.md` §5.2. Decorative sprites are never drawn in inventory slots.

### 6.9 Sprite sheets and the engine propeller

`SpriteSheet` element (any sprite element read as a sheet): sprite attributes plus
`columns` (≥ 1, default 1), `rows` (≥ 1, default 1), `emptyframes` (0), `origin` (default
0.5,0.5, relative to **one cell**). Cell size = (source width ÷ columns, source height ÷
rows) with **integer division**; frame `i` is cell (column `i mod columns`, row
`i div columns`), row-major; frame count = cells − `emptyframes`. A frame index outside
the cell range is clamped to [0, cells − 1].

Users: engine `<PropellerSprite>` (below), particle sprites (`particles.md`), the electrical
discharger's electricity (`misc-item-components.md`), HUD overlays (`character-hud.md`),
affliction overlays — only the first is an item world sprite.

**Engine propeller** (`<PropellerSprite>` inside `<Engine>`, plus `animspeed`, default 1;
texture path without folder; no vanilla engine has one — hook for mods):
- frame index (float, starts 0): in the engine's update (`engine-steering.md` §4.1 step 2,
  only while the engine updates, i.e. not broken), index += force ÷ 100 × `animspeed` × dt;
  then if index < 0: index := frames − (|index| mod frames), else index := index mod frames
  (the negative branch can yield exactly `frames`, which the clamp turns into the last
  cell);
- drawn as a drawable component (§1 #6): frame ⌊index⌋ at item draw position + the
  propeller position rotated as in `engine-steering.md` §4.5 × item scale; colour white (or
  the override colour), rotation 0, scale **1** (item scale and rotation ignored), no flip
  effects, depth = the sheet's own `depth` (default 0.001: in front of everything in the
  item's pass; not relative to the item depth). At full forward force the propeller runs
  at `animspeed` frames per second; reversing runs it backwards.

---

### 6.10 Held and worn holdables

An item whose body is enabled and whose `Holdable` has a picker (held in a hand, or worn by
the holdable in a head/clothes slot, `holdable.md` §5.3) is drawn through the body path of
§6.2 with these rules (derived):

1. **Skipped** when any `Wearable` component of the item is active: the item is also worn,
   so only its wearable sprites show (vanilla: `flashlighteyes`, `clownexosuit`). Drawn only
   in the below-water pass, unless the item is forced over water.
2. **Depth**: item in the character's first `RightHand` slot or first `LeftHand` slot → the
   arm rule of `character-rendering.md` §4.4. Otherwise (worn by the holdable in a `Head`,
   `Headset`, `HealthInterface` or clothes slot) → the item's ordinary draw depth (sprite
   depth + drop depth offset + texture/ID tie-break, `map-entity-prefabs.md` §4.6), sorted
   with the character's limbs in the shared back-to-front batch (`character-rendering.md`
   §3). Example: a flashlight on the head has depth ≈ 0.55, behind every vanilla human limb
   (0.01–0.16 plus the character's depth offset), so it shows only where it sticks out
   from behind the head.
3. **Position** = the body's draw position, i.e. the interpolation between the transform
   stored at the start of the tick (`game-loop.md` §2 step 12) and the current one, plus
   the network correction offset (`physics-body-net.md` §2):
   - **in a hand**: the post-physics placement (`holdable.md` §6.2) moves the item
     **without** resetting its previous transform, so the item glides between ticks exactly
     like the limbs that hold it (the grip stays on the hand);
   - **worn** (§5.3): the item update sets the transform **with** the previous transform
     reset, before the physics step, so it is drawn at that pose for the whole tick (no
     interpolation) while the head is drawn interpolated: it lags the head by up to one
     tick of motion;
   - equip (`holdable.md` §4: draw transform refreshed without interpolation), drops and
     wall attach/detach also snap without gliding.
4. **Rotation** of the main sprite = the body's **draw rotation** (interpolated like the
   position, `physics-body-net.md` §2), negated for the Y-down screen. Decorative sprites use
   the body's **current** rotation (§6.3 table); the alpha-blended light sprite uses the
   light's rotation (`light-component.md` §9.4).
5. **Mirroring**: flipped horizontally iff the body faces left (`Dir` = −1) at draw time;
   the item's own flip effects are not combined into the body draw. A held item is mirrored
   inside the holder's flip (`animation.md` §15 step 3), in the same tick as the limbs; its
   position then glides from the pre-flip pose to the mirrored one over that tick
   (interpolated), while the flipped limbs are re-placed by teleporting (`animation.md` §15
   step 4). A worn holdable flips in its own next update (`holdable.md` §5.1 step 7), one
   tick after the character.
6. Drawable components (light sprites, §9.4 of `light-component.md`) are drawn after the
   sprite with the same depth rule.

Abyssal needs, per held item, the previous and current placed transforms (or the body's
previous and current transform) in the render snapshot; per worn holdable only the current
one.

## 7. Culling and visible extents

- The visible set is rebuilt (game screen draw) when any edge of the view inflated by
  **50 px** moved ≥ **50 px** since the last rebuild, or **0.25 s** passed. Entities of subs
  whose borders miss the view, and subs below the level's maximum entity depth, are left out.
- An item is not visible if it is inside a container, or has no drawable components and a
  disabled body, or is in the inventory of an invisible character; wires use their node
  extents.
- Otherwise its extents (cached until its rect changes) are the half-size of its rotated
  rect's bounding box, grown by each drawable component's draw size and by each prefab
  decorative sprite's size × its animated scale at caching time × item scale around its
  origin (active or not) — the
  decorative **offset is not included**, so a far-offset decorative sprite (e.g.
  `randomoffset 80` planter plants) can vanish at the screen edge while still in view
  (reproduce).
- Only visible items update their sprite states (§4.1), so animations off screen freeze.

---

## 8. Passes, depth, lighting

- An item draws all its parts (§1) in its one pass (`map-entity-prefabs.md` §5.3: back pass
  "below water" when `SpriteDepth` > 0.5 or it is in a character inventory, else front
  pass). Relative depths only order parts inside that pass' batch.
- Depths summary: `map-entity-prefabs.md` §5.6, plus: upgrade sprite `D + (u − a)`;
  propeller sheet its own depth; contained items' decorative sprites relative to the
  contained depth.
- `SpriteDepth` from a `.sub` is clamped to 0.9 for items, while relative offsets use the
  prefab depths: the vent saved at 0.9 draws its fan at 0.9 + 0.01 (prefab 0.92 − 0.91).
- **Lighting**: decorative, broken, contained, upgrade and propeller sprites are ordinary
  sprites of the scene passes. They are multiplied by the light map like everything else
  and are **not** drawn into the light map, the limb light map or the LOS/occluder targets;
  they cast no shadows. The only item sprites that light anything are **light sprites** of
  `LightComponent`s (glow overlays such as the engine and valve lamps), which are a
  different element (`map-entity-prefabs.md` §4.8, `world-rendering.md` §4.5).
- Highlight map: a focused or highlighted item is drawn a second time into the highlight
  map, which is added to the light map (§17); that is the only way item sprites reach the
  light map.

---

## 9. Sounds

None. Decorative, broken, contained, upgrade and sprite-sheet sprites read no sound
elements and play nothing. The sounds that accompany the same machine states come from the
components and are specified with them: vent loop (`SmoothedTotalOxygenFlow` volume),
pump and generator loops (`CurrFlow`), engine loops (`CurrentVolume`,
`CurrentBrokenVolume`), fabricator and deconstructor loops, speaker music
(`world-audio.md` §2.6, `pumps-vents-oxygen.md`, `engine-steering.md`, `fabricators.md`);
the valve's open/close sounds are its `Controller` status effects. So "sound comes with the
feature" adds nothing here.

---

## 10. Survey of vanilla data (Vanilla + Home & Harbor, after variant merge)

168 item prefabs have `<DecorativeSprite>` children (Characters excluded; structures in
§2.4); 104 of them have at least one animated, random or conditional one (table below),
64 only static ones. 635 decorative sprite elements on items/structures in the files
(before variant merge). Attribute use on items and
structures: `offset` 466, `randomrotation` 241, `randomgroupid` 218, `randomoffset` 208,
`randomscale` 208, `scale` 108, `rotation` 71, `rotationspeed` 63, `offsetanim` 54,
`scaleanim` 12, `rotationanim` 5, `fliphorizontally` 4, `color` 1; `blinkfrequency` 0.

Animated or state-driven item decorations (variants listed with their parent):

| Items | What moves / switches | Driven by |
|---|---|---|
| `vent`, `loosevent`, `ventwrecked`, H&H `descendantvent`, `descendantloosevent` | fan, `rotationspeed 360` (1 turn/s clockwise), depth 0.92 behind the grille (0.91; H&H 0.9) | animates while `Vent.SmoothedTotalOxygenFlow` > 10 |
| `pump`, `descendantpump` | impeller at offset (−130, 70), `rotationspeed −360`; static cover at 0.78 | shown while `Condition` > 0; turns while `Pump.Voltage` > 0.3 and `CurrFlow` > 0 |
| `oxygenerator`, `shuttleoxygenerator` (+ wrecked, H&H descendant) | six bubbles/indicators, offset `Sine` speed 0.5 | animate while `OxygenGenerator.Voltage` > 0.5 |
| `engine`, `largeengine`, `shuttleengine` (+ wrecked, H&H descendant) | a copy of the engine sprite shaking: offset (5,5), `Noise` speed 5, depth 0.79 | shown while `Engine.CurrentBrokenVolume` > 0.1 (condition ≤ 10 % with thrust set) |
| `fabricator`, `descendantfabricator`, `fabricatorwrecked` | two gears, ±715/400 °/s | shown while `Condition` > 0; turn while `Fabricator.Voltage` > 0.5 and `IsActive` |
| `deconstructor` (+ wrecked; H&H 8 gears at ±300 °/s) | six gears ±715…720 °/s | as fabricator with `Deconstructor` |
| `biofuelprocessor` (H&H) | shake, `Noise` 5 | `Fabricator` voltage/active; `Condition` > 0 |
| `ethanolpowergenerator` | shake, `Noise` 5 | shown while `PowerContainer.Charge` > 1, `OutputDisabled` false, `Condition` > 0 |
| `valve` | wheel, −360 °/s | turns while `Controller.CanBePicked` is false (0.5 s after each use: half a turn) |
| `lever`, `descendantlever` | handle in the "on" position | shown while `Controller.State` |
| `opdeco_medcurtain`, `opdeco_medcurtain2`, `descendantscurtain1` | open/closed curtain pair | `Controller.State` eq / ne true |
| `artifacttransportcase` | two rings ±500 °/s | turn while `LightComponent.Voltage` > 0.1 |
| `alienmotionsensor` | ring 180 °/s; floating part, `Noise` 0.05 | shown while `Condition` > 0; animate while `MotionSensor.MotionDetected` (ring) and `IsActive` |
| `bigspeaker`, `mediumspeaker`, `smallspeaker`, H&H `hugeclownspeaker` | speaker cones pulsing, `scaleanim Sine` 20–52 rad/s, amount 0.01–0.02 | animate while `Powered.IsActive` and `PowerConsumption` > 0 (the variants inherit the conditionals by position) |
| `hydroponicplanter` (H&H) | lamp off / lamp on | `Powered.Voltage` < 0.5 / ≥ 0.5 with `Planter.HasLivingPlant` |
| `singularityreactor` (H&H) | intact, critical glow, broken | `Condition` > 0, `SingularityReactor.InCriticalCondition`, `Condition` ≤ 0 |
| `alita`, `alita_primaryinstance` (H&H) | rotor 100 °/s; parts `Sine` 0.5 | `conditionpercentage` > 0 (rotor animates; parts shown) / ≤ 0 (wreck parts shown) |
| `thalamusbrain_cyber` (H&H) | pulse, `scaleanim Sine` 2 | shown while `Condition` > 0 |
| `chaingunloader`, `coilgunloader` (+ wrecked) | ammo belt | shown while a contained item has condition > 0 (coilgun: and no `noammobelt` tag) |
| 28 minerals, 5 plants (`minerals.xml`, `medmaterials.xml`) | 7 cluster sprites: groups 1–3 of two (one chosen by ID) + one ungrouped; random rotation ±20°, offset ±30, scale 0.8–1.5 | only while attached (contained sprite `HideWhenNotVisible`; plants also `Holdable.Attached`) |
| `op_gardenplanter2`, `op_gardenplanter3` | plants: three groups of two; random rotation, offset, scale | static, group by ID |
| `aliensampledisplay` | one of four samples (group 1), `Noise` drift and rotation | always |
| `anomaly`, `anomalysmall`, `anomalyprojectile` | two rings ±300/350 °/s | always |
| `joviansystemhologram`, H&H `descendantshologram9` | rings 10–65 °/s, `Circle` orbits 0.25–0.5 | always |
| `artifactholder` | five floating parts, `Sine` 0.6–2.12 | always |
| H&H `descendantshologram1…8` | hologram bob, `Sine` 1–4 | always |
| `op_humantank` | bobbing body, `Sine` 2 | always |
| `op_researchcontainmenttank3` | drifting specimen, `Noise` | always |
| `op_washingmachine` | drum −715 °/s | always (no conditional) |

The other 64 prefabs (doors' frames, lockers, loaders, labels, outpost decor, H&H doors)
use only static, unconditional decorative sprites.

---

## 11. Constants

| Constant | Value | Where |
|---|---|---|
| Sprite state tick | fixed dt (1/60 s) | §4.1 |
| Noise speed factor | 0.1 | §5 (`character-rendering.md` §5.8) |
| Decorative `scale` clamp | [0, 10] | §2.1 |
| Blink "off" half | timer > 0.5 | §4.2 |
| Offset rotation threshold | \|R\| > 0.01 rad | §6.3 |
| Fade-in broken depth bias | −0.000001, clamp [0, 0.999] | `map-entity-prefabs.md` §5.6 |
| Resizable decorative depth cap | 0.999 | §6.3 |
| Item `SpriteDepth` override cap | 0.9 | §8 |
| Light sprite depth | item depth − 0.0001 | `map-entity-prefabs.md` §4.8 |
| Cull margin / move threshold / interval | 50 px / 50 px / 0.25 s | §7 |
| Propeller frame speed | force ÷ 100 × `animspeed` frames/s | §6.9 |
| Vent fan threshold (data) | `SmoothedTotalOxygenFlow` > 10 | §10 |

---

## 12. Worked examples

### 12.1 Vent fan at full flow (Humpback vent ID 542)

Data: prefab `vent`, `scale 0.5`; main sprite 143×143 at depth 0.91; fan sprite
`sourcerect 852,180,121,121`, origin (60.5, 60.5) px, depth 0.92, `rotationspeed 360`, rotation
anim `None`. Instance: rect 71×71, `Scale 0.5`, `SpriteDepth 0.9`, `SpriteColor 220,220,220,255`,
rotation 0, not flipped.

- The generator feeds the vent every powered tick (`pumps-vents-oxygen.md` §5.3), so its
  total flow is e.g. F = 500 > 0 and the smoothed flow = 500 > 10: the animation
  conditional holds every tick, the rotation state grows by 1/60 s per tick.
- Angle after n animated ticks: ω·t = 2π·n/60 rad = 6° per tick, one full turn per second,
  clockwise on screen (positive rotation).
- Draw: at the rect centre, origin (60.5, 60.5), scale 0.5 (60.5 px on screen at zoom 1),
  colour (255·220/255, …) = (220, 220, 220, 255), depth 0.9 + ties + (0.92 − 0.91) =
  ≈ 0.91, i.e. behind the grille at ≈ 0.90; both in the back pass.

### 12.2 Vent when the generator loses power

- The generator stops writing; the vent's oxygen flow decays by 1000/s. While the total
  flow > 0, the smoothed flow equals it; the fan keeps turning while it is > 10.
- From F = 500: the flow drops 16.67 per tick, falls to ≤ 10 after 30 ticks (0.5 s); from
  then on the animation conditional fails and the fan **stops at its current angle** (state
  kept; it resumes from there when flow returns). The smoothed value holds ≤ 10 for 1 s and
  then decays; the loop sound fades with it (`world-audio.md`).
- A vent that was never fed (no generator, or an unpowered sub at load): smoothed 0, the fan
  rests at angle 0 (rotation `None`: ρ + ω·0 = 0).
- Derived edge case: a vent that becomes submerged, inactive (signal) or broken stops
  updating **before** its smoothing step, so the smoothed flow keeps its last value; if that
  was > 10 the fan keeps spinning (and the vent loop keeps its volume) until the vent
  updates again (UNVERIFIED §15).

### 12.3 Pump impeller

`pump` in Humpback: `Scale 0.5`, `SpriteDepth 0.82`. Impeller: offset (−130, 70) → (−65, 35)
world px from the centre (left, up), 43×43, depth 0.79, −360 °/s; cover: same offset, depth
0.78, unconditional.
- Running (voltage 1, `CurrFlow` > 0): impeller turns counter-clockwise 6° per tick. Depths
  0.82 + (0.79 − 0.8) = 0.81 (impeller) and 0.80 (cover, in front); main sprite 0.82 behind.
- Unpowered or flow 0: frozen. Condition 0: the impeller is hidden (`Condition gt 0.0`), the
  cover stays, the main sprite is the broken one (§12.5).
- Flipped horizontally: offset (65, 35), origin mirrored, flip effect; it still turns
  counter-clockwise.

### 12.4 Engine: shake, glow and a propeller

Vanilla `engine` (`scale 0.5`, main 659×317 at depth 0.8).
- Running engine: no decorative sprite moves; the "running" look is the light sprite of the
  first `LightComponent` (active while `Engine.CurrentVolume` > 0.01), drawn at item depth −
  0.0001 with alpha 0.8 (`map-entity-prefabs.md` §4.8).
- Badly damaged: at condition 5 % with target force 60, `CurrentBrokenVolume` = 0.6 × (1 −
  5/10) = 0.3 > 0.1, so the shaking copy is active: offset (5, 5) ⊙ (P(u,u) − 0.5,
  P(u+½,u+½) − 0.5) with u = 0.5·t (t wrapped to [0, 2) s), × 0.5 → at most ±1.25 px; depth
  `D` + (0.79 − 0.8) (in front of the main sprite). The fade-in broken sprite (max 80) is on
  top with alpha 1 − 5/80 = 0.9375 (`map-entity-prefabs.md` §4.5: list order [0, 80]).
- At condition 0 the active sprite becomes the broken sprite (depth 0.78): the shaking copy
  is now at `D` + (0.79 − 0.78) = `D` + 0.01, **behind** the broken sprite (derived,
  UNVERIFIED §15). Since the engine no longer updates, its target force stays and the copy
  keeps shaking as long as the target force is non-zero.
- Mod propeller (hook): `<PropellerSprite texture=… sourcerect="0,0,512,128" columns="4"
  rows="1" animspeed="20"/>`: cells 128×128; at force 100 the index advances 20 frames/s
  (one cycle of 4 frames every 0.2 s); at force −50 it runs backwards at 10 frames/s; drawn
  at the rotated propeller position, unscaled and unrotated, at the sheet's own depth.

### 12.5 A broken item's sprite (pump)

Broken list (insertion quirk): `[maxcondition 0, maxcondition 80 fade-in]`.
- Condition 100: nothing broken; main sprite.
- Condition 50 (< max 100): draw-time walk: entry 0 (50 ≤ 0? no), entry 1 fade-in with m0 = 0:
  alpha 1 − 50/80 = 0.375 → the damaged overlay at depth `D` + (0.8 − 0.8 − 0.000001) over
  the main sprite, colour = item colour × 0.375 (alpha included).
- Condition 0: entry 0 matches (0 ≤ 0): the broken sprite replaces the main sprite, its
  offset (0) is the draw offset, the walk stops (no fade-in). The impeller is hidden; the
  cover stays.

### 12.6 Mineral cluster

`titanite` with runtime ID 1234, attached to a level wall: contained sprite
(`usewhenattached`, `HideWhenNotVisible`) is active, so step 1 passes. Groups 1, 2, 3 have
two entries each: index 1234 mod 2 = 0 → the first sprite of each group; the ungrouped
sprite is always on. Each shown sprite gets its own random rotation in [−20°, 20°], offset
in ±(30, 30) (group 3: ±(30, 10)) and scale in [0.8, 1.5]. Picked up: the active sprite is
the main sprite, the `HideWhenNotVisible` contained sprite is not active → all clusters
hidden.

---

## 13. Edge cases and errors

- Decorative sprite without `texture` attribute: no sprite, counts in its group; with an
  empty `texture`: missing-texture console error (fails a mod package,
  `content-packages.md` §6.3) and draws nothing.
- Unknown `offsetanim`/`rotationanim`/`scaleanim` value: enum parse failure → the
  property keeps its default `None` and a console error is logged by the serializer
  (`xml-reading.md`) — this fails a mod package as any console error does.
- Conditionals with unknown properties evaluate as `conditionals.md` §4.2 (NE: false unless
  `ne`), so a misspelt property hides an `IsActiveConditional` sprite permanently.
- `rotationspeed` 0 with `rotationanim="Sine"`: only the random part (§5); with `Noise`: ρ ·
  (P(0,0) − 0.5) + r.
- An item whose prefab has decorative sprites but no visible view (dedicated server) has no
  states at all.
- Upgrade sprites shared by two upgrades of one item (same override list twice): the second
  addition would collide in the state table (exception in the original); not reachable with
  vanilla data; Abyssal keeps one state per (upgrade, sprite).

---

## 14. Test plan

Unit tests (hand-written fixtures, no install):
1. Parse: attribute defaults and clamps; `texture` absent vs empty; group lists with empty
   entries; children routing (`Conditional`/`IsActiveConditional`/`AnimationConditional`,
   case-insensitive, others ignored); `spritecolor`/`comparison` ignored.
2. Variant merge keeps the parent's `rotationspeed` and conditional (a `descendantvent`-like
   fixture).
3. State update: group pick by `ID mod len` with empty entries; inactive → no advance;
   animation conditional false → no advance but drawn; blink with a shared prefab timer and
   two instances (doubles the rate); `HideWhenVisible` / `HideWhenNotVisible`; upgrade
   sprites never advance; contained items recurse; dt = 0 refresh.
4. Formulas: each animation mode against hand-computed values (reuse limb tests), scale
   state advancing on items, `mod ∞` cases, f32 accumulation of the continuous rotation.
5. Broken selection and fade alpha: the pump and engine lists (§12.4–12.5), fake broken.
6. Colours: `⊗` truncation (220 example), `usecontainedspritecolor` replacing the decorative
   colour, hidden-in-editor multiplier not applied to decorative sprites.
7. Propeller sheet: cells with integer division, wrap of negative indices, clamp.

Draw-list tests (no GPU): vent at tick n (angle 6n°, depth ordering fan behind grille),
pump flipped (offset mirrored, rotation sign kept), engine at condition 5 % and 0 (depth
swap), mineral attached/detached, upgrade sprite drawn with a disabled body, culling
extents ignoring decorative offsets.

Ignored tests with the install (`ABYSSAL_GAME_DIR`): load all 168 item prefabs, compare the
merged decorative lists and conditionals with §10; evaluate every vanilla conditional of
§4.4 against a loaded Humpback without errors.

Screenshot checks (parity, against the original game):
- S1 Sub editor, Humpback, resting: fans at angle 0, pump impellers, lever handles, curtains
  by **prefab defaults** (§4.3; static; must match pixel-for-pixel apart from random groups).
- S2 Editor test mode, generator on: two captures 15 ticks apart → every vent fan rotated
  by 90° clockwise; pump impellers counter-clockwise; generator indicators moved.
- S3 Generator switched off: after 0.5 s (F ≈ 500) fans stop and stay at their angle.
- S4 Pump at condition 50 and 0; engine at condition 5 % with thrust and at 0.
- S5 Outpost: speakers pulsing; jovian hologram; washing machine drum.
- S6 Held/worn holdables (§6.10): character holding a flashlight idle, facing right and
  left; flashlight on the head; `flashlighteyes` worn (no holdable sprite drawn).
- Unit tests for §6.10: draw position of a hand-held item = lerp(previous, current, α) of
  the placed transform; of a head-worn item = current (previous reset); rotation
  interpolated with the shortest-angle rule; mirror = body facing; skip when a wearable of
  the item is active; depth by slot (arm rule vs item depth).
- Random-dependent sprites (groups, random offsets/rotations/scales, noise) are masked in
  parity diffs.

---

## 15. UNVERIFIED (running game only)

1. Vent fan keeps spinning while the vent is submerged, switched inactive or broken after
   running (§12.2). Check: run a generator, flood the vent's room or send `set_active 0`
   to the vent, watch the fan and listen to the loop.
2. Rotation direction on screen: `vent` clockwise, `pump` counter-clockwise, also on a
   horizontally flipped pump (§12.3). Check visually in test mode.
3. Engine shaking copy drawn behind the broken sprite at condition 0 (§12.4). Check: set an
   engine's condition to 0 with thrust set (console `setcondition`/debug) and compare with
   condition 5 %.
4. Blink rate scaling with the number of visible instances (§4.2 step 5). Check with a test
   mod item with `blinkfrequency="1"` placed once and four times.
5. Decorative sprites of far-offset planters disappearing at the view edge (§7). Check by
   panning the camera slowly past `op_gardenplanter2`.
6. Sub editor shows decorative sprites by prefab defaults, not by saved state (§4.3). Check:
   place `opdeco_medcurtain`, toggle it in test mode or set `State` in the editor, save,
   reload the sub in the editor and compare the curtain with the saved state.
7. Highlight look and values (§17.3–17.5): scanline period 8 px, pulse period ≈ 2.09 s,
   rim width ≈ 10 px on the diving suit locker at zoom 1. Check: captures H1, H5 of §17.6
   with the pixel values of the reference screenshot.
8. No highlight of linked/wired items (§17.2). Check: place a plain `door` and a separate
   `button` linked and wired to it; focus the door, then the button, and see which items
   brighten.
9. Held and worn holdables (§6.10): (a) frame-capture an idle and a walking character
   holding a flashlight at a low tick/frame ratio (e.g. 144 Hz display): the grip must stay
   on the hand between ticks; (b) the flashlight worn on the head (hold two items, quick
   equip it): visible only around the head (behind it) and slightly jittering against the
   head while walking; (c) turning around with a held revolver: item mirrored in the same
   frame as the arms.

## 16. Decisions for the user

None. (The unsynced random factors are already decided in `map-entity-prefabs.md` §4.7;
everything else is reproduced as the original does it.)

---

## 17. Highlighted items (highlight map)

Sources for this section: `C/Map/Lights/LightManager.cs` (`UpdateHighlights`, highlight
map composition into the light map, `SetHighlightBlurDistance`), `SH/solidcolor.fx`
(`SH/` = `Barotrauma/BarotraumaClient/Shaders/`), `C/Items/Item.cs` (highlight entry set,
icon style, `Draw` with a blur distance, sprite colour highlight), `S/Map/MapEntity.cs`
(highlight flags, clearing), `S/Characters/Character.cs` (focused item, auto-grab ladder),
`C/Characters/CharacterHUD.cs` (focus circle), `C/Items/Components/Signal/ConnectionPanel.cs`,
`C/Items/Components/Signal/Wire.cs`, `S/Items/Components/Holdable/RepairTool.cs`,
`C/Items/Components/ItemContainer.cs`, `C/Items/Components/ItemComponent.cs`
(`GetEquippedItemHighlights`), `C/Events/EventActions/HighlightAction.cs`,
`C/Events/Missions/SalvageMission.cs`, `L/MonoGame.Framework/…/GraphicsDevice.cs`
(render target discard colour; Ms-PL, reference only). Install:
`Content/UI/HighlightRaster.png` (32×32 RGBA, measured), `Content/Submarines/Humpback.sub`
(door 1012), `Content/Items/Door/doors.xml`, `Content/Items/Containers/containers.xml`.

### 17.1 What it looks like

In game the original draws **no outline and no coloured frame** around a focused item.
The item's silhouette is drawn into an off-screen **highlight map** (light blue, its inside
darkened by a pulsing blurred black copy, then horizontal scanlines), and the highlight map
is **added to the light map**. Since the scene is multiplied by 2 × light map
(`world-rendering.md` §4.5), the item's own pixels get brighter (up to 2× the unlit colour)
with a faint blue tint, strongest in a band along the inside of its silhouette edge, pulsing
slowly and striped every 8 screen pixels. Nothing is drawn outside the item's opaque
texels. This is the "slightly whitened" look of the user's reference screenshot (a diving
suit locker with a suit behind its window).

Abyssal's yellow outline in `crates/abyssal/src/view/interaction.rs` has no counterpart in
the original game screen and must be replaced by this.

### 17.2 Which entities are highlighted (each frame, while the light map is rendered)

The highlight map is built only when lighting is enabled (it is part of the light map
rendering, `world-rendering.md` §4.5), the debug toggle "disable item highlights" is off,
there is a **controlled character**, and the character is **not aiming** or holds at least
one item without a `Sprayer` component (aiming with empty hands or only sprayers → no
highlights). Then the list is, in this order:

1. the controlled character's **focused item** (`interaction.md` §4; always, whether or not
   its highlight flag is set);
2. the focused character (`character-rendering.md` §10.3);
3. items returned by the held items' components as "equipped item highlights" — an empty
   hook in 1.15.40.0 (no component overrides it);
4. every **item** in the map-entity highlight set other than the focused item: items whose
   highlight flag, external highlight flag or campaign icon style is set.

Highlight flags (`IsHighlighted`) are cleared for all entities once per tick
(`interaction.md` §4.7). They are set during the tick by:
- the interaction update for the focused item (`interaction.md` §5 step 5.9);
- the ladder auto-grab scan (`interaction.md` §8.2);
- a repair tool hitting an item it damages or repairs (the target item);
- the open connection panel: the wire under the cursor and the items at both its ends;
- wire node editing (the wire under the cursor);
- dragging an item over a potential container (that container);
- an item container that auto-interacts with its contents passes its flag to the matching
  contained item while drawing (derived; minor).
External highlight (kept until cleared by its setter): event `HighlightAction`, salvage
mission targets (with highlight colour orange), the server's "set highlight" item event
(with a colour). Campaign interaction icon style: NPC/outpost items with a campaign
interaction type.

**Linked entities are not highlighted.** No code path highlights an item's `linked`
entities, wired items or `DisplaySideBySideWhenLinked` partners together with the focused
item, in either direction. What looks like "the door's buttons" on `doorwbuttons`,
`windoweddoorwbuttons`, `hatchwbuttons` (and their H&H/wrecked variants) are **decorative
sprites of the door item itself** (`button.png` 28,70,34,51 with origins 1.65,0.76 and
−0.65,0.76, i.e. beside the frame), so they light up with the door because they are part of
its draw (§17.3). The Humpback door 1012 is `linked="1014"`, and 1014 is the door's **Gap**,
which draws nothing. A separate `button` item wired or linked to a plain `door` is not
highlighted when the door is focused, and focusing it highlights only the button
(UNVERIFIED §15 item 8).

### 17.3 Building the highlight map

Target: a render target of the light map's size (`world-rendering.md` §3.1, backbuffer
format, 8 bits per channel), **cleared to opaque black (0, 0, 0, 255)** when bound (the
graphics library's discard colour). World passes use the light map transform (camera
transform × light map scale) and the linear-wrap sampler.

"Drawing an item" below means the item's normal world draw (`map-entity-prefabs.md` §4.6
plus this spec): active sprite, fade-in broken overlay, active decorative sprites (with
their current animation, so a highlighted vent's fan keeps turning), upgrade sprites, and
every drawable component — contained items of visible containers (so the suit in the
locker), door leaves, light sprites, ladder backgrounds, turret parts, wires — with the
item's flips, rotation, scale and positions. Vertex colours are ignored by the shaders used
here; only the **texel alpha** of each sprite matters. Items hidden in game are not drawn.
Draw depths do not matter (deferred/immediate batches, call order).

Shader functions (per pixel, `t` = texel alpha at the sprite's UV):
- **solid colour**: output `(C.rgb·t, C.a·t)` for a parameter colour `C`;
- **solid colour blur**: `s` = mean of the texel alpha at the four diagonal UV offsets
  `(±b, ±b)` (all four sign combinations; UV of the **whole texture**, wrapping), output
  `C·s`.

Passes:
1. **Silhouettes** (deferred, **Additive**, solid colour `C` = LightBlue (173, 216, 230,
   255)): each entry of §17.2 in order — items (except non-focused items with an icon style)
   and characters. Result per pixel: rgb += LightBlue·t² (additive multiplies by the source
   alpha `t`), alpha saturates at 1.
2. **Icon-style items** (immediate, Additive, solid colour): each non-focused item with a
   campaign icon style, with `C` = that style's colour (UI style data; hook).
3. **Pulsing blurred black** (immediate, **NonPremultiplied**, solid colour blur):
   `C = (0, 0, 0, k)` with `k = lerp(0.5, 0.9, p)`, `p = (sin(3·T) + 1)/2`, `T` = total game
   time in seconds (period 2π/3 ≈ 2.09 s; `k` is fixed for the whole frame). Items are drawn
   again with blur distance `b = 0.02`; for each **decorative and upgrade sprite** `b` is
   reduced to `min(0.02, 0.1 · min(source w, source h) / max(texture w, texture h))` and set
   back to 0.02 after them (the main sprite and components always use 0.02). Characters use
   `b = 0`. Result: rgb ← rgb·(1 − k·s), alpha ← (k·s)² + alpha·(1 − k·s). Deep inside the
   silhouette `s = 1`, so the light blue is reduced to (1 − k) (pulsing between 0.5 and
   0.1); within `b` of an edge some samples miss the sprite, `s` < 1 and more blue remains —
   the bright inner rim. Outside the silhouette pass 1 wrote nothing, so there is nothing
   to darken.
4. **Scanlines** (screen space, no transform, NonPremultiplied, linear-wrap):
   `HighlightRaster.png` stretched over the whole map with the source rectangle
   (0, 0, map width ÷ light map scale × 0.5, map height ÷ light map scale × 0.5) — i.e. one
   texel per **2 screen pixels** at any light map scale, tiled — with colour white × 0.5 =
   (127, 127, 127, 127). The texture is black (rgb 0); its rows `y mod 4` ∈ {0, 1} are opaque
   (alpha 255) and rows {2, 3} almost transparent (alpha 0–35, mean ≈ 6). So on screen,
   4-pixel bands darken the map by about half (src alpha 127/255 ≈ 0.498: rgb ← rgb·0.502),
   alternating with 4-pixel bands left almost unchanged; period 8 px, anchored to the screen
   (it does not scroll with the world).

### 17.4 Composition

In the light map rendering (`world-rendering.md` §4.5 step 3), after the light sprites of
non-background lights and **before** the character silhouettes (zoom > 0.5) and the light
volumes: the highlight map is drawn over the light map 1:1 with **Additive** blending, so
`L += H.rgb · H.alpha` (8-bit, saturating). Consequences:
- characters standing in front of a highlighted item hide the highlight (their silhouettes
  overwrite the light map there), exactly as they hide light sprites;
- the scene pixel becomes `2 · L · scene` (clamped), so the gain is relative to the existing
  lighting: in a dark room (`L` ≈ 0) the item gets up to `2·H` of its colour; in a neutral
  room (`L` = 0.5) its colour is multiplied by up to 2; a fully black texel stays black;
- line of sight, grain and the other post-processing apply on top as usual.

No sprite colour changes in game: the orange colour of `GetSpriteColor` with highlight
applies only outside the game screen (sub editor); in game, an item with a set highlight
**colour** (events, salvage targets) has its sprite colour lerped to that colour by
(sin(3·T) + 1)/2 in the normal scene pass (§6.2) in addition to the highlight map.

The focus circle, hover texts and interaction labels are HUD (`interaction.md` §4.7,
character HUD spec); they are not part of this.

### 17.5 Worked example: diving suit locker in a lit room

`divingsuitlocker` (main sprite `containers.png` 714,1,99,256; texture 1024×1024; item
scale 0.5) with a diving suit drawn behind its window (contained sprite). Light map scale 1,
light map value at the locker `L` = 0.5 (neutral). Blur distance 0.02 → 20.48 texels in
each axis → ≈ 10 screen px at zoom 1.
- Pixel deep inside an opaque part of the sprite, not on a scanline, `k` = 0.5 (`p` = 0):
  H.rgb = LightBlue·(1 − 0.5) ≈ (86, 108, 115)/255, H.alpha = 0.25 + 0.5 =
  0.75 → added (0.25, 0.32, 0.34) → `L` = (0.75, 0.82, 0.84) → scene × (1.5, 1.64, 1.68).
- Same pixel at `k` = 0.9 (`p` = 1, 1.05 s later): H.rgb = LightBlue·0.1, H.alpha = 0.91 →
  added ≈ (0.06, 0.08, 0.08) → scene × ≈ 1.13.
- Same pixel on a scanline band at `k` = 0.5: rgb × 0.502, alpha = 0.248 + 0.75·0.502 =
  0.62 → added ≈ (0.11, 0.13, 0.14) → scene × ≈ 1.24.
- Pixel 5 screen px inside the left edge (`s` = 0.5), `k` = 0.5: rgb = LightBlue·0.75,
  alpha = 0.0625 + 0.75 = 0.81 → added (0.41, 0.52, 0.55) → `L` ≈ (0.91, 1.0, 1.0) → scene ×
  (1.83, 2, 2): the near-white rim.
- The suit behind the window (contained item, drawn by the locker's container component)
  and any active decorative sprites are brightened the same way; the window's transparent
  texels are not.

`doorwbuttons` focused: the door frame, the door leaf (door component), the frame's
0.89-depth decorative back plate and both decorative buttons light up; the buttons
(`button.png` 128×128, 34×51) use `b` = min(0.02, 0.1·34/128 = 0.027) = 0.02 → 2.6 texels.
The Gap 1014 linked to Humpback door 1012 draws nothing.

### 17.6 Tests for this section

- Unit: highlight list order and conditions (no controlled character; aiming with a sprayer
  only; focused item without its flag; icon-style item not focused); flag sources and the
  per-tick clear; no linked/wired entity added.
- Unit: blur distance cap for decorative sprites; `k(T)` values at T = 0, π/6, π/2 s.
- GPU/offscreen golden test: render the highlight map for a fixture sprite (opaque 64×64
  square in a 256 atlas) and compare pixel values with §17.3 (interior, rim, scanline
  rows, outside = black).
- Composition test: light map 0.5 + highlight → expected scene multipliers of §17.5.
- Screenshot checks against the original (test mode, lit room, zoom 1, light map scale 1):
  H1 focus the Humpback diving suit locker (reference: the user's screenshot), H2 focus a
  `doorwbuttons` (buttons brighten with it), H3 focus a running `vent` (fan brightens and
  keeps turning), H4 stand behind an item so the character hides part of the highlight,
  H5 take two captures ≈ 1.05 s apart (pulse extremes), H6 aim with empty hands (no
  highlight). Mask the scanline phase only if the capture is not pixel aligned.

---

## Ledger notes (to apply)

- New entry `item-sprites` (subsystem render/items, status `studying` → this spec):
  `spec = "docs/specs/item-sprites.md"`, sources as listed above, all `source = "reference"`
  (no decompilation). Notes: "Per-tick decorative sprite state (groups, conditionals,
  shared per-prefab blink timer, animation conditionals; scale state advances on items),
  runtime active-sprite refresh triggers, draw-time broken replacement, upgrade sprites
  (frozen, drawn with disabled bodies), contained-sprite gating, colours, propeller sheet,
  culling extents without decorative offsets. No sounds; no lighting effect."
- Constants with `// Matches original behaviour` comments when implemented: noise factor
  0.1, scale clamp 10, blink half 0.5, offset rotation threshold 0.01, cull margin/threshold
  50, cull interval 0.25 s, propeller force ÷ 100.
- `map-entity-prefabs` entry: add a cross-reference "runtime/animated item sprites:
  item-sprites.md"; its §4.7 resting rules stay valid (state 0), but the conditionals at load
  use prefab defaults, not the saved state (item-sprites.md §4.3; §4.7 there now says so).
- `character-rendering` entry: note that its §5.8 animated value formulas are shared with
  items (item-sprites.md §5).
- Highlight map (§17): add to the `item-sprites` entry (or the light manager entry if one
  exists): "Item highlight = highlight map (LightBlue silhouettes, pulsing blurred black
  k = lerp(0.5, 0.9, (sin 3T + 1)/2), blur 0.02 UV with 10 % cap for decorative sprites,
  HighlightRaster scanlines at 2 px per texel, white × 0.5) added to the light map before
  character silhouettes; no outline; linked entities never highlighted." Constants: LightBlue
  (173, 216, 230), blur 0.02, cap 0.1, pulse 3 rad/s, k range 0.5–0.9, raster colour 0.5.
- `pumps-vents-oxygen`, `engine-steering`: note the visual consumers of
  `SmoothedTotalOxygenFlow`, `CurrFlow`, `Voltage`, `CurrentBrokenVolume`, `CurrentVolume`
  (item-sprites.md §4.4, §10).

## Implementation status (Abyssal)

Implemented (2026-12-20):

- Parsing (`crates/abyssal-content/src/prefabs/decorative.rs`): `rotationspeed`,
  `scaleanimspeed`, `scaleanimamount`, `blinkfrequency`; `<Conditional>` /
  `<IsActiveConditional>` and `<AnimationConditional>` children as conditional
  comparisons (`conditionals.md` §2, `comparison` ignored, §2.1–§2.2).
- Simulation reads (`crates/abyssal-sim/src/sim/item_view.rs`, read only):
  `Simulation::item_draw_states` (place: free / container slot / character slot, body
  pose, rect, scale, flips, rotation, condition, attached), `item_conditionals_hold`
  (item matching through the status-effect conditional environment), `item_charge`,
  `aim_held`; the property table gains `SmoothedTotalOxygenFlow` (vent),
  `CurrentBrokenVolume` (engine), `State` and `CanBePicked` (controller) for §4.4.
- Per-frame item drawing (`crates/abyssal/src/view/items/`): an item prefab whose picture
  can change (pickable, has a body, animated/conditional/random decorative sprites,
  broken or contained sprites, a container that shows its contents, a battery charge
  indicator) is left out of the static scene and drawn every frame from the simulation;
  wires, doors and resizable items stay static, as do the other components of the
  per-frame items (lights, light sprites, ladders, turrets). Items in character
  inventories are not drawn (held and worn items: the character pass); contained items
  are drawn through containers that show them (`map-entity-prefabs.md` §4.8, skipping
  hidden entries without advancing); free items at their body pose or rect; a disabled
  body draws nothing (§1). Below-water parts join the characters' sorted batch, over-water
  parts are interleaved with the static front list by depth (§8).
- §3–§5: per-item states with deterministic random factors per (entity, sprite), the
  per-tick update after each simulation tick (contained-sprite gate, random groups,
  active conditionals, shared per-prefab blink timer, animation conditionals) for the
  culled visible set (§7: 50 px margin and move threshold, 0.25 s interval, extents
  without decorative offsets, contained items with their root); all animated value
  formulas with in-place wrapping (noise from the cached noise map).
- §6.1 runtime active sprite (contained when attached or in a matching container, broken
  by display condition with the entry-0 quirk, draw-time fade-in walk), §6.2 main sprite,
  §6.3 decorative call sites for static items, bodies and contained items (offset rotation
  sign rule, mirrored origin, decorative flips XOR, colour `⊗`, relative depths), §6.7
  instance colours.
- §17 highlight map: the focused item and the auto-grab ladder candidate (§17.2
  conditions incl. aiming with only sprayers), drawn from everything the item draws (its
  per-frame parts and its static scene parts with door crops applied); silhouettes
  (Additive LightBlue), pulsing blurred black (NonPremultiplied, `k(T)`, blur 0.02 with
  the decorative cap), `HighlightRaster.png` scanlines, then added to the light map after
  the light sprites and before the character silhouettes (`highlight.wgsl`, renderer pass
  "highlight map").

Not yet: upgrade decorative sprites (§6.4; none in vanilla), the engine propeller sheet
(§6.9; none in vanilla), resizable items' runtime changes (static), `usecontainedspritecolor`
(none in vanilla), item highlight flags from repair tools, connection panels, wire
editing and drag targets (no such sources in the simulation yet), external/event
highlights and icon styles (§17.3 pass 2), the focused **character** in the highlight
map (`character-rendering.md` §10.3), per-item `itempos`/rotation of `<Containable>`
rules and containers with bodies (contents use the body-less placement), body
interpolation of loose items (drawn at the last tick's pose), the sub editor's
prefab-default picture (§4.3; Abyssal has no editor).

**§6.10 applied (2026-12-21):** held items are drawn at lerp(previous placement, current
placement, α) for position and rotation (`HoldState::prev_pose`, `HeldDrawPose::prev_*`; the
first placement after an equip snaps); holdables worn by their active holdable in a head or
clothes slot are drawn with the character at the item's sprite depth, not interpolated, and
skipped while a wearable of the item is worn (`held_snapshot`, `HeldItemSnapshot::worn`).

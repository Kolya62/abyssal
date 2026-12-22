# Repair tools: the `RepairTool` item component (behaviour spec)

The component behind the welding tool, the plasma cutter, the fire extinguisher, the
flamers, the alien beam weapons, the watering can, the fertilizer and the DLC cutting laser
and plasma thruster. Each use casts a ray from the tool's barrel and acts on what the ray
hits: wall sections are repaired or damaged, doors are welded or cut, items are damaged,
characters are burnt or pushed, level resources are detached, ballast flora is burnt, and
fires along the ray are put out. This spec owns the use cycle, the ray rules, the per-target
effects, the progress values handed to the HUD, the sounds, particles and light of the tool,
fuel use and the hooks for AI and networking.

Other specs own what the targets do with what they receive: `wall-damage.md` (§4.1 section
damage, §5 `SetDamage`, §7 holes and the RepairableWall body), `doors.md` (§6 weld amount,
§16 network), `fire.md` (§6.2 extinguishing by an amount, §3 creating fires),
`level-resources.md` (§9.2 deattach timer), `status-effects.md` (§4–§7 target validity,
property effects, afflictions), `character-hud.md` (§10.4 progress bars), `world-audio.md`
(§6 item component sounds), `particles.md` (§3 emitters), `handheld-weapons.md` (§2 holding
and aiming), `interaction.md` (§10 when an item is used), `ai-objectives.md` (§5.8 leak
welding, §3.3 extinguishing), `turrets.md` (turret-driven tools, turret ammo).

Status: implemented (see §23 for what is a hook).

## Sources

Reference repo paths (`$ABYSSAL_REFERENCE_SRC`, commit 0ff1b79, game 1.15.40.0).
`S/` = `Barotrauma/BarotraumaShared/SharedSource`, `C/` = `Barotrauma/BarotraumaClient/ClientSource`.

- `S/Items/Components/Holdable/RepairTool.cs` (data, use, ray, `Repair`, `FixBody`, target
  effects, door weld bar, AI operation)
- `C/Items/Components/RepairTool.cs` (emitters, wall/item progress bars, particle emission)
- `S/Items/Item.cs` (`Use`, `UseItemComponent`, `InWater`/`IsInWater`, `SetCondition` weld
  absorption, `IsInteractable`)
- `S/Items/Components/ItemComponent.cs` (`DegreeOfSuccess`, `HasRequiredContainedItems`,
  child components and `InheritParentIsActive`)
- `S/Items/RelatedItem.cs` (contained-item requirement, `MatchesItem`)
- `S/Map/Submarine.cs` (`PickBody`, `PickBodies`, `LastPicked*`, `LastPickedBodyDist`,
  fixture filter)
- `Libraries/Farseer Physics Engine 3.5/Dynamics/World.cs`, `.../Collision/DynamicTree.cs`
  (ray cast traversal and category pre-filter)
- `S/Items/Components/Door.cs` (`Stuck`, `CanBeWelded`, repair-tool damage reaction)
- `S/Characters/Character.cs` (held-item use call)
- `S/Map/Levels/DestructibleLevelWall.cs`, `S/Map/Levels/LevelObjects/LevelObject.cs`
  (`AddDamage` of level walls and level objects, §7.2)
- `S/Map/FireSource.cs` (`Extinguish`, `IsInDamageRange`, §6.5)
- Install data (1.15.40.0): `Content/Items/Tools/tools.xml` (weldingtool, plasmacutter,
  extinguisher, flamer, flamerunique), `Content/Items/Alien/alienitems.xml` (ancientweapon,
  guardiansteamcannon, guardianbeamweapon, guardianrepairtool),
  `Content/Items/Gardening/gardeningtools.xml` (wateringcan, fertilizer holdable),
  `Content/Items/Door/doors.xml` (door prefabs), `Content/Items/Alien/alienitems.xml`,
  `Content/Items/CreatureLoot/creatureloot.xml` (damageable targets of §18.4), `DLC/Home & Harbor/Content/Items/...`
  (`Engine/DescendantEngines.xml`, `Prosthetics/Prosthetics.xml`,
  `Weapons/CuttingLaserTurret.xml`), `Content/Submarines/Humpback.sub` (examples).

---

## 1. Units, terms, constants

- Display units (px) and simulation units (m), 100 px = 1 m (`physics.md`). Ray maths is
  in sim units; positions handed to walls, fires and particles are converted to px.
- **dt**: the use call's time step: f32(1/60) for character use (`interaction.md` §10),
  the item update step for engine/turret use.
- **dos**: degree of success of the user with this component (§4.3 step 3).
- **Sub-local space**: inside a submarine every body lives in that submarine's local frame;
  world = local + submarine position (`physics.md`). The ray is cast in the frame of the
  submarine it should see (§4.4).
- **U(a, b)**: one draw of the **unsynced** `Rand` stream (`random.md` §5); no repair-tool
  draw uses a synced stream.

| Constant | Value | Where |
|---|---|---|
| Success roll | fail when `U(0, 0.5) > dos` | §4.3 |
| dos without a character | 0.5 | §4.3 |
| dos without required skills | 1.0 | §4.3 |
| Active time after a use | 0.1 s | §4.6 |
| Barrel obstacle categories | Wall, Level, ItemBlocking | §4.4 |
| Hull-exit nudge | 5 px back along the ray | §4.4 |
| Start offset after an obstacle | 0.1 × hit normal (sim) | §4.4 |
| Outside-sub search radius | `Range × 5` px around the tool | §4.5 |
| Sever wake-up box | 1000 px per axis | §6.2 |
| Ray categories | Wall, Item, Level, RepairableWall, ItemBlocking (+ Character unless ignoring characters) | §6.1 |
| `MaxOverlappingWallDist` default | 100 px | §6.3 |
| Extinguish sampling | ray fractions 0, 0.1, 0.2 … (f32 sum) while ≤ the picked fraction | §6.5 |
| Extinguish margin | 100 px | §6.5, `fire.md` §6.3 |
| Neighbour section rule | `< 0.3 × 96 = 28.8` px, or the end sections | §7.1 |
| Push speed cap | 10 m/s | §7.3 |
| Push direction fallback | +Y when the squared tool→target distance < 0.0001 (px²) | §7.3 |
| Wall / door / item bar size | 60 × 20 | §9 |
| Door bar colours | DarkGray × 0.5 → White | §9 |
| AI reach | `Range + BarrelPos.x + 2 × arm length (m)` | §14 |
| AI weld time-out | 5 s | `ai-objectives.md` §5.8 |

All are "Matches original behaviour" constants and are reproduced exactly.

---

## 2. Data

### 2.1 `<RepairTool>` attributes

Case-insensitive; unknown attributes are ignored (vanilla has some: `particles="weld"`,
`targetstructures="false"` do nothing). None is saved with the item instance (all are
prefab-only, `IsPropertySaveable.No`), so values changed at runtime by status effects reset
on reload.

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `usablein` | `Air` / `Water` / `Both` / `None` | Both | environment check (§4.3 step 5) |
| `disallowusingbycharacters` | bool | false | a use with a character is refused (turret-only tools) |
| `range` | float px | 0 | ray length |
| `spread` | float deg | 0 | random cone at dos 1 |
| `unskilledspread` | float deg | 0 | random cone at dos 0; lerp between (§4.4) |
| `structurefixamount` | float | 0 | section damage removed per **use call** at dos 1 (negative damages); not × dt |
| `levelwallfixamount` | float | 0 | destructible level wall damage removed per second (negative damages) |
| `firedamage` | float | 0 | damage per second to ballast flora; also lets the ray hit vine tiles |
| `extinguishamount` | float | 0 | fire width removed per second (§6.5) |
| `wateramount` | float | 0 | water given to planters per second (§6.6) |
| `fertilizeramount` | float | 0 | fertilizer given to planters per second (§6.6) |
| `barrelpos` | Vector2 px | 0,0 | barrel offset from the item centre, **not** scaled by the item scale |
| `barrelrotation` | float deg | 0 | extra ray rotation |
| `repairthroughwalls` | bool | false | multi-hit: do not stop at walls/doors (§6.3) |
| `repairmultiple` | bool | false | multi-hit mode (§6.3) instead of nearest hit (§6.4) |
| `repairmultiplewalls` | bool | true | multi-hit: false → stop at the first wall or door **without** acting on it |
| `repairthroughholes` | bool | false | ignore wall sensor / RepairableWall fixtures (§6.3, §6.4) |
| `maxoverlappingwalldist` | float px | 100 | multi-hit: max gap between consecutive wall hits |
| `deattachspeed` | float | 1.0 | level resource detach speed multiplier |
| `hititems` | bool | true | single-hit: items do not stop the ray when false; any mode: items are not acted on when false |
| `hitbrokendoors` | bool | false | broken doors (condition 0) still count as hits |
| `ignorecharacters` | bool | false | Character category not in the ray mask |
| `fireprobability` | float | 0 | chance per second to start a fire on the ray (§6.7) |
| `targetforce` | float | 0 | force pushing hit limbs/items away from the tool (§7.3) |
| `limbfixamount` | — | — | **load error** ("use a status effect with afflictions"); the attribute is otherwise ignored |

Inherited `ItemComponent` attributes that matter here: `combatpriority` (AI weapon choice,
`ai-objectives.md`), `characterusable`, `msg`, required items and skills (below).

### 2.2 Child elements

| Element | Read by | Meaning |
|---|---|---|
| `<Fixable identifier="a,b"/>` | shared | structures the tool may repair/damage: `structure` = all, else prefab identifiers. A legacy `name="…"` attribute is a **load error** and its value is still added as an identifier |
| `<NonFixable identifier="a,b"/>` | shared | structures excluded by prefab identifier **or tag** |
| `<RequiredItems … type="Contained"/>` | component | fuel/cell requirement (§13); `msg` shown when missing |
| `<RequiredSkill identifier level/>` | component | skills for dos |
| `<StatusEffect>` | component | OnUse / OnSuccess / OnFailure and others (§8) |
| `<sound type="OnUse" loop="true"/>` | component | the use loop (§11) |
| `<LightComponent>` | child component | light while the tool is active (§10.3) |
| `<ParticleEmitter>` | client | barrel emitters (§10.1) |
| `<ParticleEmitterHitStructure>` | client | emitted at a hit wall section |
| `<ParticleEmitterHitCharacter>` | client | emitted at a hit character |
| `<ParticleEmitterHitItem identifiers excludedidentifiers>` | client | emitted at a hit item that matches (aliases `identifier`, `excludedidentifier`) |

Emitters that carry an `id` are registered with the component so turret ammo can recolour
them (`turrets.md` §2.2).

### 2.3 Effects on the item at construction

- The item becomes **shootable**: use is triggered by the Shoot input (`interaction.md`
  §1.2, §10.1).
- **Require aim to use** is re-read from the **item** element (`requireaimtouse`), default
  **true** (no vanilla repair tool sets it).
- After the item is loaded, the component remembers the item's `Turret` component, if any
  (turret-mounted tools, §4.7).

---

## 3. Vanilla tools (1.15.40.0)

### 3.1 Attributes

`—` = default. Item scale 0.5 for all hand tools; `barrelpos` is in unscaled px (§2.1).

| Item | range | barrelpos | structurefix | levelwallfix | firedamage | extinguish | targetforce | multi | thru walls | thru holes | other | skill |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `weldingtool` | 150 | 35,12 | **2.0** | −0.425 | 10 | — | 10 | yes | no | no | Fixable structure; NonFixable `thalamus,ice` | mechanical 50 |
| `plasmacutter` | 150 | 55,10 | **−0.5** | −5.0 | 10 | — | 10 | yes | no | yes | maxoverlap 0; Fixable structure | mechanical 50 |
| `extinguisher` (1st) | 500 | 21,25 | — | — | — | **60** | — | no | — | yes | hititems false, ignorecharacters | none |
| `extinguisher` (2nd) | 500 | 21,25 | — | — | — | — | — | no | — | no | (burning removal) | none |
| `flamer` | 500 | 35,10 | 0 | — | 25 | — | — | yes | no | yes | usablein Air, fireprobability 0.1, repairmultiplewalls false, spread/unskilled 25 | weapons 50 |
| `flamerunique` | 500 | 35,10 | 0 | — | 20 | — | — | yes | no | yes | fireprobability 0, spread/unskilled 25 | weapons 40 |
| `ancientweapon` | 400 | 75,0 | −0.75 | −20 | 30 | — | 50 | yes | **yes** | yes | maxoverlap 0; Fixable structure | none |
| `guardianbeamweapon` | 400 | 75,0 | −0.75 | −20 | — | — | 50 | yes | yes | yes | maxoverlap 0; Fixable structure | none |
| `guardiansteamcannon` | 500 | 45,0 | 0 | — | — | — | — | no | — | no | spread 25 | none |
| `guardianrepairtool` | 500 | 0,0 | 0 | — | — | — | — | no | — | no | spread 0 | none |
| `wateringcan` | 150 | 28,11 | — | — | — | — | — | no | — | no | wateramount 10, usablein air, hititems false | none |
| fertilizer (holdable child) | 150 | 12,30 | — | — | — | — | — | no | — | no | fertilizeramount 10, hititems false | none |
| DLC `cuttinglaserturret` | 4200 | 0,80 | −2.0 | −20 | — | — | 3 | no | no | yes | maxoverlap 0; disallowusingbycharacters; Fixable structure | none |
| DLC plasma thruster (child of `Engine`) | 600 | 160,0 | −0.5 | −20 | — | — | 150 | yes | yes | yes | maxoverlap 0; Fixable structure | none |
| DLC `prosthetic_propulsionarm_propulsionitem` | 120 | 35,12 | 0 | −20 | — | — | 50 | no | no | yes | no Fixable (walls block, nothing happens) | none |
| DLC `utilityarm_weldingtool` | variant of `weldingtool` | 18,2 | | | | | | | | | merged by the variant rules (`content-packages.md`) | |
| DLC `flamerarm_flamer`, `flamerarm_flamer_crude` | variants of `flamer` | 35,4 | | | | | | | | | fireprobability 0.2; empty `<RequiredSkill/>` override | |

### 3.2 Status effects, fuel and sounds of the main tools

Rates are per second (× dt per use) unless `setvalue`/`disabledeltatime`.

**Welding tool** — requires a contained item tagged `weldingtoolfuel` or `oxygensource`
(message `ItemMsgWeldingFuelRequired`); container capacity 1.
- OnUse, Contained `weldingfueltank`: condition −1/s (tank max condition 200 → 200 s);
  `incendiumfueltank`: −0.6/s (200 → 333.3 s).
- OnSuccess, UseTarget `weldable`: `Stuck` +5/s (doors, hatches, duct blocks).
- OnSuccess, UseTarget `item` with `HasTag neq weldable`: condition −3/s.
- OnSuccess, Limb: `burn` 2.5/s on the hit limb.
- OnUse, Contained `oxygentank` / `oxygenitetank`: `delay 1`, not stackable: one second
  after use with an oxygen tank inside, the tank's condition is set to 0 and an explosion at
  the tool (range 150, force 3 / 6, burn 25 / 50, stun 5 / 10, no fire effects) with one of
  three `ExplosionSmall` sounds (range 2000) (`status-effects.md` §16.1).
- Sound: `Content/Items/Tools/WeldingLoop.ogg`, OnUse, range 500, loop.
- Light: colour (255, 229, 178, 100), range 150, flicker 0.5.
- Emitters: barrel `weld` 50/s (copy entity angle); hit structure `weldspark` 200/s,
  `GlowDot` (interval 0.7, 10 particles), `MistSmoke` 20/s; hit item
  `door,hatch,ductblock`: `weldspark`, `MistSmoke`; hit character `fleshsmoke` 3/s.
- Quality: `RepairToolStructureRepairMultiplier` +0.1 per quality level.

**Plasma cutter** — requires `oxygensource` or `weldingtoolfuel` (`ItemMsgOxygenTankRequired`).
- OnUse, Contained `oxygensource`: condition −1/s (oxygen tank 200 → 200 s).
- OnSuccess, UseTarget `weldable`: `Stuck` −20/s.
- OnSuccess, UseTarget (no filter): condition −15/s (every hit item, doors included; no
  effect on structures and characters, which have no condition property).
- OnSuccess, Limb: `burn` 4/s, `severlimbsprobability 0.005`.
- OnUse, Contained `weldingfueltank` / `incendiumfueltank`: delayed explosion as above
  (incendium: burn 100, stun 10, ballast flora damage 50, fire effects on).
- Sound: `Content/Items/Tools/PlasmaCutterLoop.ogg`, range 750, loop. Light (204, 178, 255,
  100), range 150.
- Emitters: barrel `plasma`; hit structure `plasmaspark`, `plasmasmoke`; hit item
  `door,hatch,ductblock`: same; hit item `ore`: `iceshards`; hit character `fleshsmoke`.
- Quality: `RepairToolStructureDamageMultiplier` +0.1, `RepairToolDeattachTimeMultiplier`
  +0.1. Tag `cuttingequipment` (level resources, `level-resources.md` §9.2).

**Fire extinguisher** — two repair tool components and a propulsion (`misc-item-components.md` §9.5).
- 1st: OnUse, This: condition −2/s (max condition 100 → 50 s of spraying); barrel emitter
  `extinguisher` 100/s, velocity 1000–1650; sound `Content/Items/Tools/Extinguisher.ogg`,
  range 500, loop.
- 2nd: OnUse, UseTarget: `ReduceAffliction burning 15` (per second) on a hit character.
- No contained requirement; both components are used each tick (no skills → never fail).

**Flamer** — `weldingtoolfuel`/`oxygensource`; `weapons` 50.
- OnUse, UseTarget (`InWater false`): burn 1.25/s, burning 2/s; with incendium inside:
  burn 2.5/s, burning 2/s, stun 1 at probability 0.1.
- OnSuccess, UseTarget `item` (`neq weldable`): condition −15/s.
- OnUse, Hull: `Oxygen` −10 000/s. OnUse, Contained: welding fuel −25/s, incendium −10/s.
- OnUse, `Hull,This`: `UsableIn ← None` while the hull oxygen is < 10 %, `UsableIn ← Air`
  while > 10 % (self-disabling in thin air; the second effect re-enables it through the
  failure path's OnUse, §4.3).
- OnUse, This, with incendium: `firedamage ← 40`, `fireprobability ← 0.35` (setvalue; stays
  after the tank is swapped until reload, §17).
- OnFailure, This: bubbles and fleshsmoke particles; OnFailure, Character, limbs
  LeftHand/RightHand, `InWater false`: burn 7.5 at probability 0.5 (+5 with incendium).
- Oxygen tank explosions as for the welder. Sound `FlameThrowerLoop.ogg`, range 750, loop.

**Alien and DLC weapons** follow the same pattern: `ancientweapon` (alien power cell −5/s,
`Stuck` −80/s OnUse, item condition −24/s OnUse, limb burn 40–50 with penetration 0.5,
stun, sever 0.025; `alienweapon.ogg` range 1000); `guardianbeamweapon` (same without cell,
`radiationsickness`); `guardiansteamcannon` (burn 0.8, radiation 5); `guardianrepairtool`
(heals `ancientalien` characters: damage and burn −3/s); cutting laser turret (item
condition −24/s, `WEAPON_cuttingLaserFiringLoop1.ogg` range 10 000); plasma thruster (item
condition −24/s, limb burn 25, sever 0.025).

Vanilla tools without `<Fixable>` (extinguisher, flamers, gardening tools, steam cannon,
guardian repair tool, propulsion arm) treat every wall hit as a "fixed" hit that does
nothing (§7.1 step 3): walls still stop single-hit rays and end multi-hit walks.

---

## 4. The use cycle

### 4.1 Who calls use

1. **Held tool, character**: each tick in the character's `Control` step
   (`interaction.md` §10.1, §15): Shoot held (the item is shootable) and Aim held (aim
   required) → the item's use routine (§4.2). Once per tick per held item; a two-handed
   tool once.
2. **AI**: the bot's operate objective calls the component's use **directly**, bypassing
   §4.2: no contained-item check, no OnUse effects of §4.2 step 4 (no fuel use, no
   extinguisher condition loss), no OnUse sound (`ai-objectives.md` §5.8, §3.3; reproduce).
3. **Turret**: the turret's own OnUse status effect runs `<Use itemcomponent="RepairTool"
   dependeditemcomponent="Turret"/>` (`status-effects.md` §11.3) → the per-component part of
   §4.2 (steps 2–4; **no** aim or broken check of step 1) for the repair tool, with the
   effect's user (usually none) and its character target as use target (§4.7).
4. **Engine parent**: a repair tool nested inside an `<Engine>` element (DLC plasma
   thruster) uses itself every update while the engine is operating (§4.6).

### 4.2 Item use around the component (`interaction.md` §10.2)

For each auto-activating component of the item (the extinguisher's two repair tools in
order):
1. The item needs aim and the user is not aiming, or the item is broken (condition ≤ 0, not
   `allowusewhenbroken`) → nothing at all.
2. **Contained requirement** (§13): fails → this component does nothing; **[client]** the
   requirement's message (e.g. "welding fuel required") in red for the controlled user.
3. Component use (§4.3). Returns "used" or not.
4. Used: mark the component used this update; **[client]** play `OnUse` sounds (§11);
   apply the component's `OnUse` effects with the user as character and user, **no** use
   target and no limb (fuel and condition drain, the flamer's hull effects); fire the
   on-used event (hooks: talents, items listening).
   Not used: nothing (the OnUse effects of the failure path are applied inside §4.3).

### 4.3 Component use (one call)

Inputs: dt, optional character (the user).

1. With a character: `disallowusingbycharacters` → not used. The item needs aim and the
   character's Aim input is up → not used.
2. **dos** = 0.5 without a character; with one, the component's degree of success:
   1.0 without required skills, else `((mean over skills of (skill level − required
   level)) + 100) / 2 / 100`, **not clamped** (skill 100 vs 50 → 0.75; skill 10 vs 50 →
   0.30). Skill levels include stat bonuses (`character-info.md`).
3. **Success roll**: `U(0, 0.5) > dos` → apply `OnFailure` effects (§8.1), mark failed.
   (dos ≥ 0.5 never fails; dos 0.3 fails 40 %; dos ≤ 0 always fails.)
4. `usablein = None` → apply `OnFailure`, failed.
5. Environment: the item is in water and `usablein = Air`, or not in water and
   `usablein = Water` → apply `OnFailure`, failed. *Item in water*: it has no hull, or its
   hull has water volume > 0 and the item's position is below the hull's surface
   (refreshed each item update while its body is enabled).
   Steps 3–5 are all evaluated; `OnFailure` can run twice in one call (roll and
   environment).
6. Failed → apply the component's `OnUse` effects once (generic path: character = the
   user, no use target) and return **not used**. So fuel drains, but no ray is cast, no
   OnUse sound plays (and the loop stops at the next item update, §11), nothing turns
   active.
7. Ray set-up (§4.4), coordinate spaces and repair passes (§4.5), particles (§10.1).
8. Mark active, active timer := 0.1 s (§4.6). (Done between the ray set-up and the passes;
   the order is unobservable.)
9. Return **used**.

### 4.4 Ray origin and direction

Let `P` = the item's sim position, `S` = the aim source: the user's aim source position
(shoulder, `animation.md`) or `P` without a user.

- **Transformed barrel offset** `B`: with no item body and no turret: `barrelpos`
  unchanged. Otherwise rotate `barrelpos` (X negated when the body faces left, `dir < 0`) by
  `body rotation + barrelrotation (rad) + turret term`, where the turret term is minus the
  turret's barrel rotation (0 without a turret). Rotation is the usual CCW rotation.
- **Barrel point** (sim): `P + B/100`; for a turret tool: `P + (turret firing position −
  item world position)/100`.
- **Obstacle check**: closest-hit pick (§5.1) from `S` to the barrel point with category
  Wall | Level | ItemBlocking (no other filter, sensors ignored). No hit → the ray starts at
  the barrel: local start `(item local position + B)/100`, world start `(item world
  position + B)/100` (turret: from the firing position). Hit → both starts are the hit
  point + 0.1 × hit normal, and the world start additionally + the item's submarine sim
  position when the item is in a submarine. (The tool cannot shoot through a wall its
  barrel pokes into.)
- **Hull correction**: if the item has a hull and the hull lookup of the world start (the
  item's hull as guess, world coordinates) finds a hull **other than** the item's: intersect the segment
  `S → local start` (px) with the item hull's rect (local, Y up, top edge at `rect.Y`); if
  there is an intersection point `X` and no gap of the hull with open > 0 contains `X`
  (strict rect test), the world start := `(X − u × 5)/100` (+ the submarine sim position),
  where `u` is the unit direction from `S` to the local start (zero if they coincide).
  Keeps the spray/weld from starting on the far side of a wall. When the lookup finds
  **no hull** (the start pokes outside the submarine, e.g. through an outer wall into the
  sea) there is **no correction**: the start stays where it is. Only a different, existing
  hull triggers it.
  The intersection is the first hit of the edges in the order top, bottom, left, right.
  Per edge: the segment must cross the edge's line — the signs of (edge coordinate − each
  endpoint's coordinate) differ (a sign of 0 counts as its own value) — then the crossing
  coordinate along the edge is `a1 + (edge − a1) × slope` (slope from the segment, f32;
  a vertical segment against a vertical edge divides by zero and yields an infinite or NaN
  coordinate that fails the range test), and it must lie within the edge's extent,
  inclusive.
- **Angle**: `a = barrelrotation (rad) + turret term + spread × U(−0.5, 0.5) + body
  rotation` (body rotation only if the item has a body), `spread = lerp(unskilledspread,
  spread, dos)` in radians. The draw happens every call, even with zero spread.
- **Ray vector**: `(cos a, sin a) × range / 100 × dir`, `dir` = the body's facing (±1, 1
  without a body). The whole vector is negated for a left-facing tool. Ray end (world) =
  world start + ray vector.
- **Ignored bodies**: with a user: for each of the user's limbs in limb order, draw
  `U(0, 0.5)`; if it is **≤ dos** the limb is ignored, otherwise the ray may hit it (a clumsy
  user can burn or cut themself). The user's collider is always ignored. The draw is in
  `[0, 0.5)`, so with **dos ≥ 0.5** (skill at or above the requirement) every limb is
  ignored and the user can never hit themself; with dos < 0.5 each limb stays in the ray
  with probability `1 − 2·dos` (all of them when dos ≤ 0). The user's own limbs that stay
  are ordinary targets for the passes (§6, §7.3); what this does to the wielder: §7.6.

### 4.5 Coordinate spaces

`parentSub` = the user's submarine, else the item's.

- **Inside** (`parentSub` exists and the item has a hull): one repair pass (§6) with the ray
  translated into `parentSub`'s local frame (world start/end − its sim position).
- **Outside** (no `parentSub` or no hull):
  1. `maxFraction = 1`. If the tool is single-hit and does not ignore characters: a
     closest-hit pick (§5.1) along the world ray, Character category only, ignoring the
     ignored bodies; a hit sets `maxFraction` = its fraction (characters outside are in
     world space, invisible to the sub-local casts; this keeps the casts below from
     reaching walls behind a character).
  2. For each loaded submarine in load order whose world border rect (borders moved by
     the sub's world position, top-left convention) intersects the circle of radius
     `range × 5` px around the item: a pass in that sub's frame with `maxFraction`.
  3. A pass in world space (`maxFraction` 1).
- The last pass's picked fraction is what the barrel emitters use as the ray end (§10.1).

### 4.6 Active state and update

The component updates only while active (item update stage, `game-loop.md` §2 step 13):
- If its parent component is an `Engine` (the nested DLC thruster): engine operating → use
  with no character this update, firing flag on; else firing flag off. (No active timer.)
- Otherwise: active timer −= dt; ≤ 0 → inactive, firing flag off. With dt = f32(1/60) the
  timer is still positive after 6 decrements (f32 `0.1 − 6 dt` > 0), so the **7th** item
  update after the last successful use (counting the update of the same tick) turns it off.
- Child components with `inheritparentisactive` (default true) follow: the
  `<LightComponent>` inside the tool is lit only while the tool is active (§10.3).
- The firing flag only drives a debug ray drawing (client debug draw; not needed).

### 4.7 Turret-mounted tools (hook)

Barrel and direction come from the turret (§4.4); the user for status effects is the
turret's user when no character is given (§8.1); the turret's active ammo multiplies
`structurefixamount` (`StructureFixAmountMultiplier`, `turrets.md` §2.2), adds its own hit
effects of the same action type (§8.1) and sever checks (§6.2), and recolours emitters by
id. The cutting laser turret is `disallowusingbycharacters`: only the turret path uses it.

---

## 5. Ray queries

Both queries work on the physics world (`physics.md`) and share a global **last pick**
state (position, fraction, normal, fixture) that other systems also read and write.

### 5.1 Closest hit (`PickBody`)

Inputs: start, end, ignored bodies, category mask (optional), ignore sensors (default
yes), custom filter, "allow inside fixture".
1. `|end − start|² < 0.0001` → no hit (last pick untouched).
2. Allow inside: query fixtures whose AABB overlaps a ±0.001 box at the start; the first
   one that passes the fixture filter (§5.3) and whose shape contains the start wins with
   fraction 0, normal = ray direction; last pick := (start, 0, normal, fixture); return it.
3. Otherwise a world ray cast; among fixtures passing the filter keep the smallest fraction
   (strictly smaller replaces). The callback clips the ray to each accepted hit, so later
   candidates are only nearer ones.
4. Last pick := (start + (end − start) × f, f, normal, fixture) with `f` = 1 and zero normal
   when nothing was hit. Return the body (none if nothing).

### 5.2 All hits (`PickBodies`)

1. `|end − start|² < 0.00001` → end += (0.001, 0).
2. World ray cast over the **whole** segment; for each fixture passing the filter: append
   its body to the list (duplicates allowed, one entry per fixture) and record
   `dist[body] = fraction` (overwritten by later fixtures of the same body). Last pick :=
   this hit — **for every accepted fixture**, not only nearer ones (the original's "closest"
   variable is never updated), so after the cast the last pick is the **last fixture
   reported by the broadphase traversal**, whatever its fraction. If nothing passes, the
   last pick keeps the value of the previous query anywhere in the game.
3. Allow inside: as §5.1 step 2 but skipping bodies already in the list; the first match is
   appended with `dist` 0 and sets the last pick (fraction 0).
4. Sort the list by `dist` ascending. .NET's sort is introspective; lists of ≤ 16 entries are
   insertion-sorted (stable), so equal distances keep report order. Abyssal uses a stable
   sort for all sizes (§17 "may differ").
5. `dist` of a body not in the list reads as 0.

Traversal order and per-fixture fractions are the Farseer dynamic tree's (`physics.md`
reproduces the tree); polygons report only the entry point, so a ray starting inside a
polygon does not report it except through step 3.

### 5.3 Fixture filter (both queries)

A fixture passes when all hold:
1. it exists; not (ignore sensors and it is a sensor); its categories are not None and not
   exactly Item (plain item bodies are never hit by any pick);
2. the custom filter accepts it;
3. with a mask: its categories contain the whole mask, or the mask contains all its
   categories (the broadphase already dropped fixtures sharing no bit with the mask);
4. its body is not ignored;
5. a platform structure is dropped unless the mask contains Platform.

---

## 6. The repair pass (`Repair`, one coordinate space)

Inputs: ray start/end in that space, dt, user, dos, ignored bodies, `maxFraction`.

### 6.1 Mask

Wall | Item | Level | RepairableWall | ItemBlocking, plus Character unless
`ignorecharacters`. (Item is in the mask but plain item fixtures are filtered out by §5.3;
items reachable are those with other categories: doors (Wall), damageable items (Character,
`physics.md` §2.3), `itemblocking` items, level resource triggers.)

### 6.2 Waking resting ragdolls (sever tools)

If any of the tool's OnUse or OnSuccess effects (or the turret ammo's hit effects of those
types) has a sever probability > 0: for every enabled character whose ragdoll is at rest
and whose world position is within 1000 px of the tool on both axes: if any limb is closer
to the tool than `range` (compared in sim units: the range in px converted to m, squared)
and lies ahead of the ray start (positive dot product with the ray direction), the ragdoll
is woken (not at rest), so its bodies take part in the cast. Vanilla: plasma cutter,
ancient weapon, guardian beam, plasma thruster.

### 6.3 Multi-hit mode (`repairmultiple`)

1. All hits (§5.2), sensors **not** ignored, allow inside, with the custom filter
   rejecting: trigger-component sensors; sensor or RepairableWall fixtures whose body
   belongs to a structure when `repairthroughholes`, and those whose body belongs to a
   plain physics body; the tool's own static fixtures; items with a `Planter`;
   `ruinroom` bodies; ballast flora vine tiles unless `firedamage > 0`.
2. Remove duplicate bodies (first occurrence kept). `lastFraction` := the global last
   pick fraction (§5.2: possibly stale or not the nearest). `lastType` := none. Clear the
   set of hit characters.
3. Walk the bodies in order. For each body, its **kind** is the owner's type (a trigger
   component counts as an item; owner types: structure, item, limb, character, holdable,
   level cell, level object, flora branch, submarine, …):
   1. If not `repairthroughwalls`, the kind is known and differs from `lastType`, and
      `lastType` is item or structure → **stop**. (After a door or wall, nothing of another
      kind is touched.)
   2. If not `repairmultiplewalls` and the body is a structure or an item with a `Door` →
      **stop** (before acting on it).
   3. A limb or character collider: its character; already hit this pass → skip the body;
      else remember the character (one hit per character per pass).
   4. `f = dist[body]`. If not `repairthroughwalls`, `lastType` is structure and
      `range × (f − lastFraction) > maxoverlappingwalldist` → **stop** (only walls closer
      than this to the previous wall hit are repaired together; the plasma cutter with 0
      only treats walls touching at the same point).
   5. Picked position := start + (end − start) × f. Fix the body (§7). If that returns
      true: `lastFraction := f` and, if the kind is known, `lastType` := kind.

Multi-hit mode ignores `hititems`/`hitbrokendoors` in the filter (they act in §7.4) and
does not use `maxFraction`.

### 6.4 Single-hit mode

1. Closest hit (§5.1), sensors not ignored, allow inside, the custom filter rejecting:
   gaps; trigger-component sensors; the sensor/RepairableWall cases of §6.3 step 1;
   `ruinroom` bodies; vine tiles unless `firedamage > 0`; the tool's static fixtures; an
   item (body owner, or the item of an item trigger) when `hititems` is false, or when its
   condition ≤ 0 — except that with `hitbrokendoors` broken doors still pass; and finally
   any body without an owner.
2. Picked position := the last pick position. If the last pick fraction ≤ `maxFraction`: fix
   the body (§7; nothing when there was no hit). `lastFraction` := the last pick fraction
   (1 when nothing was hit).

### 6.5 Extinguishing

If `extinguishamount > 0` and the item has a hull (none outside):
1. For `x = 0, 0.1, 0.2, …` (f32 additions of 0.1) while `x ≤ lastFraction`: the point
   start + (end − start) × x in px, plus the position of the hull's submarine; find its
   hull (the item's hull as guess); for every real fire, then every fake fire of that hull:
   if the point is inside the fire's range box with margin 100 (`fire.md` §6.3) and the fire
   is not collected yet → collect it. With `lastFraction = 1` the f32 sum gives 10 samples
   (0 … 0.9): the very end of the ray is never sampled.
2. Each collected fire, in collection order: extinguish by `extinguishamount` (`fire.md`
   §6.2: `a = amount × dt`, steam particles, shrink, evaporate, remove at w < 1 on the
   authority). **[server]** karma hook "extinguishing fire" (user, dt) for real fires.

A fire is extinguished once per pass however many samples touch it; fires behind the hit
point are not reached. The vanilla extinguisher has `hititems = false`, so doors do not stop
its ray (§17).

### 6.6 Watering and fertilizing

`wateramount > 0` (and not "`usablein` Air while the tool is in water"), `fertilizeramount >
0`: planters of the tool's submarine that are placed, aligned with the spray point
(horizontally inside the planter rect, the planter below the spray point and within
`range`, no blocking body between) — or, for bots, the planter their operate objective
targets — receive water/fertilizer per second. Watering skips planters in water. What the
planter does with it (dilution, progress bars): `growables.md` §9.1.

### 6.7 Fire starting

**[authority]** single player or server: draw `U(0, 1)` (every pass, even when
`fireprobability` is 0); if it is `< fireprobability × dt` and the item has a hull: create a
fire (`fire.md` §3) at start + (end − start) × `lastFraction × 0.9` (px), plus the position of
the hull's submarine, source character = the user. Flamer: 0.1/s (0.35/s with incendium).

---

## 7. Fixing one body (`FixBody`)

Returns true when the body counts as a handled hit (multi-hit bookkeeping, §6.3). A body
without an owner → false.

### 7.1 Wall (structure)

1. Platform → false.
2. Section index of the picked position (px, local; `wall-damage.md` §3.5, unclamped);
   −1 → false.
3. Not fixable (no `structure` and the prefab identifier not in `<Fixable>`) → **true**
   (blocks, does nothing).
4. Non-fixable (prefab identifier or any tag in `<NonFixable>`) → false.
5. Apply the tool's `OnUse`, then `OnSuccess` effects on the target (§8.1, structure as use
   target).
6. **[client]** with a user: wall progress bar (§9.1) — with the damage **before** this
   call's change; always: the hit-structure emitters at the picked position (§10.2).
7. `fix = structurefixamount × (turret ammo multiplier or 1)`. With a user: if `fix ≥ 0`,
   `× (1 + user stat RepairToolStructureRepairMultiplier) × (1 + item quality modifier for
   the same)`; else the same with the `…DamageMultiplier` stat and quality modifier.
8. Remember whether the section leaks from outside; `AddDamage(section, −fix × dos,
   attacker = user)` (`wall-damage.md` §4.1, §5: authority only, skill gain for repairs,
   gaps, holes, AI reaction, karma, missions).
9. If it leaked from outside before and no longer does: the user's talent trigger
   "repaired outside leak" (ability effect type `OnRepairedOutsideLeak`, no ability
   object; `talents/03-abilities.md` §5). (No user → the original would fail here; unreachable with
   vanilla content because every user-less tool damages walls. Abyssal skips the trigger.)
10. Neighbours: for `i = −1, +1`: if (section is 1 and `i = −1`) or (section is the
    second-to-last and `i = +1`) or (the neighbour's length is in (0, 28.8) px) →
    `AddDamage(section + i, −fix × dos)` with **no attacker** (no skill gain, no AI blame).
    Out-of-range neighbours have length 0 and are skipped by `AddDamage`'s range check.
11. True.

Not multiplied by dt: one call per tick (`wall-damage.md` §4.5). Welder at dos 1: 2 per
tick = 120/s; at dos 0.5: 60/s. Plasma cutter at dos 0.5: 0.25 damage per tick = 15/s.
`f32` order: `fix` = amount × ammo multiplier × (1 + stat) × (1 + quality), then the
section receives `−fix × dos`; e.g. welder, quality 3 (`RepairToolStructureRepairMultiplier`
0.1 per level), no talents, dos 0.55: `2.0 × 1.3 = 2.6`, × 0.55 → **1.43** per tick.

### 7.2 Level walls and level objects

Neither case uses dos, user stats or quality (only §7.1 does).

- A destructible level wall cell: the level's extra wall owning that body takes
  `AddDamage(−levelwallfixamount × dt, hit point in px)` (destructible level wall spec,
  later) → true. That adds the amount to the wall's damage (authority only, no lower
  clamp, so a positive `levelwallfixamount` would drive it negative) and destroys the
  wall once damage ≥ its max health (`health` given by the level, else clamp(body mass ×
  0.5, 50, 1000)). Per tick: welder `0.425 × dt` = 0.007083334, plasma cutter `5 × dt` =
  0.083333336; a 50-health wall breaks after **7059** welder ticks (117.65 s) or **601**
  cutter ticks (10.02 s) of continuous hits. Non-destructible cells match no case → false
  (the multi-hit walk goes on through level rock).
- A level object whose prefab takes level wall damage: `AddDamage(−levelwallfixamount, dt,
  tool item)` (level object spec, later) → true. **dt is not applied to the health**: the
  object loses the full `|levelwallfixamount|` per call (dt only reaches its OnBroken
  effects), so a plasma cutter removes 5 health per tick (300/s), a welder 0.425 per tick.
  Nothing happens once its health is ≤ 0; multiplayer clients change nothing.

### 7.3 Characters and limbs

- **Character collider**: removed → false. Last damage source := the tool. Closest limb
  to the tool's sim position (skipping removed, collision-ignoring, hidden and severed
  limbs). If one exists and `targetforce ≠ 0`: push it with `targetforce` along the unit
  vector tool → limb (world; +Y if the distance² < 0.0001), capped at 10 m/s
  (`physics.md` capped force). Apply `OnUse` then `OnSuccess` on the target (character +
  that limb, §8.1). **[client]** hit-character emitters. True.
- **Limb**: its character missing or removed → false. Push the limb itself as above.
  Last damage source := the tool. `OnUse`, `OnSuccess` with the limb and its character.
  **[client]** emitters. True.

Afflictions (burns, burning reduction, radiation) and severing come only from the status
effects (`status-effects.md` §7, §11.5); `limbfixamount` is not supported (§2.1). Per
successful tick (dt = f32(1/60)) on the hit limb, before the limb's own and worn damage
modifiers (`character-health.md` §5.5): welder burn `2.5 × dt` = **0.041666668**, plasma
cutter burn `4 × dt` = **0.06666667** (severing: `status-effects.md`). dos does not
scale these; it only gates the call (§4.3 step 3) and the self-hit limbs (§4.4).
The hit limb or character may be the **user's own** (§7.6): nothing in this section or in
§8.1 compares the target with the user.

### 7.4 Items (doors, damageable items, level resources)

The owner may be an item, a holdable or an item's trigger component; resolve it to the item.
1. `hititems` false, or the item is not interactable for the user (`interaction.md` §3.2;
   no user → not non-interactable) → false.
2. Remember the door's weld amount (0 without a door) and the item's condition.
3. **Level resource**: the item has an attached `LevelResource` with required items, and
   the tool matches its "Equipped" requirement (vanilla: tag `cuttingequipment`) or the user
   has the required items (no message) → deattach timer += `dt × deattachspeed × (1 + user
   stat RepairToolDeattachTimeMultiplier, 0 without user) × (1 + quality modifier)`
   (`level-resources.md` §9.2); **[client]** detach bar (§9.3) and hit-item emitters; →
   **true**. (Normal hit effects are skipped.)
4. Prefab `damagedbyrepairtools` (vanilla: all doors, hatches, duct blocks, alien doors,
   crates, eggs, torpedoes, … — 71 prefabs):
   1. condition ≤ 0 → false, unless `hitbrokendoors` and the item has a door;
   2. highlight the item this frame (`interaction.md` §4.7);
   3. `OnUse` then `OnSuccess` effects on the target (§8.1: all property objects of the
      item: item + components);
   4. the item has a body and `targetforce ≠ 0` → push it like a limb (§7.3);
   5. **[client]** item progress bar (§9.2) and hit-item emitters.
5. Every component of the item that reacts to repair-tool damage (vanilla: `Door`) is
   told: damage = (condition before − condition now) + (weld now − weld before). Door:
   crew AI "structure damaged" reaction with that amount and the user (`doors.md` §14) —
   welding a door shut counts as damage.
6. Return `damagedbyrepairtools`. (Items without the flag are hit — they stop single-hit
   rays — but get no effects and do not count in multi-hit bookkeeping.)

Submarine machines (pumps, engines, junction boxes, batteries, the reactor, oxygen
generators, monitors, fabricators) have no `damagedbyrepairtools` in the 1.15.40.0
install, so a welder or cutter ray neither repairs nor damages them; it only stops on
them. Machine condition is restored solely through their `Repairable` component
(`repair.md` §7), where the wrench or screwdriver is a **required item** held during the
repair (its `addedrepairspeedmultiplier` shortens the fix duration, `repair.md` §7.3),
not a `RepairTool` in use. Nothing in this component reads or writes the `Repairable`
state (deterioration delay, stress, fixer).

### 7.5 Ballast flora

A flora branch body: the flora takes `firedamage × dt` of fire-type damage to that branch
from the user (`ballast-flora.md` §10.1, §10.3). Returns false.

### 7.6 Damage to the wielder

Nothing in the tool protects its user beyond the ignore list of §4.4. A wielder is hurt by
their own tool in exactly these ways:

1. **Own limbs in the ray (skill below the requirement).** Needs, in the same call: a
   successful roll (§4.3 step 3, probability `min(1, 2·dos)`), the limb left out of the
   ignore list (separate draw per limb, probability `1 − 2·dos`), and the limb's fixture on
   the ray: the segment from the barrel start (§4.4) crosses it within `range`, or the
   start lies inside it (the allow-inside query of §5.1/§5.2 reports it at fraction 0). Both
   draws are unsynced `U(0, 0.5)` and independent. So self-hits happen only for
   `0 < dos < 0.5`; with dos ≥ 0.5 never (all limbs ignored), with dos ≤ 0 practically never
   (every roll fails). Vanilla welder and plasma cutter require `mechanical` 50, so
   `dos = (mechanical + 50) / 200`: a user with mechanical 20 (dos 0.35) succeeds 70 % of
   ticks and leaves each limb in the ray 30 % of ticks; mechanical 0 → 50 % / 50 %;
   mechanical 49 → 99 % / 1 %; mechanical ≥ 50 → no self-hits.
   - Geometry: the ray starts at the barrel tip and points away from the holder, so with a
     level aim no own limb lies on it. Own limbs reach the ray when the tool is aimed steeply
     at the holder's own body, typically down at the floor or a hatch near the feet (legs
     and feet ahead of the barrel), or when the barrel start ends inside one of the
     holder's limbs. Which limbs depends on the hold pose (`handheld-weapons.md`); exact
     poses are UNVERIFIED (§20 item 6).
   - Order in the multi-hit walk (§6.3): an own limb is an ordinary limb body. One hit per
     character per pass, so at most one own limb per pass (the nearest one left in the
     ray). A wall or item hit before the limb stops the walk at the limb (type change), so
     a wall between the barrel and the legs shields them; an own limb before a wall does
     not stop the wall repair (the limb kind is neither item nor structure).
   - Effect per self-hit (§7.3 limb case with the user's own character): `OnUse` then
     `OnSuccess` per hit with the own limb as the `Limb` target. Welder: burn `2.5 × dt` =
     0.041666668 on that limb; plasma cutter: burn `4 × dt` = 0.06666667 and the sever chance
     0.005 of that effect (`status-effects.md` §11.5); both before the limb's damage
     modifiers. The own limb is pushed away from the tool with `targetforce` (10, capped at
     10 m/s), the last damage source becomes the tool, and **[client]** the hit-character
     emitters (`fleshsmoke`) play on the own body. The attacker of these afflictions is the
     user themself.
   - Outside a submarine the character pre-pick of §4.5 uses the same ignore list; it only
     runs in single-hit mode, so it does not matter for the welder and the cutter.
2. **`Character`-target effects.** In the generic path (§8.1: `OnFailure`, generic
   `OnUse`) and in the per-hit path a `Character` target is always the **user**, whatever
   was hit. Vanilla welder and plasma cutter have none. The flamers do: OnFailure, limbs
   LeftHand/RightHand, burn 7.5 at probability 0.5 (+5 with incendium) (§3.2), so an
   unskilled flamer user burns their hands on failed ticks (with dos ≤ 0 on every tick).
3. **Wrong tank explosions** (§3.2, §13), independent of skill and of the roll (the
   generic `OnUse` runs on failed ticks too): welder with an oxygen or oxygenite tank;
   plasma cutter with a welding fuel or incendium tank; flamer with an oxygen tank. One
   second after the use the explosion goes off at the tank, i.e. in the holder's hand.
   It has no `ignoreuser`, so the holder is inside its range (150 px) at about distance 0
   and takes its burn and stun as any character there (`attacks-and-explosions.md`:
   distance falloff, cover, limb distribution), attacker = the user. The cutter's
   incendium explosion also applies fire effects to items within half its range
   (`OnFire` status effects, e.g. other tanks); it does not create a fire source.
4. **Fires.** The welder and the plasma cutter have `fireprobability` 0 and never start
   fires (their `firedamage` only extinguishes, §6.5). Only the flamers start fires
   (§6.7, 0.9 × the hit fraction ahead of the barrel), which burn whoever stands in them,
   the user included (`fire.md`).

Nothing else hurts the wielder: for a skilled user the per-hit `UseTarget` and `Limb`
effects, the target force and the hit-character emitters reach only what the ray hit, which
is never the user's own body.

---

## 8. Status effects

### 8.1 Target sets per action type

| Type | Where applied | Targets |
|---|---|---|
| `OnFailure` | §4.3 steps 3–5, generic item-component path (`status-effects.md` §4.2) | character = user; no use target |
| `OnUse` (generic) | §4.2 step 4 on success; §4.3 step 6 on failure | character = user, user = user, no use target, no limb |
| `OnUse` (on target) | §7.1, §7.3, §7.4, per hit body | see below |
| `OnSuccess` | §7.1, §7.3, §7.4, per hit body, right after OnUse | see below |

Per-hit application (each effect of the type, in declaration order; then the turret ammo's
hit effects of the same type): the effect's user := the tool user, or the turret's user;
then exactly **one** target set, the first that applies:
1. the effect targets `UseTarget`: the hit item's property objects (`status-effects.md`
   §4.11), plus the hit structure, plus the hit character (whichever exist);
2. else it targets `Character`: the **user** (the wielder, not the victim);
3. else it targets `Limb`: the hit limb (none for walls and items; an empty slot is
   skipped);
4. else nothing (e.g. `Contained`, `This`, `Hull` effects are never applied per hit).
The list is then applied through the list entry (`status-effects.md` §5.2) with the tool as
entity, so target identifiers filter by validity (§4.8 there: `weldable`/`item` select items
by tag; a structure is valid only for none/`structure`/its identifier).

Consequences:
- OnUse effects with `UseTarget`, `Character` or `Limb` run **twice** per tick for a held
  tool that hits something: once in the generic path (no use target, so a `UseTarget` effect
  without identifiers applies to an empty list) and once per hit. Effects targeting
  `Character` thus hit the wielder twice. Vanilla has no such OnUse effect; reproduce anyway.
- `OnSuccess` effects run only per hit, i.e. only when the roll succeeded **and** something
  fixable was hit.
- Per-second rates use dt (the use call's dt) unless `disabledeltatime`.

### 8.2 Order inside one successful call

Ray, passes (each hit: OnUse, OnSuccess, bars/emitters, the target's own change),
extinguishing, gardening, fire chance, barrel emitters; then (back in §4.2) the OnUse sound
and generic OnUse effects (fuel), then the on-used event. So within a tick the target
changes before the fuel drains; a tank that empties this tick still allowed this tick's use.

---

## 9. Progress values for the HUD (`character-hud.md` §10.4)

All bars are **[client]** requests on a character; requests for anyone but the controlled
character are ignored (so only the wielder sees them), except §9.3.

### 9.1 Wall section

Requested by the user on every wall fix (§7.1 step 6), **before** this call's damage change:
- key: structure entity id × 1000 + section index (unique per section);
- position: the section's position (`wall-damage.md` §3.5) + the submarine's draw position;
- progress: inverse-lerp(prefab `minhealth`, the wall's max health — the instance's saved
  `MaxHealth`, 100 when the attribute is absent, never the prefab `health`
  (`wall-damage.md` §3.4) —, max health − section
  damage) = `(maxHealth − damage − minHealth) / (maxHealth − minHealth)`, clamped by the bar;
- colours `gui.Red` → `gui.Green`; no text; size 60 × 20.
Shown also for damaging tools (plasma cutter: the bar falls) and for a fully repaired
section (stays at 1 while the user keeps welding it).

Scope (settled from the reference, 2026-12-21):
- This is the **only** wall durability bar in the game. Walls damaged by explosions,
  attacks, projectiles, impacts, depth or commands get no bar, nor does hovering a damaged
  wall (`character-hud.md` §10.4 "Walls").
- One bar per **section**, not per wall. The neighbour sections repaired by the small-section
  rule (§7.1) change but get **no** bar of their own; only the hit section is requested.
- Requested only after the fixable checks pass (§7.1 steps 1–4): platforms, sections not
  found, walls outside `fixable` or in `<NonFixable>` get no bar. A tick whose success roll
  or environment check fails (§4.3 steps 3–6) casts no ray and requests no bar, so an
  unskilled user's bar is refreshed less often but stays visible (1 s fade). Otherwise it
  does not depend on the degree of success or on whether the damage actually changes.
- The position is in the drawn frame (section position + the sub's **draw** position);
  `character-hud.md` §10.4 stores it relative to the controlled character's sub.

### 9.2 Item

Requested for `damagedbyrepairtools` hits (§7.4 step 4.5). The component remembers one
target and its last value `p` (condition percentage / 100):
- a different target than last time → remember it and its value, **no bar** this call;
- same target, value changed — not "nearly equal" with ε = 0.0001: equal values are
  nearly equal; if either is 0, nearly equal iff `|a − b| < ε`; if `|a| + |b| < ε`, nearly
  equal; else iff `|a − b| / (|a| + |b|) < ε` (relative). The remembered value is updated
  only in this branch, so slow changes accumulate until they pass the test:
  if the item has no door or the door's weld amount ≤ 0 → bar keyed by the item at its draw
  position, progress = new value, colours Red → Green, text `progressbar.cutting` when the
  value fell, else empty; size 60 × 20. Then remember the new value.
So a damaged item shows its bar from the second consecutive hit, and only while its
condition actually changes (welding a weldable door does not change its condition → no item
bar; the door bar §9.4 shows instead).

### 9.3 Level resource detaching

Only when the resource item's prefab has `showhealthbar`, and the controlled character is
the user or can see the tool: a bar on the **controlled** character keyed by the tool
component at the resource's world position, progress = deattach timer / duration, Red →
Green, text `progressbar.deattaching`, default size 100 × 20. (A spectator who sees the tool
also gets it.)

### 9.4 Door weld / cut

Inside each per-hit effect application (§8.1), after the effect ran, with a user: for each
target that is a `Door` component which can be welded and whose item is interactable for the
user, for each property effect of that effect named `stuck`: if the door's weld amount is
now > 0 → bar on the user keyed by the door, at the door item's world position, progress =
weld amount / 100, colours DarkGray × 0.5 → White, text `progressbar.cutting` when the
effect's value is a negative number, else `progressbar.welding`; size 60 × 20; when welding
(not cutting) the hint hook "welding door" (hint spec). Consequences: no bar while the door
is open (the weld setter ignores writes, `doors.md` §6.1) unless it already had a weld
amount; the bar disappears (fades) on the tick the weld reaches 0.

---

## 10. Particles and light **[client]**

Emitter semantics, pooling and limits: `particles.md` §3–§4. Turret ammo may recolour
emitters (`colormultiplier`, by emitter id).

### 10.1 Barrel emitters

After the passes of a successful call: each `<ParticleEmitter>` emits at the world ray start
(px), hull guess = the item's hull, angle = barrelrotation + turret term + (body rotation +
π when facing left, body rotation otherwise; only with a body), particle rotation =
−angle if the particle prefab copies the entity angle, else 0; tracer points from the barrel
(turret firing position, or item world position + `B`) to world start + ray × the last
pass's picked fraction (stale cases of §5.2 included).

### 10.2 Hit emitters

At the picked position (px) + the target's submarine draw position; angle = the barrel
angle + π, rotation = −angle + π; tracer from the barrel to that point. Structure hits
(§7.1), character and limb hits (§7.3), item hits (§7.4 steps 3 and 4.5) — item emitters
only for items matching their identifier/tag list and not their excluded list. Because they
are emitted per call with rate-based emitters, the visible rate follows the tick rate.

### 10.3 Light

The `<LightComponent>` child is on while the tool is active (§4.6): from the first
successful use until 0.1 s after the last one. Failed rolls do not light it. Colour, range,
flicker per tool (§3.2); the flamer's light is offset 150 px forward.

---

## 11. Sounds **[client]**

- The only component sound of vanilla repair tools is the looping `OnUse` sound
  (`world-audio.md` §6): it starts on the first **successful** use (§4.2 step 4) and is
  stopped by the per-update driver on the first item update in which the component was not
  used (`world-audio.md` §6.2, §6.5). So it plays while the trigger is held and uses
  succeed; a failed success roll (§4.3) leaves the component unused for that tick and the
  loop is stopped (faded out) and restarted on the next success — an unskilled user's tool
  stutters. Out of fuel (§4.2 step 2) also stops it. AI direct use (§4.1) plays nothing.
- Vanilla loops: welder `WeldingLoop.ogg` (500 px), plasma cutter `PlasmaCutterLoop.ogg`
  (750), extinguisher `Extinguisher.ogg` (500), flamers `FlameThrowerLoop.ogg` (750),
  ancient weapon `alienweapon.ogg` (1000), guardian beam (800), guardian repair tool
  `WeldingLoop.ogg` (3000), propulsion arm thruster loop (1000), cutting laser firing loop
  (10 000). Loop gain fades in from 0.01 by 0.1 per update.
- **No per-target hit sounds exist**: hitting walls, doors, items or characters plays
  nothing by itself. Wall repairs go through the per-section damage form, which has no sound
  (`wall-damage.md` §4.1); door weld changes and item condition changes by status effects
  play nothing; breach effects, gap water and fire sounds come from their own systems.
- Status-effect sounds: the oxygen/fuel tank explosions (`ExplosionSmall1–3.ogg`, range
  2000) of §3.2 (`status-effects.md` §12.1, `world-audio.md` §7).
- The extinguisher's propulsion and the Molotov-style fires have their own specs.

---

## 12. Holding and aiming (hooks)

`handheld-weapons.md` §2: the tool is a `Holdable` with `controlpose` (vanilla welder,
cutter, extinguisher, flamer), hand slots `RightHand+LeftHand` (welder: also `Any`), aim
position (welder/cutter 60,0; extinguisher 40,−20; flamer 50,0). While Aim is held the hold
function points the item at the cursor; the use runs in the characters stage, before this
tick's animation and physics (`game-loop.md` §2), so §4.4 reads the body rotation and
facing left by the previous tick. Use needs Aim (§2.3), so a tool held without aiming does nothing.
Disabled-by-ranged-weapon and equip rotation rules apply as for weapons.

---

## 13. Fuel and contained items

- **Requirement** (checked by the item use, §4.2 step 2): for each `Contained` rule of the
  component, the tool's own inventory (all its containers) must hold — directly or inside a
  contained item, recursively — an item that matches the rule's identifiers or tags, has
  condition > 0 (rule default `excludebroken` true; `excludefullcondition` false), and passes
  the rule's slot/empty options. No inventory → fails. Welder/flamer: `weldingtoolfuel` or
  `oxygensource` (welding fuel, incendium, oxygen tank, oxygenite tank all qualify); cutter
  the same set; ancient weapon: `alienpowercell`.
- **Consumption**: only through OnUse status effects targeting `Contained` items by
  identifier (§3.2), applied every use call (success §4.2, failure §4.3 step 6) at the use
  dt: welder −1/s on a welding fuel tank (200 s per tank), −0.6/s incendium; plasma cutter
  −1/s on an oxygen source; flamer −25/s (8 s per welding tank) / −10/s; extinguisher −2/s
  on itself. A contained item whose identifier is not listed (welder with an oxygen tank)
  is not drained but may trigger the delayed explosion effect (§3.2).
- An empty tank (condition 0) fails the requirement on the next use; the explosion effects
  set the tank to 0, so the tool stops after exploding.

---

## 14. AI (hooks)

- Leak welding: `ai-objectives.md` §5.8 (reach `range + barrelpos.x + 2 × arm length in
  metres`; aim sweep; door checks — a closed door on the line with weld > 90 is abandoned,
  > 50 not welded; friendly-fire check; 5 s time-out; "leak fixed" when the gap is closed or
  removed and every section damage < 0.1). The direct use skips fuel and contained checks
  (§4.1).
- Extinguishing: `ai-objectives.md` §3.3 (first repair-tool component of the extinguisher;
  the item path also drains the extinguisher and runs the 2nd component).
- Combat: `combatpriority` and medium usability (a tool unusable in the bot's current
  medium scores 0) in weapon choice (`ai-objectives.md` combat section).
- Gardening operation (planters): `growables.md` §9.1 (planter side); bot gardening: AI specs (`growables.md` §25 item 13).
- Door weld/cut damage alerts crew AI (§7.4 step 5); wall damage alerts through
  `wall-damage.md` §5 step 9.

---

## 15. Network and authority

The component has no network messages of its own. Every machine runs the use for the
characters whose inputs it simulates (`interaction.md` §2.2–§2.4); what each side may change:

| Change | Single player / server | MP client |
|---|---|---|
| Wall section damage | yes | no (`wall-damage.md` §4.1; state from structure events) |
| Item condition (status effects) | yes | ignored by the setter (`status-effects.md` §6.5) |
| Door weld amount | yes, welded flag by the setter | value clamped locally, welded flag only from the server's door event (`doors.md` §6.1, §16) |
| Level resource deattach timer | yes (server sends events) | writes ignored (`level-resources.md` §9.2) |
| Fire creation (§6.7) | yes | never |
| Extinguishing | yes, removal at w < 1 | shrinks locally, cannot remove (`fire.md` §6.2) |
| Afflictions, severing | per `status-effects.md` (authority rules there) | per that spec |
| Pushes (target force) | yes | local physics, corrected by body sync (`physics-body-net.md`) |
| Karma (extinguishing, wall damage) | server | — |
| Bars, particles, sounds, light, hints | — | client only |

Server input: a remote player's Shoot/Aim states arrive with the character input
(`interaction.md` §2.3); the server runs the use from those states.

---

## 16. Tick placement (Abyssal `TickSet`)

- Character-driven and AI-driven use: `TickSet::Characters` (character `Control` / AI
  update, `interaction.md` §15). This is before the map-entity stage, so in one tick a fire
  is extinguished **before** it grows, and a wall repaired before the hull/gap update reads
  it.
- Active timer, engine-parent use, turret use, sounds driver: `TickSet::Items`.
- Delayed effects (tank explosions): status-effect delay list (`status-effects.md` §9).

---

## 17. Edge cases and quirks (reproduce)

1. **Fix amount not × dt**: walls are repaired per call, not per second (§7.1).
2. **Neighbour sections** get the same amount with no attacker; end sections always join
   their inner neighbour (§7.1 step 10, `wall-damage.md` §13 item 11).
3. **Double repair on walls with a hole**: a wall with at least one hole has the full-rect
   RepairableWall body over its normal run bodies. A multi-hit tool without
   `repairthroughholes` (welder) hits both bodies at the same spot when aimed at an intact
   or damaged (non-hole) section: two fixes per call, twice the speed, two skill gains, two
   bar updates. A hole section is covered only by the RepairableWall body → one fix.
   Tools with `repairthroughholes` (cutter, alien, flamers) ignore the RepairableWall body.
4. **Clumsy self-hits**: limbs of a low-skill user (0 < dos < 0.5) may stay in the ray
   (§4.4) — a welder or cutter burns its own unskilled user's limbs that cross the ray, a
   skilled user (dos ≥ 0.5) never (§7.6).
5. **Stale last pick** (§5.2): in multi-hit mode the starting `lastFraction` is the fraction
   of the last reported fixture, or of whatever the previous pick in the game left when
   nothing is hit; it drives the barrel tracer end and the flamer's fire position. Abyssal
   keeps the last-pick state as a simulation resource written by every pick query.
6. **Level rock does not stop multi-hit rays** (non-destructible cells return false, §7.2),
   but the walk still ends at structures/items by the type rules.
7. **Extinguisher through doors**: its first component has `hititems = false`, so door
   bodies are filtered out of its single-hit ray; it sprays through closed doors and hatches
   and puts out fires on the other side (sampling finds the other hull). Walls stop it.
8. **Fuel drains on failure** (§4.3 step 6); the OnUse sound does not play then.
9. **Two OnFailure runs** in one call when both the roll and the environment fail.
10. **Flamer self-toggle** of `usablein` through hull oxygen (§3.2) and permanent incendium
    values until reload (properties are not saved).
11. **Items without `damagedbyrepairtools`** block single-hit rays but receive nothing.
12. **Not-fixable walls** return "handled" (§7.1 step 3) and so end a multi-hit walk at the
    next body of another kind; **non-fixable** walls (`<NonFixable>` by identifier or tag)
    return "not handled": `lastType` and `lastFraction` stay as they were, so a welder
    aimed through a thalamus wall goes on and can repair a wall behind it (the overlap
    distance test applies only after a handled wall).
13. **User-less wall repair** skips the outside-leak talent (original would throw; no
    vanilla case).
14. **Sort ties** (§5.2 step 4): Abyssal sorts stably; the original's introsort may order
    exact-equal distances differently only in lists longer than 16 entries — may differ.
15. **Cutting a welded door** loses weld both from the `Stuck` effect and from the
    condition effect (the weld absorbs condition loss, `Item` condition setter): plasma
    cutter −20 − 15 = −35 per second while welded (§18.2). When a condition drop ends the
    weld in the same change, the condition falls by `2d − weld before` (the original
    subtracts the reduction instead of adding it back; reproduce).
16. **Welding an open door** does nothing (setter ignores writes); welding a broken door
    needs `hitbrokendoors` in single-hit mode; multi-hit tools still reach it (its body is a
    sensor, `doors.md` §7) but §7.4 step 4.1 refuses condition-0 items without
    `hitbrokendoors`.
17. Outside a submarine nothing is extinguished and no fire is started (no hull).
18. **Level objects ignore dt** (§7.2): destructible level walls take
    `levelwallfixamount × dt` per call, level objects the full amount per call (60× more
    per second for the same attribute). Neither uses dos, stats or quality.

---

## 18. Worked examples (Humpback, `Content/Submarines/Humpback.sub`)

dt = f32(1/60) = 0.016666668. All values from f32 simulation of the rules above.

### 18.1 Welding a breached shell wall back to full

Wall: `shella0deg`, structure id **90**, rect `-352,-454,1091,96`, `MaxHealth 200` (the
instance attribute saved in the `.sub`; that is the wall's max health — the prefab `health`
is not used, `wall-damage.md` §3.4), flipped Y, 12 sections, `minhealth` 0 (`wall-damage.md` §14.1). A hammerhead bite left
sections 1–5 at damage 90 (ratio 0.45, gap open 0.2042, no holes).

Engineer with mechanical 60, welder (requires mechanical 50), welding fuel tank, standing in
the hull above, aiming at section 3 (centre (−16, −502)), no talents, quality 0:
- dos = ((60 − 50) + 100) / 200 = **0.55** → the roll never fails; spread 0.
- Ray: 150 px from the barrel (35,12 rotated with the aim); multi-hit; the first wall body is
  the wall's run body (no hole → no RepairableWall body); `lastType` := structure; nothing
  else within 100 px.
- Per tick: fix = 2.0 × 0.55 = 1.1 (f32 1.1) to section 3 only (neighbours are 96 px long,
  section 3 is not 1 or 10). Sections 2 and 4 are untouched — the welder must be swept.
- Bar key 90 × 1000 + 3 = **90003**, at section 3's position + sub draw position; first
  request shows (200 − 90)/200 = **0.55**, each later request shows the value before that
  tick's repair.
- Gap removed when damage < 20: after **64** ticks (damage 19.6, 1.07 s); section 3 back to
  0 after **82** ticks (1.37 s; the last call clamps −0.2 to 0); the 83rd tick shows the bar
  at 1.0.
- Mechanical skill: `0.1 × 90 = 9.0` points before the skill system's own scaling
  (`wall-damage.md` §5 step 9, `character-info.md`).
- Fuel: 82 ticks × 1/60 = 1.37 condition from the 200 of the tank.
- With dos 1 (skill 100 vs required 50 gives 0.75; dos 1 needs skill 150): 45 ticks.
- Whole wall: sections 1, 2, 4, 5 the same (sections 1 and the end rule: targeting section
  1 also repairs section 0, which is undamaged → clamped, no change).
- If the third bite had made sections 1–5 holes (damage 200): aiming at hole section 3,
  the first tick hits only the RepairableWall body → one fix (200 → 198.9); that fix ends
  the hole, the rebuild gives section 3 its own run body again, and while any other
  section of the wall is still a hole the RepairableWall body stays, so from the second
  tick both bodies are hit (§17 item 3): 2.2 per tick → section 3 reaches 0 on tick **92**
  (1.53 s), not 182. Aiming at a non-hole section (e.g. 0 or 6) of that wall double-fixes
  it from the first tick.

### 18.2 Welding a door shut and cutting it open

Door: `doorwbuttons` id **265**, rect `460,-120,24,208`, closed, max condition 100 (prefab
`health 100`), tags `door,weldable`, `damagedbyrepairtools`.

**Welding** (welder, dos ≥ 0.5, aiming at the door): multi-hit, first body = the door body
(Wall category, owner = the door item) → §7.4: not a level resource; damaged by repair
tools; OnUse (none per hit) and OnSuccess: `Stuck +5 × dt` on the door (the `item` condition
effect is filtered out by `neq weldable`), limb burn has no limb. After the door, the walk
stops at the next body of another type (wall behind) — `lastType` = item.
- Weld amount: 0 → ≥ 99 after **1188** ticks (19.8 s) → welded flag set (`doors.md` §6.1);
  door bar "progressbar.welding", DarkGray×0.5 → White, from 0.0008 on the first tick.
- Item bar: none (condition unchanged). AI reaction: damage 5 × dt per tick (weld delta).
- Fuel: 19.8 condition.

**Cutting** (plasma cutter, oxygen tank, dos ≥ 0.5) from weld 100, condition 100: per tick
the `Stuck −20 × dt` effect, then the `Condition −15 × dt` effect, absorbed by the weld while
welded.
- Ticks 1–171: weld falls by 0.3333 + 0.25 per tick; door bar "progressbar.cutting"
  (stuck/100), condition stays 100.
- Tick **172** (2.87 s): the `Stuck` effect reaches 0 → welded flag cleared; the condition
  effect now damages normally: condition 99.75. The door bar is not requested (weld 0).
- The item bar appears on that same tick **172**: the door became the remembered target on
  tick 1 with value 1.0, the value stayed 1.0 through tick 171 (unchanged, so the baseline
  was never replaced), and on tick 172 the bar request runs after this call's effects, sees
  0.9975 ≠ 1.0 (relative difference 0.00125 > 0.0001) and a weld amount of 0 → bar
  "progressbar.cutting", Red → Green, 0.9975, then 0.995, …; the door breaks (condition 0, opens per `doors.md` §7) at tick
  **571** (9.52 s) if the user keeps cutting.
- Compare `doors.md` §6.1's table (300 ticks), which ignores the condition effect (§20).

### 18.3 Extinguishing a fire

Hull **571** (central access passage, rect `-704,184,448,256`, floor y −72), extinguisher
437 from its bracket. A fire of width 100 px on the floor at x ≈ −600, hull oxygen ≥ 20 %
(g = 1). The user aims at it from ~250 px away.
- Two components used per tick; the first (range 500, single-hit, items and characters
  ignored) hits the floor/wall; samples every 50 px along the ray up to the hit; the fire's
  box (x ± 100 px around its span, from its base up to max(hull top, top + flame height 300))
  contains at least one sample → collected once.
- Per tick: extinguish `60 × dt = 1.0` px, then (hull update, same tick) growth +0.3333:
  net −0.6667 px/tick (−40 px/s). The fire is removed (w < 1) on tick **149** (2.48 s).
- Extinguisher condition −2/s → −4.97 over the run (100 → 95.03). The second component
  reduces `burning` by 15/s on a character in its ray (none here).
- A 400-px fire takes 599 ticks (9.98 s, `fire.md` §18.3).

---

### 18.4 Damaging items and level walls

dt = f32(1/60), dos ≥ 0.5 (no failed rolls), continuous hits, condition setter of
`repair.md` §1.2:
- Plasma cutter on `aliengenerator_new` (health 300, `damagedbyrepairtools`, not
  `weldable`): OnSuccess `Condition −15/s` → 0.25 per tick → broken on tick **1200**
  (20 s).
- Welder on `crawleregg` (health 20, not `weldable`): `Condition −3/s` (the `neq weldable`
  effect) → 0.050000004 per tick → 0 on tick **401** (6.68 s; the `f32` step is a hair
  above 0.05).
- Plasma cutter on a destructible level wall of max health 50 → **601** ticks; on a
  level object of health 50 → **10** ticks (5 per call, §7.2).
- Flamer fire chance (§6.7): `U(0, 1) < 0.1 × dt` = 0.0016666668 per pass → one fire per
  600 passes on average (10 s of spraying inside a sub; incendium 0.35/s → ≈ 2.9 s).

## 19. Test plan

Unit tests with hand-written fixtures (tool prefabs written from scratch, tiny walls/doors,
no install data), deterministic RNG injected for the unsynced draws:

1. Attribute defaults and parsing (§2.1), `limbfixamount` and `<Fixable name>` load errors,
   `<NonFixable>` by identifier and tag, require-aim default true, shootable flag.
2. dos formula: no skills → 1; skill − required averages; unclamped; no character → 0.5.
3. Success roll boundary (draw equal to dos passes), OnFailure twice (roll + environment),
   failure path drains fuel and returns not used; no sound/active state.
4. Environment: in water / air for `Air`, `Water`, `Both`, `None`.
5. Ray set-up: barrel transform with facing, rotation, turret term; obstacle between
   shoulder and barrel; hull correction with and without an open gap, start in no hull (no correction); spread lerp; ignored
   limbs by the per-limb draw.
6. Pick queries: closest-hit clipping, inside-fixture case, all-hits ordering, stale last
   pick, plain Item fixtures never picked, platform exclusion, category subset/superset rule.
7. Multi-hit walk: stop after wall/door on type change; `repairmultiplewalls` false stops
   before acting; overlap distance; `repairthroughwalls`; one hit per character; duplicate
   bodies; the double-repair case of §17.3.
8. Single-hit filter: gaps, `hititems`, broken items vs `hitbrokendoors`, ownerless bodies,
   `maxFraction` outside subs.
9. Wall fix: fixable/non-fixable/platform/section −1, stat and quality multipliers by sign,
   turret ammo multiplier, neighbour rule incl. ends, attacker only on the main section,
   outside-leak talent trigger, bar value before the change. Max health from the wall
   instance's `MaxHealth` (fixture walls whose `MaxHealth` differs from the prefab
   `health`, and one without the attribute → 100), also in the bar value.
10. Items: level resource path short-circuits; `damagedbyrepairtools` false returns false;
    target force; item bar appears from the second hit and only on change; door bar text by
    sign; weld delta passed to the AI hook.
11. Status-effect target sets (§8.1) incl. Character → wielder and the double OnUse.
11a. Damage to the wielder (§7.6), fixed seeds: the ray aimed down through the user's own
    legs; user with dos 0.35 → over many ticks some ticks burn an own leg/foot (at most one
    own limb per pass), the burn values of §7.3, the own limb pushed; user with dos ≥ 0.5 →
    never; dos ≤ 0 → never (all rolls fail); a wall between the barrel and the legs shields
    them; welder with an oxygen tank and cutter with a welding fuel tank → explosion after
    1 s burns and stuns the holder (also with failed rolls); flamer OnFailure hand burns on
    the user.
12. Extinguish sampling: f32 steps (10 samples at fraction 1), fake fires, once per fire,
    no hull → nothing.
13. Fire chance draw every pass, authority only, position at 0.9 × fraction.
14. Active timer: 6 updates; engine parent use; light child follows.
15. Sounds: loop starts on success, stops on a failed tick, restarts; AI use silent.
16. Worked examples §18.1–§18.4 as golden numbers (64/82 ticks, hole case 92 ticks;
    1188, 172, 571 ticks; 149 ticks; 1200, 401, 601, 10 ticks), the §7.1 quality-3 fix
    1.43, the §7.3 burn values and the §7.2 level-object rule (no dt).

Ignored tests with the install (`ABYSSAL_GAME_DIR`): load every vanilla `RepairTool` (§3)
without errors; values of §3.1; Humpback examples with the real prefabs.

Parity (`crates/abyssal-parity`, running game): see §20.

---

## 20. UNVERIFIED (running game only) and corrections

UNVERIFIED — need the running game (1.15.40.0):
1. The shipped build matches the reference for `RepairTool.cs` (both halves). Check:
   §18.1 timing — weld a hammerhead-damaged Humpback shell section with a 60-mechanical
   engineer and count ticks to the gap closing (64) and to full (82) with a debug overlay of
   section damage.
2. Double repair on a wall with a hole (§17.3). Check: damage a wall so one section is a
   hole, weld an intact-but-damaged section of it and a section of a wall without holes;
   compare damage per tick (2× vs 1×).
3. Welded-door cutting time (§18.2): weld door 265 fully, cut with a plasma cutter, count
   ticks until the door can be opened (expected 172, not 300) and until it breaks (571).
4. Extinguisher through a closed door (§17.7): fire behind a closed Humpback door, spray at
   the door from the other side; expected: the fire shrinks.
5. Sound stutter of an unskilled welder (§11): record the loop with a 0-mechanical character.
6. Self-hit poses (§7.6 item 1): with a character of mechanical 0–40 (e.g. an assistant),
   aim the welder and the plasma cutter at the floor at the character's own feet, straight
   down and at 45°, and at a hatch below; note which limbs get burns (health interface)
   and that none appear with a level aim or with mechanical ≥ 50.

Corrections to other specs found while writing this one (to apply there):
- `doors.md` §6.1: the plasma cutter row (and the alien tools row: −80 − 24 = −104/s while
  welded) must include the condition effect absorbed by the weld; the "weld absorbs damage"
  paragraph must say the condition drops by `2d − previous weld` (not `d − previous weld`)
  when the weld ends inside that drop.
- `character-hud.md` §10.4: item row progress = condition percentage / 100 from the second
  consecutive hit on the same item, only on change, text `progressbar.cutting` when
  decreasing else empty; wall row uses the value before the repair; detach row is requested
  on the controlled character (also for spectators who see the tool) and only for
  `showhealthbar` prefabs; door row shown only while the weld amount > 0 after the effect.
- `fire.md` §15: extinguishing and repair-tool fire starts by held tools run in
  `TickSet::Characters` (character `Control`), not `TickSet::Items`; only engine/turret
  driven tools run in `Items`. §6.2: mention the f32 sampling gives 10 samples at fraction 1
  and that the extinguisher ray passes doors (§17.7).
- `interaction.md` §10.3: the `RepairTool` row points to this spec.

---

## 21. Decisions for the user

None.

---

## 22. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/RepairTool.cs`
  (status stays `studying` until implemented; append): "Full component spec: data, use
  cycle (success roll U(0,0.5) > dos, environment, failure path drains fuel), barrel/hull
  ray set-up, coordinate spaces, multi-hit walk and single-hit filter, FixBody per target
  (walls, level walls/objects, characters/limbs with target force, items: level resources,
  damagedbyrepairtools, door weld reaction; ballast flora), per-hit status-effect target
  sets, door weld bar, extinguishing and fire chance, active timer and engine parent, AI
  hooks, authority table. (spec: docs/specs/repair-tool.md)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/RepairTool.cs`: status
  `todo → studying`, source `reference`, notes: "Barrel and hit emitters, wall section bar
  (key id×1000+section, value before repair), item bar (second hit, on change, cutting text),
  turret ammo emitter colours. (spec: docs/specs/repair-tool.md §9, §10)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs` (append): "PickBody /
  PickBodies rules: inside-fixture query, all-hits list with per-fixture distances and the
  never-updated closest fraction (last pick = last reported fixture, stale when empty),
  fixture filter (no plain Item fixtures, category subset/superset, platforms). (spec:
  docs/specs/repair-tool.md §5)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs` (append): "Use/UseItemComponent
  order (contained check, use, sound, OnUse effects, on-used event); InWater rule; condition
  setter weld absorption subtracts the reduction (2d − weld). (spec:
  docs/specs/repair-tool.md §4.2, §4.3, §17)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/RelatedItem.cs` (append): "Contained
  requirement searches contained items recursively, excludebroken default true. (spec:
  docs/specs/repair-tool.md §13)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Door.cs` (append): "Repair-tool
  damage reaction = condition loss + weld gain → crew AI structure-damaged. (spec:
  docs/specs/repair-tool.md §7.4)"
- `Libraries/Farseer Physics Engine 3.5/Collision/DynamicTree.cs` (append, if an entry
  exists): "Ray cast category pre-filter (mask & fixture categories ≠ 0) used by game picks.
  (spec: docs/specs/repair-tool.md §5.3)"

---

## 23. Implementation status (Abyssal)

Level resources and their detach bar (§7.4 step 3, §9.3): `sim/level_items.rs` (2026-12-22).

Code: `crates/abyssal-content/src/prefabs/repair_tool.rs` (data, §2),
`crates/abyssal-sim/src/sim/repair_tool/` (`mod.rs` use cycle, active timer, events;
`ray.rs` frame, environment, barrel, obstacle, hull correction, spread, ignored limbs;
`pick.rs` the two queries, fixture filter and the last-pick resource; `pass.rs` spaces,
multi-hit walk, single hit, sever wake-up, extinguishing, fire chance; `fix.rs` `FixBody`,
per-hit effect target sets, HUD bars), `crates/abyssal/src/view/repair_tools.rs` (barrel and
hit emitters, the light child). Call sites: `interaction/usage.rs` (character use,
`TickSet::Characters`), `weapons/item_use.rs` (use without a character), the active timer
in `TickSet::Items`. The `OnUse` loop is played by the world audio from the `Used`
interaction event (`view/audio/mod.rs`). Tests: `sim/repair_tool/tests.rs` (picks, filter,
barrel offset, hull edge intersection, active timer, extinguish sampling, bar comparison,
§7/§18 f32 numbers) and `crates/abyssal-sim/tests/repair_tools.rs` (§18.1 64/82 ticks and the
first bar 0.55, the §17.3 hole case 92 ticks, §18.2 1188 / 172 / 571 ticks with the door and
item bars, §18.3 149 ticks, §18.4 egg 401 ticks, extinguisher through doors but not walls,
failed rolls draining fuel and stuttering `Used`, no fuel, active timer 7 updates, cutter burns
a character, flamer fire chance, §8.1 `Character` effects twice on the wielder,
`<NonFixable>` tags).

Also changed with this spec: the item condition written by status effects goes through the
door's weld absorption (`effects/props.rs`, §17 item 15); doors break and repair
(`doors.md` §7.1–§7.3: sensor body, gap open 1, closed; enabled again above 50 %).

Level walls and level objects (§7.2) take a tool's damage since 2026-12-22 (`fix.rs`, one wall per hit).

Hooks (their systems do not exist yet):
turret-mounted tools (barrel, ammo multiplier and colours, §4.7), engine parents (§4.6), AI
direct use (§4.1 item 2), karma, the hint
"welding door" and the AI door reaction (reported as `RepairToolEvent`s), last damage source
of hit characters, the requirement message of a missing fuel tank, item highlight (§7.4
step 4.2), gaps/trigger components/ruin rooms/vine tiles in the custom filters (no such
bodies exist). The "can be welded" door flag is taken as true.

Spec points settled after implementation (2026-12-20, from the reference): the item bar of
§18.2 appears on tick **172** (§18.2 corrected; the code already does this); the §4.4 hull
correction applies only when the lookup finds a different existing hull, never when the
start is in no hull (spec clarified; the code already does this); wall max health is the
instance's saved `MaxHealth` (default 100), never the prefab `health` (§9.1, §18.1, §19
say so). No code change needed.

Settled 2026-12-21 (report "you can take damage from your own plasma cutter or welding
tool"): the original hurts the wielder in four ways, now in §7.6: own limbs left in the ray
when skill is below the requirement (0 < dos < 0.5, never at dos ≥ 0.5), `Character`
effects (flamer hand burns on failure), wrong-tank explosions at the holder's hand (any
skill), and flamer fires. `ray.rs` builds the ignore list as §4.4 says and the passes do not
skip the user, so no code change is known to be needed. To check in code (tests §19
item 11a): (1) a self-hit test with an unskilled user aiming at their own legs: the legs
must be on the ray in the hold pose and the own limb must reach `fix.rs` (a test with a
mechanic-level user, dos ≥ 0.5, correctly shows no self-damage); (2) the delayed
wrong-tank explosion of a held tool damages its holder (`weapons/explosion.rs` skips the
attacker only with `ignoreuser`).

HUD bars (§9, checked 2026-12-21 after a report that wall bars never show in game): the
simulation side is correct — `fix_wall` requests a `ProgressKey::WallSection` bar on every
wall hit before the damage change, with the §9.1 progress, 60 × 20 (covered by
`tests/repair_tools.rs` §18.1 "first bar 0.55"). The bars are lost or misplaced on the
client; the required changes are listed in `character-hud.md` §24 (§10.4 item): shift the
request positions by the viewer's `drift` into the drawn frame, anchor at `(x − w/2,
y + h/2)` with the current size, and keep the parent submarine. The
request's position is the section position plus `sub_origin` (simulation world space);
keep it so and let the client convert it, as for every other bar. No sim change needed.

Abyssal-specific: a submarine's interior bodies live in its hidden frame, which plays the
role of the sub-local frame; the outside border rect of §4.5 is the union of the sub's hull
and wall section rects; a held tool's body rotation and facing are the last placed hold pose.

Follow-up 2026-12-21 (user report: no welding/cutting in game, no wall bars, no self-damage):
on the real Humpback with the viewer's setup and input path the simulation welds door 265
and hatch 395, cuts shell wall 90 and hatch 395 and requests the bars
(`tests/repair_tools_install.rs`, ignored); the missing in-game feedback was the client's
bar placement (fixed per `character-hud.md` §10.4: drawn frame, anchor, parent sub). Self-hits
(§7.6) and the wrong-tank explosion are covered by `tests/repair_tools.rs`
(`an_unskilled_user_burns_their_own_feet`, `a_wrong_tank_explodes_in_the_holders_hand`) and
the ignored `humpback_unskilled_cutter_hits_its_holder`; no simulation change was needed.

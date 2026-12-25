# Sonar: level and session content (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes everything the sonar
display (nav terminal, sonar monitor, handheld sonars) shows from a **level** and from the
**game session**, beyond what `machine-interfaces.md` §7 (MI) and `sonar.md` (SO) already
cover: level walls and cave walls, the level's top and bottom, destructible walls, ice
spires and ice chunks, other submarines in a level (wrecks with the thalamus, outposts,
ruins, beacon stations, enemy subs), creatures (enemy-specific rules on top of MI §7.6),
water currents, ballast-flora spores, the outside-level drift, disruption by level objects,
creatures and explosions, EMP and long-range blips, the mineral scanner, the level and
session markers (start/end locations, caves, missions, PvP opponent, minerals), the
path-finding marker distance, and the nav terminal's level-dependent depth, pressure and
ice-spire warnings. It also defines the **interface this display needs from the level**
(§2), so that it can be implemented when level generation arrives.

Not here: the display frame, controls, ping circles, the blip drawing rule, the own sub
outline, item and character point blips, docking (MI §7.1–§7.7); the marker drawing rule
(MI §7.8); the ping cycle and AI targets (SO); level generation itself (the future
`level-generation.md`; §2 lists what it must provide); mission logic (missions spec, §8.5
lists only what the sonar reads); the autopilot's avoidance that raises the ice-spire flag
(`engine-steering.md` §9.4).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing has been compared with the running game yet (§16).
Every random draw here uses the **unsynced client RNG**; none of it affects the
simulation, the network or saves.

Related: `machine-interfaces.md` §6 (nav terminal, warnings layout), §7 (sonar display);
`sonar.md` (simulation side); `level-resources.md` (clusters, §11 scanner hook);
`ai-core.md` §4.5 (indetectable AI targets), §5 (AI target attributes); `ai-enemy.md`;
`attacks-and-explosions.md` (explosions); `wall-damage.md` (structure orientation, crush
depth); `upgrades.md` (crush depth from walls); `world-audio.md` §13 (pressure sounds);
`engine-steering.md` §9.4 (ice-spire flag), §10 (real-world depth); `texts.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/` (reference only, same licence as the game).

## Sources

- `C/Items/Components/Machines/Sonar.cs` (HUD update: mineral cluster cache, nearby level
  objects, flows, spores, outside-level drift, disruptions, long-range blips, passive
  pings; draw: markers, start/end/cave/PvP/mission/mineral/sub markers; ping: level top
  and bottom lines, level cells, other subs' structures; explosions; offset marker;
  marker distance cache; blip record)
- `S/Items/Components/Machines/Sonar.cs` (directional sector constant and its cosine,
  default range, zoom limits)
- `S/CachedDistance.cs` (marker distance cache, cached offset location)
- `S/Map/Levels/Level.cs` (`GetCells`, grid cell size, cell grid fill, solid-edge flags,
  ice chunks in caves, floating ice chunks, ice spires and their non-solid base edge,
  sea floor, abyss islands, `BottomPos`, `Size`, `GetRealWorldDepth`,
  `RealWorldCrushDepth`, `IsPositionAboveLevel`, extra and unsynced extra walls, beacon
  station and wreck setup)
- `S/Map/Levels/LevelData.cs` (`RealWorldCrushDepth`, `CrushDepth`)
- `S/Map/Levels/LevelWall.cs`, `S/Map/Levels/DestructibleLevelWall.cs` (cells, solid
  edges, translation of moving walls, damaging flag, destructible flag, destroyed flag)
- `S/ProcGen/VoronoiElements.cs` (cell site, translation, centre, edge solid flag,
  outward normal, AABB test)
- `S/Map/Levels/LevelObjects/LevelObject.cs`, `C/Map/Levels/LevelObjects/LevelObject.cs`
  (`VisibleOnSonar`, `SonarRadius`, active prefab), `S/Map/Levels/LevelObjects/
  LevelObjectManager.cs` (`GetAllObjects` with radius, active prefab switching by
  triggered override), `S/Map/Levels/LevelObjects/LevelObjectPrefab.cs`
  (`SonarDisruption`), `S/Map/Levels/LevelObjects/LevelTrigger.cs` (force, force mode,
  velocity limit, fluctuation, falloff, collider radius, infect identifier, water flow
  velocity)
- `S/Characters/AI/AITarget.cs` (sonar label and icon, sonar disruption, on-sonar
  multiplier, indetectable, sector test), `S/Map/Entity.cs` (entity indetectable),
  `S/Characters/Character.cs` (AI target created without attributes; sight and sound
  range updates), `S/Characters/Params/CharacterParams.cs` (`HideInSonar`,
  `SonarDisruption`, `DistantSonarRange`)
- `S/Map/Submarine.cs` (`ShowSonarMarker`, `MakeWreck`, outpost and ruin setup,
  `IsAboveLevel`, `GetDockedBorders`, `RealWorldDepth`, `RealWorldCrushDepth`,
  `AtDamageDepth`), `S/Map/Outposts/OutpostGenerationParams.cs`
  (`AlwaysShowStructuresOnSonar`, entrance tag), `S/Map/Map/LocationType.cs`
  (`ShowSonarMarker`), `S/Map/MapEntity.cs` (rotation with flipping),
  `S/Map/Structure.cs` (orientation), `S/Items/Components/Door.cs` (door list, open state)
- `S/Characters/AI/Wreck/WreckAI.cs` (thalamus brain, organs, cells)
- `S/Events/Missions/Mission.cs`, `MissionPrefab.cs` (`ShowSonarLabels`, sonar label
  lookup, `sonaricon`) and the `SonarLabels` of `MonsterMission`, `NestMission`,
  `MineralMission`, `SalvageMission`, `BeaconMission`, `ScanMission`,
  `AbandonedOutpostMission`, `EliminateTargetsMission`, `EndMission`,
  `SubmarineEncounterMission` (what each yields; summary only)
- `S/Map/Explosion.cs` (client: explosions registered on every sonar)
- `C/Items/Components/Machines/Steering.cs` (pressure and ice-spire warning texts and
  visibility), `S/Items/Components/Machines/Steering.cs` (pressure warning threshold,
  ice-spire flag, bot voice line)
- `C/Screens/SubEditorScreen.cs` (the submarine test mode creates a game session)
- `L/Utils/MathUtils.cs` (rounding towards zero to a multiple, point rotation),
  `S/Utils/Rand.cs` (random vector of exact length)
- Install (read only): `Content/Items/Command/command.xml` (sonar `<icon>` list,
  `<LineSprite>`), `Content/Items/Tools/tools.xml` (handheld sonar icons, sonar beacon AI
  target), `Content/Characters/*/*.xml` (`hideinsonar`, `distantsonarrange`,
  `sonardisruption`), `Content/Items/Alien/alienitems.xml`,
  `Content/Items/Weapons/weapons.xml`, `Content/Map/Pirates/PirateItems.xml` (AI target
  sonar disruption), `Content/Map/Biomes/*/*Objects.xml` (level-object disruption, force
  and infection triggers), `Content/Map/Thalamus/*.xml`,
  `Content/Map/Outposts/OutpostGenerationParameters.xml`
  (`AlwaysShowStructuresOnSonar`), `Content/Missions.xml` (`sonarlabel`, `sonaricon`),
  `Content/Texts/English/*.xml` (presence of every key in §11)

---

## 1. Conventions

- World positions in display units (px, y up); 100 px = 1 m. "Display" positions: offset
  from the display centre in screen pixels, y down.
- **R** = display radius, **Z** = zoom (1…4), **range** = the sonar's `Range` (unzoomed,
  SO §2), **S** = display scale = R ÷ range × Z (MI §7.1). **T** = transducer centre
  **including** the display offset (MI §7.1, §7.5), unless a rule says otherwise.
- **U(a, b)**: uniform float in [a, b). **RandVector(L)**: a uniformly random direction
  scaled to exactly L. **RandInt(n)**: uniform integer in [0, n) (0 when n ≤ 0).
- **Blip(position, fade, scale, type)**: the blip record of MI §7.6 (size (0.5, 1),
  velocity 0, no rotation, alpha 1 unless set). Blips move by their velocity and age every
  HUD update (MI §7.5) and are drawn by the MI §7.6 drawing rule.
- Everything here runs in the sonar's **HUD update** or **draw**, i.e. only while its
  interface is shown (the item is selected by the controlled character, or a handheld
  sonar is equipped with "draw HUD when equipped"). Nothing accumulates while it is closed.
- "Level" = the loaded level; when there is none, every level rule here is skipped.

---

## 2. What the level must provide (interface)

Level generation is not specced yet. The sonar needs the following, all in world display
units. The names are ours; the rules are what the display depends on.

### 2.1 Bounds and depth

- **LV-1 Size**: level width W and height H. The level's **top** is y = H; positions with
  y > H are "above the level" (above-level subs and AI targets are skipped by several
  rules).
- **LV-2 Bottom**: `BottomPos`, the y of the level's floor (the sea-floor generation
  depth), an integer.
- **LV-3 Real-world depth** of a world y: outside a campaign (−(y − Hp) + 80 000) ÷ 100;
  in a campaign (−(y − Hp) + initial depth of the level data) ÷ 100 (metres;
  `engine-steering.md` §10). **Hp is the generation parameter set's `Height`**, not the
  level height H of LV-1 (H is Hp rounded to the 2000-unit grid, `level-generation.md`
  §2.1), so the two differ by up to 1000 units (10 m) (applied 2026-12-21 from
  `level-generation.md` §32).
- **LV-4 Level crush depth** (metres): max(H ÷ 100, 3500).
- **LV-5 Generating flag**: true while the level is being generated (the mineral cache
  waits for it).

### 2.2 Wall cells

A **cell** is a polygon of solid level wall:

- **site** (a point inside the cell; for cells built from a vertex list, the mean of the
  vertices), **translation** (a world offset; non-zero for moving or relocated walls), and
  **centre** = site + translation;
- an ordered list of **edges**, each with two end points (in untranslated cell
  coordinates) and a **solid** flag (true when the edge faces open water);
- **destructible** flag (cells of destructible walls: ice spires and ice chunks);
- **damaging** flag (cells of walls that damage on touch: ice spires);
- for the steering avoidance only: whether the cell's body is dynamic.

The **outward normal** of an edge with respect to its cell: take d = unit(P1 − P2) and
n = (d.y, −d.x); if n points towards the site (dot(n, unit(edge midpoint − site)) < 0),
use −n. All of it in untranslated coordinates.

**LV-6 Cells near a point** p with search depth k (the sonar uses k = 7; the steering
avoidance uses 4), in this order:

1. **Grid cells.** Every generated wall cell is put in exactly one bucket of a grid of
   2000 × 2000 px squares by its site (floor(site ÷ 2000) per axis, clamped into the
   grid). Collect buckets with x from floor(p.x ÷ 2000) − k to + k and y likewise,
   clamped to the grid, **y outer, x inner**, each bucket's cells in insertion order.
2. **Extra walls**, in creation order:
   - the **sea floor** (one cell per segment between consecutive floor points, each cell
     the quad from the segment extended 2000 px downwards; only the top edge is solid):
     skipped when its top position (the highest sea-floor point) is below p.y − k × 2000;
   - every other extra wall (destructible ice chunks in caves, floating ice chunks, ice
     spires, other level walls): skipped when it is a destructible wall that is
     destroyed; otherwise included only when at least one of its cells has p inside its
     edge bounding box (in untranslated coordinates, p − translation) grown by
     (k + 1) × 1000 on every side.
   An included wall adds all its cells.
3. **Abyss islands**: every island whose area overlaps the square p ± k × 2000 (edges
   touching count) adds all its cells.

Wall cells created from a vertex list (extra walls, islands) have **all edges solid**,
except: the sea-floor quads (top edge only) and an **ice spire's base edge**, the edge
lying on the cave wall it grows from, which the **client** marks non-solid (so the sonar
never draws the base).

Fragments of a destroyed destructible wall are client-only "unsynced" walls and are **not**
in LV-6: they never appear on the sonar.

### 2.3 Level objects and triggers

- **LV-7 Objects near a point** p within radius ρ: every object in a 2000 px object grid
  whose bucket overlaps the square p ± ρ, skipping objects whose prefab hides them when
  broken and whose health ≤ 0. Each object has a world position, a **prefab** and an
  **active prefab** (the prefab, or the override properties of the last trigger, in
  trigger order, that is currently triggered and has overrides), and a list of triggers.
- **Sonar disruption** of a prefab or override: the `sonardisruption` float (default 0,
  editor range 0…10).
- **LV-8 Visible on sonar** (computed once per object on the client): the prefab or any
  of its overrides has disruption > 0, **or** any trigger has (a non-zero force and a force
  mode other than "limit velocity") or a non-empty infection identifier.
  **Sonar radius**: if visible and it has triggers, the largest trigger collider radius ×
  1.5; else 0.
- **LV-9 Trigger** data: world position; **collider radius** (in display units, the
  largest of the body's radius, half width and half height); **force falloff** flag
  (default true); **infection identifier** (ballast flora; empty for most);
  **water flow velocity** (a vector, display units per second):
  - zero when the force is zero or the force mode is "limit velocity";
  - else the trigger's force (already rotated by the trigger's rotation), × 1000 in
    "acceleration" mode, ÷ the fixed step (× 60) in "impulse" mode, unchanged in "force"
    mode; its length clamped to the `forcevelocitylimit` attribute (display units;
    default unlimited); × the trigger's current force fluctuation (1, or a random value in
    [1 − strength, 1] refreshed every fluctuation interval, or 0 during the "global force
    decrease" half-period; synced by the server).

### 2.4 Places and clusters

- **LV-10 Start and end location**: each with a location type flag "show sonar marker"
  (`showsonarmarker`, default true), a display name, an optional **outpost** submarine,
  and an **exit position** (start exit / end exit). The level type (a location connection
  or a location level). Whether the loaded level **is an outpost level**.
- **LV-11 Caves**: list in generation order, each with a start position (integer point)
  and the set of missions that want it shown on the sonar (filled by mineral and nest
  missions).
- **LV-12 Resource clusters**: path points' cluster locations and the abyss cluster
  locations (`level-resources.md` §5), each with its list of resource items.
- **LV-13 Submarines in the level** with their kind (player, wreck, outpost, ruin, beacon
  station, enemy sub), "show sonar marker" flag, team, docked borders, outline (MI §7.4.1),
  outpost generation parameters (`AlwaysShowStructuresOnSonar`, entrance tag) and outpost
  tags.
- Waypoints for path-finding marker distances (§8.8; `ai-pathfinding.md`).

### 2.5 Sub flags set by level generation (derived)

| Sub kind | Show sonar marker | Notes |
|---|---|---|
| Player subs, respawn shuttle | yes | own and connected subs are skipped by MI §7.8 |
| Wreck | **no** (also every sub docked to it) | made a wreck: static, team none |
| Outpost (incl. start/end outposts) | **no** | static, team friendly NPC; docked subs friendly NPC |
| Ruin | **no** | static |
| Beacon station | **no** (also every docked sub) | static, team none |
| Mission-spawned enemy sub (encounter) | **no** (set by the mission) | shown through mission labels instead |
| Any other loaded sub | yes | |

---

## 3. HUD update: level work

### 3.1 Order of the HUD update (complete; level parts in bold)

1. Directional indicator timer, client network send (MI §7.2).
2. Connected subs refreshed every 1 s (MI §7.6).
3. Mouse-wheel zoom.
4. T computed; display offset eased (MI §7.1).
5. Blip aging and movement (MI §7.5).
6. View focusability.
7. **Mineral cluster cache** (§3.2) — only for sonars with the mineral scanner.
8. If the sonar uses transducers and none is connected: **stop here** (no level work,
   no pings, no long-range or passive blips this update).
9. If a level is loaded: **nearby level objects** (§3.3), **currents and spores** (§3.4,
   §3.5), **outside-level drift** (§3.6).
10. Docking zoom steps (MI §7.9).
11. Steer radius coupling, directional drag (MI §7.2, §7.3).
12. Disruption timer and the active pings: for each active ping, **disruptions** (§3.7)
    when due, then the ping's blips (MI §7.6 and §4 here).
13. **Long-range blips** every 10 s (§3.8).
14. If active mode and a current ping exists: stop.
15. Passive pings (MI §7.5; their level part is §4).

### 3.2 Mineral cluster cache

Only when the sonar has the mineral scanner (`HasMineralScanner`, SO §2), a level is
loaded and not generating.

- **Built once per sonar instance**, the first time this step runs (lazily: the first HUD
  update with a loaded level). A new instance (a new round) builds again.
- Contents, in this order:
  1. for every path point, every cluster location (LV-12); then every abyss cluster
     location: kept when its resource list exists and has at least one item that is not
     removed and is tagged `ore`; the **centre** is the mean world position of **all**
     items in the list (computed now, never updated);
  2. if a game session exists: for every mission that is a mineral mission, every group
     of its spawned resources, centre = mean of the group's positions (no `ore` check).
- Later updates (cache present): drop every cluster whose list is missing, empty, or
  holds only missing or removed items. Nothing is ever added later.
- Fixed-quantity resources are not in any cluster location, so they never show
  (`level-resources.md` §11).

### 3.3 Nearby level objects

A timer starts at 0 and counts down by dt; when ≤ 0 (so on the first update): clear the
list, query LV-7 around T with radius **range × Z** and keep the objects that are visible
on sonar (LV-8) and lie strictly within (range + sonar radius) of T (unzoomed range); timer
:= 1 s. The list is in query order.

### 3.4 Currents (water-flow blips)

1. **Gather flows.** For every active ping (each ping repeats the gathering; duplicates
   are ignored), for every nearby object with triggers, for every trigger: f := its water
   flow velocity (LV-9); if |f|² ≥ 1 and the trigger is not yet gathered, gather
   (trigger, f) in order. **No active ping → no flows**: currents show only while an
   active ping is expanding (in practice: in active mode).
2. **Emit**, every HUD update, for each gathered (trigger, f), in gathering order: with
   probability |f| ÷ 1000 (draw U(0, 1) < |f| ÷ 1000):
   - position q := trigger position + RandVector(collider radius × U(0, 1));
   - velocity v := f, plus, for every **other** gathered trigger whose collider circle
     contains q (strictly), its flow, × (1 − distance(q, its position) ÷ its collider
     radius) when that trigger has force falloff;
   - blip: Blip(q, fade U(0.5, 1), scale 1, default type) with velocity v × U(1, 5),
     size (lerp(0.4, 5, |f| ÷ 500), 0.2), rotation atan2(−v.y, v.x) (screen-space angle).
   Not limited to the display, the ping annulus or a directional sector; blips outside
   the display die when drawn (MI §7.6).
3. Worked example: a lava-vent trigger (force (0, 5), acceleration, limit 200, no
   fluctuation): f = (0, 5000) clamped to (0, 200); 20 % chance per update (≈ 12 blips/s
   at 60 Hz); size (2.24, 0.2); velocity (0, 200 … 1000) px/s, drawn pointing up the
   screen.

Vanilla sources of currents (install): hydrothermal vents, lava vents and black smokers
(acceleration triggers in `CommonLevelObjects.xml`, 13 triggers); the 8 "limit velocity"
triggers produce none.

### 3.5 Ballast-flora spores

While gathering flows (§3.4 step 1), for every active ping with world radius
w = range × state ÷ Z: every trigger of a nearby object with a non-empty infection
identifier and distance(T, trigger) < w ÷ 2 is added to a spore list (once per ping, so
twice when two pings qualify). Then every HUD update, for each entry: Blip(trigger
position + RandVector(collider radius × U(0, 1)), fade U(0.1, 0.5), scale 0.5, default
type) with rotation U(−2π, 2π) and velocity RandVector(100). Vanilla: two
`ballastflora`-infecting objects in `CommonLevelObjects.xml` (radius 1500).

### 3.6 Outside-level drift

Every HUD update (no ping needed): drift d := |T.x × 0.001| when T.x < 0; −(T.x − W) ×
0.001 when T.x > W; else 0. If U(0, 100) < |d|: Blip(T + RandVector(U(0, range)), fade
U(0.5, 1), scale 1) with velocity (d × U(50, 100), 0), size (U(0.4, 5), 0.2), rotation 0.
So beyond the level's side edges streaks drift back towards the level, more of them the
farther out (1 % chance per update at 1000 px out).

### 3.7 Disruptions

The disruption list holds (unit direction from the ping source, strength) pairs. It masks
**line blips** (§4, MI §7.6 lines) and **mineral markers** (§8.6) in those directions:
a direction u is disrupted when dot(u, direction) > 1 − strength for any entry.

**Timing.** A timer decreases by dt every HUD update. For each active ping in turn, if the
timer is ≤ 0, the list is rebuilt for that ping with source T and **world radius
w = (R × state ÷ Z) ÷ S = range × state ÷ Z²** (reproduce: the radius shrinks with Z²).
After the ping loop, a timer ≤ 0 is reset to 0.2 s, whether a ping ran or not. When the
passive branch runs
(§3.1 step 15) and there are no active pings, the list is **cleared**.

**Rebuild** (clears the list first; then repeats the following **once per active ping**,
so with n pings each source is added n times, and since every ping rebuilds, the blips are
made n² times):

- **Level objects**: every nearby object (§3.3) whose active prefab has disruption s > 0,
  **with no distance check**: add (unit(object position − T), s) and make disruption
  blips at the object.
- **AI targets**, in list order: strength for blips b := the character params' sonar
  disruption when the target's entity is a **conscious** character, else the AI target's
  own `sonardisruption`; skip if b ≤ 0, the target is indetectable (`ai-core.md` §4.5), or
  its distance from T > w. Add (unit(target − T), **the AI target's own
  `sonardisruption`**) and make disruption blips with strength b.
  - Quirk (reproduce): a character's AI target is created without attributes, so its own
    disruption is 0. Disruptive **creatures** (Jove 1, black Moloch 2) make disruption
    blips but **mask no direction**. Items with an `<AiTarget sonardisruption>` mask.

**Disruption blips** at position P with strength s (capped at 10): with dir := P − T
(not normalised), for i from 0 while i < s × 10: q := P + RandVector(U(0, 8000 × s)); skip
q when dot(q − T, −dir) > 1 − s (unnormalised vectors: in effect, points on the far side of
the ping source are skipped); else Blip(q, fade lerp(0.1, 1.5, min(s, 1)), scale
U(0.2, 1 + s), **Disruption** type).

Consequence (reproduce): a source with strength ≥ 2 masks every direction (1 − s ≤ −1),
so it blanks **all** level-wall and sub-outline blips and all mineral markers while it is
in the list. Vanilla strength-10 AI targets: `fakeexplosion`, `fakeexplosionnodamage`
(alien items), `nuclearaftereffectemitter` (weapons), `dirtybombafteremitter` (pirates);
strength 1: `anomaly` (static, sound range 100 000, labelled); 0.5: one alien item; level
objects: sonar flora (0.7 while triggered, via override), lava vents 0.5.

### 3.8 Long-range blips

A timer counts down by dt; when ≤ 0 (first on the first update): for every character in
list order that is **not** in a hull, enabled, not hidden in sonar (`hideinsonar`,
conscious or not), not unconscious, with `distantsonarrange` D > 0, whose display distance
|(position − T) × S| > R, and whose world distance d from T ≤ D:

- n := int(clamp(mass, 50, 200)) blips; t := unit(position − T);
- each: angle a := U(−0.5, 0.5) rad; b := t rotated by a; c := t rotated by −a;
  Blip(T + b × range × 0.9, fade U(1.9, 2.1), scale U(1, 1.5), **LongRange** type) with
  velocity −c × (floor-to-2000(U(8000, 15000)) − |a² × 10 000|), rotation
  atan2(−c.y, c.x), alpha ((D − d) ÷ D)², size (0.5, 5);
- floor-to-k(x) = the multiple of k obtained by truncating x ÷ k towards zero (so the
  speed term is 8000, 10 000, 12 000 or 14 000).

Then the timer := 10 s. Vanilla `distantsonarrange` 30 000: Charybdis, Endworm,
Cyborgworm.

Quirk (reproduce): the blips start at 0.9 × **range** from T, i.e. at 0.9 × R × Z on the
display. At zoom above 1.11 they start outside the display, are killed when drawn the
same frame (MI §7.6) and never appear (§16 item 1).

---

## 4. Level content in a ping

### 4.1 Order inside one ping (active or passive)

1. Inside a hull with sub-wall detection: the four hull edges only, then stop (MI §7.6).
2. Every loaded sub (MI §7.6 and §5 here).
3. **Level** (only with a loaded level, and when the sonar's item is not in a hull or
   does not detect sub walls): the top line, the bottom line (§4.2), then the wall cells
   (§4.3).
4. Item point blips, then character point blips (MI §7.6).

The ping arguments are as in MI §7.5: an active ping uses source Q = T, radius r = R ×
state ÷ Z, previous radius r₀, range L = range ÷ Z, strength p = 2, not passive; a
passive ping from an AI target uses Q = the target's position, r = sonar sound range × S,
r₀ = 0, L = range, p = 0.5, passive, sector = that target.

### 4.2 Level top and bottom

- **Top**: if H − Q.y < L: a line from (Q.x − L, H) to (Q.x + L, H).
- **Bottom**: if Q.y − bottom < L: a line from (Q.x − L, bottom) to (Q.x + L, bottom).
- Both with line step 250, z step 150, strength p, default type, the ping's sector.

### 4.3 Wall cells

For every cell from LV-6 around Q with depth 7, in that order, for every edge in order:

1. Skip unless the edge is solid.
2. Skip when the outward normal does not face the source: dot((edge midpoint +
   translation) − Q, outward normal) > 0. (Only the near faces of walls are drawn;
   points exactly on the edge's line count as facing.)
3. facing := dot(unit(P1 − P2), unit(cell centre − Q)).
4. A line from P1 + translation to P2 + translation with line step **350**, z step
   **3 × (|facing| + 1)** (3 for an edge seen face-on from the cell's direction, up to 6
   edge-on), strength p, range L, type **Destructible** if the cell is destructible else
   **Default**, the ping's sector.

Destructible cells are drawn in the Destructible gradient of MI §7.6 (pale green to pale
yellow). In vanilla these are: **ice spires** (destructible and damaging), **ice chunks
in caves** (static) and **floating ice chunks** (moving: their translation follows the
body, so their blips are drawn where the chunk is at ping time). There is no separate
"ice wall" type, and damaging (spire) cells are not coloured differently from other
destructible cells.

### 4.4 The line routine (shared with MI §7.6)

Inputs: end points A, B; source Q; T; radius r and previous r₀ (display units); line
step a; z step b; range L; strength p; passive flag; blip type; optional sector target.

- a' := a ÷ Z; b' := b ÷ Z; L' := L × S. len := |B − A|; u := (B − A) ÷ len.
- Walk x from 0 while x < len, stepping x by a' × U(0.8, 1.2) after each point:
  1. **Throttle**: skip the point if RandInt(current blip count) > 500.
  2. point := A + u × x; e_T := point − T. Skip if |e_T × S ÷ Z| > R (i.e. farther than
     **range** from T, whatever the zoom).
  3. e := (point − Q) × S ÷ Z. Skip if |e|² < r₀² or |e|² > r² (bounds inclusive).
  4. dir := unit(e_T). Skip if the direction is disrupted (§3.7).
  5. D := |e|; α := p × U(1.5, 2).
  6. Column: for z from 0 while z < R − |e_T| × S:
     - pos := point + RandVector(150 ÷ Z) + dir × z ÷ S; fade := α × (1 − D ÷ L').
     - With a sector target and pos outside its sector: go to the next z (z += b'
       without growing b' or changing α).
     - Make Blip(pos, fade, 1 + (D + z) ÷ R, type). Not passive and not Visible
       (MI §7.6: outside the display, or outside the current directional ping's sector;
       sets its fade to 0): go to the next z likewise.
     - Remove every existing blip whose fade < fade and whose |Δx| and |Δy| to pos are
       both < m, m = int(200 ÷ Z). Add the blip.
     - b' += 0.5 ÷ Z. α := min(α − 0.5, 1.5) if z = 0, else α −= 0.1. Stop the column
       if α < 0. z += b'.

Quirks (reproduce): steps 2–3 measure in unzoomed display units (S ÷ Z = R ÷ range),
while point blips (MI §7.6) use the zoomed scale S. So for an active ping the wall
annulus reaches the display edge at any zoom, but item and character blips only reach
range ÷ Z² (a quarter of the display radius at zoom 2). For a passive ping r = sound
range × S, so the walls it reveals extend to sound range × Z around the source, while its
point blips extend to the sound range.

---

## 5. Other submarines in a level

### 5.1 How each kind shows

All loaded subs with an outline go through MI §7.6: the outline (§7.4.1) as line blips
(step 200, z step 2, strength 1, Default type), skipping the sonar's own and connected
subs unless it detects sub walls. Two exceptions draw the **structures** instead (§5.2):
the ping source is inside the sub's **docked borders** (its borders merged with the
borders of every sub docked to it, recursively, outposts excluded), or the sub is an
outpost whose generation parameters say `AlwaysShowStructuresOnSonar` (vanilla: only
`endoutpostentrance`, the end-level entrance).

| Kind | On the sonar | Marker (MI §7.8) | Docking ports (MI §7.7) |
|---|---|---|---|
| Wreck | outline lines | none | never (wrecks skipped) |
| Wreck with thalamus | outline lines; see §5.3 | none (missions may label it) | never |
| Outpost | outline lines; structures when inside its docked borders | start/end location marker (§8.2) | shown (outposts always) |
| End outpost entrance | structures always | end location marker | shown |
| Ruin | outline lines | none (scan/other missions label targets) | hidden (no marker flag) |
| Beacon station | outline lines | beacon mission label (§8.5) | shown (beacons always) |
| Encounter/pirate sub | outline lines | mission labels (§8.5) | hidden (no marker flag) |
| Other player subs | outline lines | sub marker (`submarine` / `shuttle`) | same team or friendly NPC (MI §7.7) |

There is **no "known / unknown sub" colour** on the sonar: every sub outline uses the
Default gradient; only closed doors in structure mode use the Door gradient.

### 5.2 Structure mode

For a sub drawn in structure mode, in this order:

1. Every structure of the wall list (prefab has a body; `wall-damage.md`) belonging to
   the sub, in wall-list order. End points from its world rectangle (x = left, y = top,
   height h) and world position c (the rectangle centre):
   horizontal (orientation per `wall-damage.md`): (left, c.y) → (right, c.y); vertical:
   (c.x, top) → (c.x, top − h). Rotation φ := −(rotation in degrees, negated when
   flipped on exactly one axis); unless φ is nearly 0, rotate both points about c by φ
   (in radians, standard counter-clockwise rotation in y-up space).
2. Every door of the sub that is **not open**, in door-list order, with its item's world
   rectangle and position, horizontal or vertical by the door's orientation, no rotation,
   **Door** type.

Each as a line with step 50, z step 5, **strength 2** (fixed, also for passive pings),
range L, passive flag, **no sector** (passive pings are not sector-limited here).

### 5.3 Wrecks and the thalamus

The thalamus has **no special sonar handling** (derived from the source and the install):

- The wreck shows as its outline (§5.1). The outline is built when the sub's body is
  created, before the wreck AI adds anything. Thalamus wall structures with a body that
  are part of the wreck's saved layout are wall-list members and count for the outline;
  the brain-room background added by the wreck AI has no body.
- The **brain**, the organs (cell spawn organs, storage organs, flesh gun loaders, flesh
  guns, flesh spikes) are items **inside hulls**, and have no `sonarsize`: never shown.
- **Defence cells** (`leucocyte`, `terminalcell`) are characters with `hideinsonar`:
  hidden while conscious, wherever they are; once dead or unconscious **outside a hull**
  they show by the normal character rules. Inside the wreck's hulls they never show.
- **Flesh gun tendons** (`fleshguntendon1`, `sonarsize` 5) show as item point blips while
  flying outside hulls.

### 5.4 Thalamus and creatures inside other subs

Characters in any hull (own sub, wrecks, outposts, beacons) are never blips. Characters
outside hulls but inside a sub's borders (e.g. swimming in a wreck's flooded gap area)
show normally.

---

## 6. Creatures and enemies

MI §7.6's character rules apply to monsters unchanged. This section lists what they
imply and what else monsters do on the sonar.

1. **Hidden**: in a hull; disabled; `hideinsonar` and conscious (vanilla: Leucocyte,
   Terminalcell, Swarmfeeder, black Moloch); indetectable (`ai-core.md` §4.5: the flag kept set by
   status effects, **or both sight and sound range ≤ 0**, which holds for a character
   whose ranges have not grown yet, e.g. right after spawning).
2. **Size**: simplified-physics creatures make one blip (fade up to p, scale up to 2 at
   mass ≥ 66.7); full-ragdoll creatures make one blip per enabled limb. Large monsters
   (Charybdis, Endworm) therefore make clouds of limb blips.
3. **Heard**: a moving creature's AI target sound range grows with √(mass ÷ 10) × speed
   × 2 × noise (`ai-core.md`); in passive mode (and between pings) it emits passive pings
   (MI §7.5) that show the creature **and** the walls, subs and characters around it
   within its sound range (§4.4 quirk), limited to its sector when it has one. A still
   creature is silent and invisible to the passive sonar.
4. **Disruption**: §3.7 (blips without masking for creatures).
5. **Long range**: §3.8.
6. There is no enemy colour, label or marker for creatures. Labels come only from AI
   targets with `sonarlabel` (items such as the sonar beacon and the anomaly) and
   missions (§8.5, e.g. monster missions label spawn positions).

---

## 7. Explosions and EMP

Every explosion calls every sonar in the global sonar list (creation order; SO §2) on the
client. A sonar reacts only when:

- the controlled character's selected item is the sonar's item or links to it;
- the explosion has structure damage > 0, item damage > 0 or EMP strength > 0;
- the explosion is within **range** of the transducer centre **without** the display
  offset.

Then, with the attack range a: n := clamp(int(a ÷ 100), 0, 50) blips Blip(position +
RandVector(U(0, a)), fade 1, scale U(0.5, 1), **Disruption** type). With EMP strength
e > 0 also clamp(int(n × e), 10, 50) blips at the explosion position: direction v :=
RandVector(1); Blip(position, fade U(1.9, 2.1), scale U(1, 1.5), **LongRange** type) with
velocity v × floor-to-1000(U(4000, 6000)) (4000 or 5000 px/s), rotation atan2(−v.y, v.x),
size (0.5, 4): an expanding orange ring.

Explosions do not add disruption directions.

---

## 8. Markers from the level and the session

Order and drawing: MI §7.8. This section adds the content and the rules MI leaves as
hooks. All markers are skipped when the signal strength ≤ 0.5 (MI §7.4 step 9).

### 8.1 Session gate

AI-target markers are drawn first and need no session. **Every other marker needs a game
session**; without one the draw stops after the AI-target markers. The original's
submarine test mode has a session (a test-mode game session), so Abyssal's `play --sub`
view counts as having one.

### 8.2 Start and end locations (level)

- **Start**: when the start location's type shows sonar markers. **End**: when the end
  location's type shows sonar markers **and** the level is a location connection.
- Position: the level's start (end) exit position; if the location's outpost has a
  docking port that is not docked (the first in docking-port list order whose item
  belongs to the outpost), its x replaces the position's x.
- Label: `sonarlabel.outpostentrance` with `[locationname]` = the location's display
  name, when the level is not an outpost level and the outpost's tags contain its
  generation parameters' entrance tag (default `OutpostEntrance`); else the location's
  display name.
- Icon `outpost` when the location has an outpost, else `location`. Distance-cache key
  `startlocation` / `endlocation`. Radius R.

### 8.3 Caves

For every cave (LV-11, in order) whose mission set is not empty: label `cave` (fallback
`missiontype.nest`), icon `cave` (no vanilla icon: the red outline square), position the
cave's start position, key `cave<index>`, radius R.

### 8.4 PvP opponent

(Implemented with the missions' markers, `net-pvp.md` §6.)

Only in multiplayer PvP with the server setting "track opponent in PvP", both main subs
present and a controlled character: team 1 sees team 2's main sub, team 2 sees team 1's;
other teams nothing. The marker is placed at a **cached fake position**: the real
position + RandVector(U(1000, m)), m := lerp(10 000, 40 000, clamp((d − 15 000) ÷
(160 000 − 15 000), 0, 1)), d = distance from T when the cache entry was made; the entry
is remade when the time passes a random 10–30 s deadline. Label `enemysubmarine`, icon
`submarine`, key `enemy`, radius R.

### 8.5 Missions

For every mission of the session in order whose prefab shows sonar labels
(`ShowSonarLabels`, default true), numbered m = 0, 1, … among those missions only: for
every (label, position) the mission yields, numbered i, with a non-empty label: icon =
the prefab's `sonaricon` (empty identifier when absent), key `mission<m>:<i>`, radius
0.95 R.

The prefab's sonar label: text `MissionSonarLabel.<sonarlabel>`, else text
`<sonarlabel>`, else text `MissionSonarLabel.<mission text identifier>`, else the literal
`sonarlabel` value when non-empty.

What vanilla missions yield (summary; the missions spec owns the details):

| Mission | Yields |
|---|---|
| Monster | its sonar positions while not completed |
| Nest | the nest position while not completed; registers its cave (§8.3) |
| Mineral | each mission cluster with uncollected resources; registers caves |
| Salvage | per target, by its found/retrieved state and hide flags; inside another sub: that sub's position |
| Beacon | the beacon station while not completed (prefab label, else `beaconstationsonarlabel`) |
| Scan | unscanned scan targets |
| Abandoned outpost | its targets while state 0 |
| Eliminate targets | targets not destroyed or defeated, while state 0 |
| End (final) | destructible targets with condition > 0 |
| Submarine encounter | per its sonar behaviour: accurate position, patrol positions, or last sighting |

### 8.6 Mineral clusters

Drawn when the sonar has the scanner, the scanner switch is on, the mode is active, the
cache exists (§3.2), the item is not in a hull or does not detect sub walls, and the
sonar has power. For each cached cluster in order:

1. Unobtained := its items that exist and have a `Holdable` that is **attached**. None →
   skip.
2. Skip when the centre is farther than **range** from T (unzoomed) or, while the current
   ping is directional, outside its sector (display direction vs. ping direction, cosine
   of 15°).
3. Skip when the world direction from T to the centre is disrupted (§3.7).
4. Marker: label = the first unobtained item's name; icon `mineral`; key
   `mineralcluster<item>`; radius 0.95 R; **text only on mouse-over** (MI §7.8: the label
   shows only within 5 px of the icon; the icon is always drawn).

Consequence: at zoom Z > 1 clusters between range ÷ Z and range are pinned to the
0.95 R rim in their direction.

### 8.7 Icons (vanilla)

All vanilla sonars (`navterminal`, `shuttlenavterminal`, `sonarmonitor`, the handheld
sonar and the legacy terminals) list the same `<icon>` elements: `outpost`, `submarine`,
`shuttle`, `artifact`, `location`, `mineral`, and one with an **empty identifier** (a
4 × 4 dot). Markers whose icon identifier is empty (AI targets without `sonaricon`,
missions without `sonaricon`) match the empty-identifier icon. `cave` matches nothing and
falls back to the red 6 × 6 outline square (MI §7.8). Icons are drawn in their XML colour
(default white) at scale 1, at full opacity regardless of the marker alpha.

### 8.8 Marker distance beyond the sonar range

Refines MI §7.8. When the straight-line distance d₀ from T exceeds **range**:

- With a cache entry for the key: use its label; if the entry's deadline has passed
  **and** T or the target moved more than 500 px since the entry was made, drop it and
  recompute; else the distance used is max(cached distance, d₀). A passed deadline alone
  does not refresh the entry.
- Without an entry: find a path over the waypoints (outdoor path-finder, created once per
  sonar) from T to the target. Reachable: label with the path's total length, deadline
  now + U(1, 5) s. Unreachable: label with d₀, deadline now + U(4, 7) s.

---

## 9. Nav terminal warnings that depend on the level

Layout and texts are in MI §6 (warnings box); this is the rule set.

- **Pressure warning** (each steering HUD update while powered; without power the
  steering HUD update returns earlier, so both warnings **freeze** in their last state,
  possibly mid-blink — reproduce): blink phase := (game
  time mod 1 s) < 0.8. Visible when the terminal is in a sub, the blink phase is on, a
  level is loaded, and the sub's real-world depth (LV-3 at the sub's y) exceeds **both**
  the level crush depth − 500 (LV-4) and the sub's crush depth − 500 (the smallest
  crush depth of its walls with a body that are not indestructible; `upgrades.md`). Text:
  `SteeringDepthWarning` when the sub is at damage depth (deeper than both crush depths),
  else `SteeringDepthWarningLow` with `[crushdepth]` = int(sub crush depth).
- **Ice-spire warning**: visible when the terminal is in a sub, the pressure warning is
  not visible, the steering's ice-spire flag is set, and the blink phase is on. The flag
  is computed by the autopilot avoidance (`engine-steering.md` §9.4): set when a nearby
  **damaging** cell's edge is within the avoidance radius and the sub moves towards it;
  cleared in manual steering, when maintaining a position and when there is no path. So
  the warning only appears with the autopilot steering towards a level destination.
- **Bot voice line**: a bot operating the steering, not maintaining a position, with the
  flag set and on the player team, says `dialogicespirespottedsonar` (identifier
  `icespirespottedsonar`, at least 60 s between repeats; crew chat spec).
- Real-world depth in the status box and `current_position_y` already use LV-3
  (MI §6.4, `engine-steering.md` §10); the end biome's scrambled depth is in MI §6.4.

---

## 10. Sounds

Nothing in this spec plays a sound. Settled from the source and the install:

- Pings: the sonar's OnUse sounds and OnUse status-effect sounds (SO §4.2, MI §7):
  `SonarPing`, `SonarPing2` (range 1000) and `SonarPingFar`, `SonarPingFar2` (range 6000,
  volume 0.8) on the nav terminal; the handheld sonar's `SonarPing` at frequency × 1.5.
- Mineral scanner switch: the switch's click sound (MI §6.2).
- No sound for blips, markers, disruptions, explosions on the display, long-range blips,
  currents, the pressure or ice-spire text, or the bot line (speech is text).
- Related world sounds that are **not** sonar sounds: the pressure creaks and wall sounds
  near crush depth (`world-audio.md` §13), a destructible wall breaking (`icebreak`,
  level spec), level-object ambient sounds (level spec).

---

## 11. Localization keys

All from the install's texts (`texts.md` lookup and fallbacks):

| Key | Use |
|---|---|
| `cave` (fallback `missiontype.nest`) | cave marker label |
| `enemysubmarine` | PvP opponent marker |
| `sonarlabel.outpostentrance` (`[locationname]`) | start/end outpost entrance marker |
| `meterformat` (`[meters]`) | distance line of every marker (MI §7.8) |
| `MissionSonarLabel.<tag>` and the fallbacks of §8.5; `beaconstationsonarlabel` | mission markers |
| AI target `sonarlabel` values, e.g. `entityname.sonarbeacon`, `entityname.anomaly` (text, else the literal) | AI-target markers |
| location display names, sub display names, item names | markers |
| `SteeringDepthWarning`, `SteeringDepthWarningLow` (`[crushdepth]`), `NavTerminalIceSpireWarning` | nav terminal warnings |
| `dialogicespirespottedsonar` | bot voice line |
| `SonarMineralScanner`, `SonarNoSignal`, `SonarSignalWeak` | MI §6.2, §7.4 |

No Abyssal-owned strings are added.

---

## 12. Draw order (relative to MI §7.4)

1. Background, directional ring, ping circle (MI §7.4 steps 1–3).
2. **All blips** in creation order (MI step 5), additive: level walls, top and bottom,
   sub outlines and structures, items, characters, currents, spores, drift, disruption,
   long-range and explosion blips all share one list and one pass; later blips draw over
   earlier ones.
3. Docking ports and indicator, own sub outline (MI step 6).
4. Directional sector lines, overlay, signal warning (MI steps 7–9).
5. Markers (MI §7.8): AI targets; then, with a session: start location, end location,
   caves, PvP opponent, missions, mineral clusters, other subs.
6. Steering view and its warnings (MI §6.6; the warnings are children of the steering
   area and draw after the steering graphics).

---

## 13. Constants

| Constant | Value |
|---|---|
| level cell grid / object grid bucket | 2000 px |
| cell search depth (sonar / steering) | 7 / 4 |
| nearby-object refresh | 1 s; query radius range × Z; keep within range + sonar radius |
| object sonar radius | 1.5 × largest trigger collider radius |
| level wall line: step, z step | 350, 3 × (|facing| + 1) |
| level top/bottom line: step, z step | 250, 150 |
| structure mode: step, z step, strength | 50, 5, 2 |
| line throttle | skip a point when RandInt(blip count) > 500 |
| flow minimum | |f|² ≥ 1; emit probability |f| ÷ 1000 per update |
| flow blip | fade U(0.5, 1), size (lerp(0.4, 5, |f| ÷ 500), 0.2), speed × U(1, 5) |
| spore blip | fade U(0.1, 0.5), scale 0.5, speed 100 |
| outside-level drift | 0.001 per px outside; chance |d| % per update; speed × U(50, 100) |
| disruption refresh | 0.2 s; radius range × state ÷ Z² |
| disruption blips | count s × 10 (s ≤ 10), spread U(0, 8000 s), fade lerp(0.1, 1.5, min(s, 1)), scale U(0.2, 1 + s) |
| long-range refresh | 10 s; count clamp(mass, 50, 200); start 0.9 × range; fade U(1.9, 2.1); size (0.5, 5) |
| explosion blips | clamp(range ÷ 100, 0, 50); EMP clamp(n × e, 10, 50), speed 4000/5000, size (0.5, 4) |
| PvP fake offset | 10–400 m by distance 150–1600 m; refresh U(10, 30) s |
| marker path distance refresh | U(1, 5) s reachable, U(4, 7) s unreachable, and moved > 500 px |
| pressure warning threshold | 500 m above the crush depths; blink 0.8 s of each 1 s |
| default level crush depth | 3500 m |
| non-campaign depth offset | 80 000 px |

---

## 14. Edge cases and quirks (reproduce)

1. Currents and spores need an active ping (§3.4); the outside-level drift does not.
2. Disruption radius uses Z², sources repeat n times, blips n² times (§3.7).
3. Creature disruption masks nothing; strength ≥ 2 masks everything (§3.7).
4. Long-range blips invisible above zoom ≈ 1.11 (§3.8).
5. Line annulus in unzoomed units vs point blips in zoomed units (§4.4).
6. A transducer sonar with no transducer connected does no level work at all (§3.1),
   but its mineral cache still builds.
7. The mineral cache is built once per sonar instance; clusters only disappear, and
   their centre never moves (§3.2).
8. The ice spire's base edge is non-solid only on clients; the sonar never draws it.
9. Damaged-but-standing destructible walls show normally; destroyed ones vanish from the
   next ping on; their fragments never show.
10. Structure mode ignores passive sectors and always uses strength 2 (§5.2).
11. In the column loop, a blip rejected by the sector or visibility test still advances
    z, but neither grows the z step nor lowers α (§4.4).
12. Mineral markers use the unzoomed range for their cut-off and pin to the rim (§8.6).
13. A level-object disruption source has no distance limit beyond the nearby-object
    filter (§3.7).
14. Losing power freezes the pressure and ice-spire warnings as they were (§9).

---

## 15. Test plan

Unit tests with hand-written fixtures (a mock level implementing §2; seeded client RNG;
assert structure and counts rather than exact random positions unless the draw order of
this spec is followed):

1. **Cell query (LV-6)**: a grid of square cells; depth 7 returns the 15 × 15 buckets in
   y-outer order, clamped at the borders; a sea floor 15 000 px below p is skipped, 13 000
   px is included; a destroyed destructible wall is skipped; an extra wall whose cell
   box is 8001 px away (depth 7) is skipped, 7999 included; an abyss island touching the
   square is included.
2. **Normals and facing**: a square cell; from a source outside to the left only the left
   edge and edges facing left pass; a source exactly on an edge's line passes; z steps
   3 and 6 for face-on and edge-on.
3. **Line routine**: throttle never skips with ≤ 501 blips; points beyond range from T
   are skipped at any zoom; inclusive annulus bounds; disrupted direction skip; column
   α sequence for α₀ = 4 (4 → 1.5 → 1.4 … stop below 0), z-step growth; sector-rejected
   blips do not grow the step; the replacement rule with m = int(200 ÷ Z).
4. **Spire colours**: a destructible cell makes Destructible blips, a normal cell
   Default; a spire's base edge (non-solid) makes none.
5. **Top/bottom**: lines present only within L; correct end points; strength p.
6. **Flows**: two overlapping triggers, flow sum with and without falloff; no ping → no
   flow blips; |f|² < 1 ignored; LimitVelocity triggers give zero flow; acceleration ×
   1000 and clamp; impulse × 60.
7. **Spores**: within w ÷ 2 only; duplicated with two pings.
8. **Drift**: 0 inside the level; 1 % at 1000 px left; velocity sign towards the level.
9. **Disruptions**: object source without distance limit; AI target beyond w skipped;
   character source makes blips with strength from params and a 0-strength direction;
   item source strength 10 masks all directions; n² blips with two pings; clearing in
   the passive branch without pings; 0.2 s timer.
10. **Long range**: count clamp, skip inside the display, hidden-in-sonar, unconscious;
    speeds in {8000 … 14 000} − |a² × 10 000|; alpha formula; 10 s timer.
11. **Explosions**: selection gate, damage/EMP gate, range gate without offset; counts
    and the EMP minimum of 10.
12. **Structure mode**: horizontal/vertical end points, rotation with one-axis flip
    negation, closed doors only, Door type, strength 2, no sector.
13. **Markers**: session gate; start/end conditions (end only on location connections);
    docking-port x override; entrance label rule; cave marker only with missions; mission
    numbering skips hidden missions; mineral visibility (attached holdables, range,
    sector, disruption, power, active mode); PvP fake-position cache and refresh; empty
    identifier icon match; distance cache refresh rule (time and 500 px).
14. **Mineral cache**: `ore` check, centre of all items, mission groups, removal only.
15. **Warnings**: pressure thresholds against both crush depths, damage-depth text,
    blink phase, ice-spire precedence, no level → no pressure warning.

Parity (install, `#[ignore]`, when levels exist): generate a vanilla level from a seed in
Abyssal and dump the LV-6 cell lists around three points; compare with the original's
cells dumped by a debug probe (same seed). Screenshot parity of the sonar is impossible
pixel-for-pixel (unsynced random); compare the statistics instead (§16 item 6).

---

## 16. UNVERIFIED (needs the running game)

Everything the reference source and the install answer is settled above. Checks that need
the game:

1. **Long-range blips and zoom** (§3.8): near an Endworm in the abyss at 200–300 m, watch
   the nav terminal at zoom 1 (orange streaks expected) and at zoom 2 (none expected).
2. **Creature disruption** (§3.7): next to a Jove, check that walls behind it still show
   (no masking) while red-yellow disruption blips appear around it.
3. **Strength-10 blanking**: detonate a nuclear depth charge in range and check that all
   wall blips stop for the emitter's lifetime.
4. **Zoom-dependent passive reveal** (§4.4): a moving creature in passive mode at zoom 1
   and zoom 4; the revealed wall patch should grow with zoom.
5. **Currents only in active mode** (§3.4): near a hydrothermal vent, switch to passive
   and wait 2 s: flow streaks should stop.
6. **Blip statistics**: count blips per second near a level wall at zoom 1 and 2 (debug
   draw shows the blip count) and compare with Abyssal's counts.

## Decisions for the user

None.

## Fixes made to other specs (this change)

- `machine-interfaces.md` §7.4: "a `LineSprite` child sprite if given (vanilla none)" was
  wrong: every vanilla sonar has a `<LineSprite>` (`NavUI.png`, 109 × 4). With a line
  sprite the width argument is ignored (the sprite is stretched along the line at its own
  height); docking-port lines always use plain lines.
- `machine-interfaces.md` §7.5: added the stop when the sonar uses transducers and none
  is connected, and a pointer to §3 here.
- `machine-interfaces.md` §7.6: added the line throttle (RandInt(blip count) > 500), the
  inclusive annulus bounds, the replacement rule (weaker blips in the square, not
  "closer"), the column details and a pointer to §4–§5 here.
- `machine-interfaces.md` §7.8: added the session gate (§8.1) and the empty-identifier
  icon (§8.7).
- `machine-interfaces.md` §7.9: the hooks now point here.
- `sonar.md` §9: pointer to this spec.
- `level-resources.md` §11: the scanner cache is built once per sonar instance on its
  first HUD update with a loaded level (not "once per level"), for sonars with the
  scanner only; pointer to §3.2 and §8.6 here.

## Ledger notes (to apply)

For `ledger/items.toml` (`source = "reference"`, status `studying`):

- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Sonar.cs` (append) —
  "Level and session content: mineral cache, nearby objects, currents, spores,
  outside-level drift, disruptions, long-range and explosion blips, level top/bottom and
  wall-cell line blips, structure mode, start/end/cave/PvP/mission/mineral markers,
  marker distance cache. (spec: docs/specs/sonar-level-content.md)"
- `Barotrauma/BarotraumaShared/SharedSource/CachedDistance.cs` — "Marker distance cache
  (deadline and 500 px rule) and cached offset location. (spec:
  docs/specs/sonar-level-content.md §8.4, §8.8)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Steering.cs`
  (append) — "Pressure and ice-spire warning visibility rules. (spec:
  docs/specs/sonar-level-content.md §9)"

For `ledger/map.toml` (`source = "reference"`, status `studying`):

- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Level.cs` (append) — "GetCells
  (grid 2000, search depth, sea floor/extra wall/abyss island inclusion), real-world
  depth, crush depth, ice spire base edge non-solid on clients — as the sonar's level
  interface. (spec: docs/specs/sonar-level-content.md §2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelData.cs` — "Level crush depth
  max(H/100, 3500). (spec: docs/specs/sonar-level-content.md §2.1)"
- `Barotrauma/BarotraumaShared/SharedSource/ProcGen/VoronoiElements.cs` — "Cell site,
  translation, centre; edge solid flag; outward normal; AABB test. (spec:
  docs/specs/sonar-level-content.md §2.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelWall.cs`,
  `.../DestructibleLevelWall.cs` — "Solid edges of vertex-list walls and sea floor;
  damaging and destructible flags; destroyed walls leave the query. (spec:
  docs/specs/sonar-level-content.md §2.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/LevelObjects/LevelObject.cs` —
  "VisibleOnSonar and SonarRadius. (spec: docs/specs/sonar-level-content.md §2.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelObjects/LevelTrigger.cs` —
  "Water flow velocity by force mode, clamp and fluctuation. (spec:
  docs/specs/sonar-level-content.md §2.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelObjects/LevelObjectManager.cs`
  — "Objects within a radius; active prefab from triggered overrides. (spec:
  docs/specs/sonar-level-content.md §2.3)"

## Implementation status (Abyssal)

2026-12-22: §8.2 start and end location markers with §8.8 distances (path length over the
submarine path graph, cached; the refresh times are spread by the game time, not drawn from
the random stream) in `crates/abyssal/src/view/machines.rs` (`location_markers`) and
`hud/machines/sonar.rs` (`draw_marker`); §9 ice-spire warning, its flag and the bot's voice
line. An outpost counts as an entrance (label `sonarlabel.outpostentrance`) when a connection
level placed a pre-built file for it. Not yet: the location types' `showsonarmarker`
(not read by the location type content; in vanilla only `EndLocation` sets it to false),
§8.3 and §8.4 markers. The mineral markers of §8.6 are drawn from
`Simulation::mineral_clusters` (`mineral_markers`; the name shows under the mouse). The mission markers of §8.5 are drawn from
`Simulation::mission_markers`; their distance cache is keyed by the place in that list.

2026-12-21, with levels: §4.1 step 3, §4.2, §4.3 and the §4.4 line routine for **active**
pings from the transducer centre (Q = T, L = range ÷ Z, strength 2) —
`crates/abyssal-world/src/level/sonar.rs` (`sonar_lines`: top and bottom lines, LV-6 with
depth 7 including the extra walls' live translation and destroyed state, solid source-facing
edges, line step 350, z step 3 × (|facing| + 1), Destructible type) and
`crates/abyssal-ui/src/hud/machines/sonar.rs` (`level_line_blips`: throttle, range and
annulus tests in unzoomed units, columns with growing b' over the whole line, sector and
display visibility, replacement square int(200 ÷ Z), Destructible colours). Tests: `sonar_ping.rs`
(abyssal-ui), `sonar_lines_draw_the_near_faces_of_level_walls` (fixture level), install test
`sonar_draws_level_lines_around_the_start`.

2026-12-22 (parity audit SN1–SN10): the other submarines and docked borders of §4.1 steps 1–2
and §5 (`Simulation::structure_echoes`, `sonar_frame`), currents, spores and the drift outside
the level (§3.4–§3.6), disruption (§3.7), distant creatures (§3.8), passive pings
(`machine-interfaces.md` §7.5). The simulation and the level give the sources
(`sim/sonar_view.rs`, `level_triggers.rs` `sonar_objects`), `view/machines.rs` gathers them per
frame, `hud/machines/sonar_ping.rs` makes the blips. Tests: `sonar_ping.rs`,
`tests/submarine_parity.rs` (`submarines_echo_a_ping`, `a_wall_sonar_feels_its_room`).

2026-12-20, without levels (`crates/abyssal-ui/src/hud/machines/sonar.rs`,
`crates/abyssal-sim/src/sim/sonar_view.rs`):
- §1 blip record: size (0.5, 1) by default, velocity (blips move every HUD update),
  optional fixed rotation, colour type (Default, Disruption, LongRange); blips that leave
  the display are killed when drawn; distortion mirrors axes.
- §3.1 step 8: a sonar using transducers with none connected makes no ping blips (its
  signal reads 0).
- §7 explosions: the simulation records each explosion (`SonarExplosions`: position,
  attack range, structure/item damage, EMP; last 2 s); the open sonar adds the
  disruption blips and, with EMP, the expanding LongRange ring, when the explosion is
  within range of the transducer centre.
- §8.1: `play --sub` counts as a session; with no level, AI-target labels or missions,
  there are no markers to draw yet.
- The outline lines use the vanilla `LineSprite`, 4 px.


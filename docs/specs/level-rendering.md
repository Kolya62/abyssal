# Level rendering: background, walls, barriers, flash, water scroll (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original client
draws a generated level around the submarines: where each level layer sits in the frame
(relative to the subs, hulls, characters, lighting and line of sight), the biome backdrop and
water particle layers, the level wall meshes (fill, textured wall band, edge strips) of the
static cells and of the extra walls (ice chunks, spires, fragments, sea floor) with their
textures, colours, blending and samplers, the destroyed-wall overlay and fade-out, the top
and bottom barrier strips, the ambient light with depth darkening, the lightning flash, the
water scroll (`WavePos`) driven by level currents, the level's share of chromatic
aberration and the collapse effect, and every random draw involved.

Written in our own words from the reference source and the install's data; no code, comments
or code-only identifiers copied. XML element and attribute names and content identifiers are
data-format facts. "Derived" = follows from reading the source; nothing here has been
compared with the running game yet (§18 test plan, §19 open checks).

Related: `world-rendering.md` (frame passes §3.2, camera §2.1, light map §4.5, LOS §5, water
§6, post-processing §7), `level-generation.md` (mesh data §19, extra walls §24, barriers §22,
queries §25), `level-objects.md` (§6 client presentation of level objects: visible lists,
parallax, colours, lights, emitters, sounds), `level-creatures.md` (§12 background creatures),
`sonar-level-content.md` (what the sonar shows of the level; nothing of it is repeated here),
`particles.md` (§8.4 draw calls incl. the level background call), `random.md` (streams §3.1),
`perlin-noise.md` (`M(x, y)` §3.2), `map-entity-prefabs.md` (§2.8 tiled draw, texture loading),
`camera.md` (§3.4 shake), `world-audio.md` (§4 playback), `game-loop.md` (§2.2 level step).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`, `X/` = `Libraries/XNATypes/` (MIT),
`MG/` = `Libraries/MonoGame.Framework/Src/MonoGame.Framework/` (Ms-PL: behaviour reference
only, nothing ported), `F/` = `Libraries/Farseer Physics Engine 3.5/`.

## Sources

- `C/Map/Levels/LevelRenderer.cs` (the whole file: wall vertex buffers and their grouping,
  the three wall effects, update, background/foreground drawing, wall drawing, barrier strips
  in the overlay, flash, aberration and collapse state)
- `C/Map/Levels/Level.cs` (`DrawBack` ambient and clear, `DrawFront`, `DrawDebugOverlay`,
  texture reload)
- `S/Map/Levels/Level.cs` (renderer and background creature manager creation, the client
  batch split and the `SetVertices` call with its three meshes and textures, the spire base
  edge, the cave/floating chunk and spire constructions, `Update` order, the colour
  accessors, `Remove`)
- `C/Map/Levels/LevelWall.cs` (transform, extra wall meshes, visibility test),
  `S/Map/Levels/LevelWall.cs` (constructors and colours)
- `C/Map/Levels/DestructibleLevelWall.cs` (alpha), `S/Map/Levels/DestructibleLevelWall.cs`
  (fragments start fully damaged, fade-out)
- `C/Map/Levels/CaveGenerator.cs` (vertex helpers; settles `level-generation.md` §33 Q8–Q9)
- `C/Map/Levels/LevelGenerationParameters.cs` (backdrop sprites, water particle layers,
  particle scroll)
- `S/Map/Levels/LevelGenerationParams.cs` (visual attributes and defaults, sprite children,
  flash sound), `S/Map/Levels/CaveGenerationParams.cs` (cave `Wall`/`WallEdge` sprites)
- `C/Map/Levels/LevelObjects/LevelObjectManager.cs`, `C/Map/Levels/LevelObjects/LevelObject.cs`
  (draw lists, visible-object update, flow sum input; rules in `level-objects.md` §6)
- `C/Map/Levels/BackgroundCreatures/BackgroundCreatureManager.cs`,
  `C/Map/Levels/BackgroundCreatures/BackgroundCreature.cs` (drawing and lights; rules in
  `level-creatures.md` §12.6)
- `C/Map/Levels/WaterRenderer.cs` (`ScrollWater`, `WavePos`)
- `C/Screens/GameScreen.cs` (draw order of the level parts, post-process share)
- `C/Map/Lights/LightManager.cs` (ambient clear, background lights, lights above the level),
  `C/Map/Lights/ConvexHull.cs`, `C/Map/Lights/LightSource.cs` (occluder lists),
  `C/Map/Structure.cs`, `S/Items/Components/Door.cs`, `S/Items/Components/DockingPort.cs`
  (the only convex hull creators)
- `C/Characters/Character.cs` (collapse effect setter), `C/Map/MapEntity.cs` (collapse draw
  offset), `C/Map/Submarine.cs` (culling while collapsing), `C/Items/Item.cs`,
  `C/Map/Structure.cs` (offset users), `S/Events/Missions/EndMission.cs` (boss-death cinematic)
- `C/Particles/ParticleManager.cs` (the background draw-order filter)
- `C/Sprite/Sprite.cs` (tiled draw), `C/Sprite/DeformableSprite.cs` (immediate draw)
- `C/Utils/ToolBox.cs` (`HLSToRGB`, colour add), `S/Utils/ToolBox.cs` (`RgbToHLS`),
  `L/Extensions/ColorExtensions.cs` (`Multiply`), `L/Utils/MathUtils.cs` (`Round`,
  `InverseLerp`), `X/Color.cs` (integer constructor clamps)
- `C/GUI/GUI.cs` (filled rectangle), `C/Sounds/Sound.cs`, `C/Sounds/SoundManager.cs` (flash
  sound loading and non-positional play)
- `MG/Graphics/Effect/BasicEffect.cs`, `MG/Graphics/Effect/EffectHelpers.cs` (technique chosen
  from the enabled features; unlit material colour premultiplied by the effect alpha),
  `MG/Graphics/SpriteBatch.cs` (source-rectangle and flip texture coordinates)
- `F/Dynamics/Fixture.cs`, `F/Dynamics/FixtureProxy.cs` (the stored proxy box is a copy made
  when the fixture was created)
- Install data (read only, numbers only): `Content/Map/Biomes/*/*.xml` (the six level
  parameter files), `Content/Map/Biomes/CaveGenerationParameters.xml`, texture sizes of
  `Content/Map/Biomes/*/LevelWall*.png`, `DestructibleWall*.png`, `DestroyedWall.png`,
  `*/BackgroundParticles.png`, `Content/Map/background.png`, `background2.png`,
  `Content/Particles/ParticlePrefabs.xml` (background draw order), `Content/Missions.xml`
  (end mission), `Content/Items/Alien/alienitems.xml` (collapse effect user)

---

## 1. Scope and conventions

- World coordinates in display units, **Y up**; the sprite batches submit (x, −y) and the
  camera transform flips back (`world-rendering.md` §1.1, §2.1). W, H = level width and
  height (`level-generation.md` §25), `BottomPos`, `SeaFloorTopPos` as there.
- View rectangle V of the camera (`world-rendering.md` §2.1): V.x = left, V.y = **top**
  (world), V.w, V.h integers; V.bottom = V.y − V.h. "Camera y" = the camera position's y.
- Colours are 8-bit RGBA; float → byte conversions truncate; `Multiply(f)` scales all four
  channels and clamps; colour addition saturates per channel (`X/Color.cs` integer
  constructor). Textures are not premultiplied and have no mipmaps.
- Everything here is **client-only presentation**. The server draws nothing; nothing here
  touches the synced random stream (§14).
- "Background target", "scene", "final", step numbers: `world-rendering.md` §3.1–§3.2.

## 2. Data

### 2.1 Visual attributes of a level generation parameter set

Read from the parameter set element (`level-generation.md` §2.2 for the file rules):

| Attribute | Default | Use |
|---|---|---|
| `AmbientLightColor` | `27,30,36` | ambient light (§4.1) |
| `BackgroundColor` | `20,40,50` | clear colour of the background target; background creature fade |
| `BackgroundTextureColor` | `20,40,50` | tint of the backdrop sprites (§5); level object depth tint (`level-objects.md` §6.5) |
| `WallColor` | `255,255,255` | wall band outer colour, edge strip colour, sea floor colour; barrier strip colour with lighting off |
| `WaterParticleColor` | `255,255,255` | water particle tint (§6) |
| `WaterParticleScale` | 1, set to max(value, 0.01) | water particle texture scale |
| `WaterParticleVelocity` | `0,10` | base scroll velocity (§3.3) |
| `WallTextureSize` | 2048 (editor range 10–10 000) | world size of one wall texture repeat (§7.6) |
| `WallEdgeTextureWidth` | 2048 (10–10 000) | edge texture repeat length (§7.6) |
| `WallEdgeExpandOutwardsAmount` | 120 | edge strip outward width; barrier strip offset (§8) |
| `WallEdgeExpandInwardsAmount` | 1000 | edge strip inward width |
| `WallTextureExpandInwardsAmount` | 1000 | wall band depth (fade to black) |
| `FlashInterval` | `0,0` | min/max seconds between flashes; no flashes unless y > 0 (§10) |
| `FlashColor` | `0,0,0,0` | flash colour |

Children (names case-insensitive; each a sprite element, only its texture matters for the
walls — the wall effects use the **whole texture** with their own UVs, a `sourcerect` is
ignored): `Background`, `BackgroundTop` (§5), `Wall`, `WallEdge` (static walls, sea floor,
barrier strips), `DestructibleWall`, `DestructibleWallEdge`, `WallDestroyed` (§7.4),
`WaterParticles` (§6), and on clients `FlashSound` (a sound file element: `file`, `volume`
default 1, `range` default 1000; §10).

Cave generation parameter sets (`CaveGenerationParameters.xml`) may have `Wall` and
`WallEdge` children; a static wall batch that belongs to a cave uses them when present
(§7.2).

### 2.2 Vanilla survey (1.15.40.0)

All 36 vanilla sets (the six biome files plus `outpostlevel` in `Biomes.xml`, which uses the
Cold Caverns wall and particle textures) have `WallColor` `255,255,255` except
`endlocationbasic` (`204,255,255`); `WallTextureSize` 512; `WallEdgeExpandOutwardsAmount` and
`WallEdgeExpandInwardsAmount` 128 (`endlocationoutpost` 256/256); `WallTextureExpandInwardsAmount`
never written (default 1000); `WallEdgeTextureWidth` 1024, except 768 in `wastesbasic`,
`wastesabyss`, `wastes_pvp`, `endlocationbasic`, and 1000 in `endlocationoutpost`. Every set
has `DestructibleWall`, `DestructibleWallEdge`, `WallDestroyed` (the shared
`Content/Map/Biomes/DestructibleWall.png` 1024², `DestructibleWallEdge.png` 4096×512,
`DestroyedWall.png` 1024²). Only the Cold Caverns sets and `coldcavernstransition` have
`Background`/`BackgroundTop` (`Content/Map/background.png` / `background2.png`, both 2048²).
Only `endlocationoutpost` flashes: interval `10,60`, colour `102,102,255,255`, sound
`Content/Sounds/Ambient/Thunder1.ogg`.

Textures: every biome and cave `LevelWall.png` is 1024², except The Great Sea's 512²; every
`LevelWallEdge.png` is 4096×512; every `BackgroundParticles.png` is 1024².

Per biome (ambient / clear / backdrop tint / particles): as `world-rendering.md` §3.5's table,
plus the end zone: `endlocationbasic` ambient `8,4,16`, clear `8,4,16`, tint `16,8,30`,
particles `0,0,0,102` scale 2 velocity `0,10`; `endlocationoutpost` ambient `32,16,0`, clear
`153,102,51`, tint `153,102,51`, particles `255,153,153,102` scale 3 velocity `−1000,0`.
Hydrothermal basic/abyss/outpost/PvP sets: particle scale 2, velocity `0,25`.

Wall textures by set: Cold Caverns sets, `coldcavernstransition` and `outpostlevel` use the
Cold Caverns textures; Europan Ridge sets and `ridgetransition` the Europan Ridge ones;
Aphotic Plateau sets and `plateautransition` the Aphotic Plateau ones; Great Sea sets and
`greatseatransition` the Great Sea ones; Hydrothermal basic/abyss/PvP and both end sets the
Hydrothermal Wastes ones; `wastesoutpost` and `wastesoutpost_pvp` the Rock Cave ones. Caves:
`fallbackcave` and `icecave` Ice Cave, the others their own folder.

---

## 3. Per-tick update (client)

### 3.1 Order inside the level step

`game-loop.md` §2.2, client part, after the level objects and the extra walls: background
creatures (`level-creatures.md` §12.5), then the water scroll by (0, 1) (§3.4), then the
level renderer update (§3.2). The level renderer is created at the start of level generation
(client builds only) and disposed with the level.

### 3.2 Level renderer update (dt = the tick step)

1. Collapse strength (§11.2): if > 0, decrease by dt, not below 0.
2. Level aberration strength (§11.1): if > 0, decrease by 10 × dt, not below 0.
3. Flash (§10), only when `FlashInterval.y` > 0.
4. Water flow target: start from `WaterParticleVelocity`; for every level object in the
   **current visible lists** (`level-objects.md` §6.4, as last rebuilt while drawing; each
   object once) that has triggers, add the flow vector of largest squared length among its
   triggers' flows at the camera's view centre (`level-objects.md` §5.6). Summation order is
   free (the original iterates an unordered set; only the last float bits can differ).
5. Current velocity v := lerp(v, target, dt). v starts at (0, 0) when the level is created,
   so the scroll ramps up over the first seconds of a round (derived).
6. Water scroll by v (§3.4).
7. Water particle offset (§6.2) advanced by v.

### 3.3 Where the velocity matters

v moves two things: the outdoor water distortion pattern (`WavePos`, §3.4) and the water
particle layers (§6). Level currents therefore make both visibly stream past the camera.

### 3.4 `WavePos`

One process-wide vector of the water renderer, never reset (it keeps its value across rounds
and screens). A scroll by velocity u subtracts u × dt. With a level, every tick subtracts
(0, 1) × dt and then v × dt; without a level nothing moves it (`world-rendering.md` §6.5).
Users: the outdoor bump offset and the indoor surface sines (`world-rendering.md` §6.3–§6.4)
and the post-process distortion offset (`world-rendering.md` §7).

---

## 4. Frame composition with a level

`world-rendering.md` §3.2 lists the passes; this section is the level's part of them.

### 4.1 Ambient light (start of the background pass, step 5)

1. Depth factor k = clamp(1.1 + (camera y − H) ÷ 100 000, 0.1, 1). It uses the world y of
   the camera against the level top, **not** the real-world depth (the campaign's initial
   depth plays no part): k = 1 down to 10 000 below the top, 0.1 from 100 000 below it.
2. Convert `AmbientLightColor` (bytes ÷ 255 as single floats) to hue/lightness/saturation:
   lightness = (max + min) ÷ 2; saturation 0 and hue 0 when max − min < 0.00001, else
   saturation = diff ÷ (max + min) when lightness ≤ 0.5, else diff ÷ (2 − max − min); hue in
   degrees from the dominant channel (red: (dB − dG), green: 2 + dR − dB, blue: 4 + dG − dR,
   with dX = (max − X) ÷ diff), × 60, + 360 if negative. Computed in double, stored as single.
3. Lightness × k (single).
4. Back to RGB in double: p2 = l(1 + s) if l ≤ 0.5 else l + s − ls; p1 = 2l − p2; with s = 0
   all channels = l; else each channel from hue h + 120 (red), h (green), h − 120 (blue),
   wrapped once into [0, 360]: below 60 → p1 + (p2 − p1)·h ÷ 60; below 180 → p2; below 240 →
   p1 + (p2 − p1)(240 − h) ÷ 60; else p1. Channel byte = trunc(value × 255); alpha 255.
5. Add the current flash colour (§10), saturating per channel.

The result is the light manager's ambient. Because the light map (step 4) is rendered
**before** this (step 5), the light map is cleared with the **previous frame's** ambient;
the LOS colour (step 15) and the barrier strips (§8) use this frame's (derived; visible only
on the first frame of a flash).

Worked numbers (single-precision model of the steps above; byte truncation included):

| Set | k = 1 | 0.8 | 0.6 | 0.3 | 0.1 |
|---|---|---|---|---|---|
| Cold Caverns / Great Sea `4,6,8` | 4,6,8 | 3,4,6 | 2,3,4 | 1,1,2 | 0,0,0 |
| Europan Ridge `4,16,4` | **3**,16,**3** | 3,12,3 | 2,9,2 | 1,4,1 | 0,1,0 |
| Aphotic Plateau `10,10,0` | 10,10,0 | 8,8,0 | 6,6,0 | 3,3,0 | 1,1,0 |
| Hydrothermal `32,8,0` | 32,8,0 | 25,6,0 | 19,4,0 | 9,2,0 | 3,0,0 |
| `endlocationoutpost` `32,16,0` | 32,16,0 | 25,12,0 | 19,9,0 | 9,4,0 | 3,1,0 |

The Europan Ridge ambient does not survive the round trip at k = 1 (its red/blue land a hair
below 4.0 before truncation; UNVERIFIED §19.2). Example: `coldcavernsbasic` (H = 60 000):
camera at y 50 000 → k 1.0; y 30 000 → 0.8 → `3,4,6`; y 10 000 → 0.6; y −20 000 (abyss) →
0.3; below y −40 000 → 0.1 → black.

### 4.2 Background target (step 5)

With a level the background target is filled as follows (each batch non-premultiplied):

1. Ambient (§4.1), then clear the target to `BackgroundColor`.
2. Backdrop sprites in screen space, linear wrap (§5).
3. In one world-space batch (linear wrap): the **back** level objects with the background
   creatures interleaved by depth (`level-objects.md` §6.4–§6.5, `level-creatures.md` §12.6),
   then the water particle layers (§6), then the alpha-blended in-water particles that are
   outside hulls (or foreground) and have the **Background** draw order (`particles.md`
   §8.4; vanilla: `hydrosmoke`, `hydrosmokesmall`, `volcanosmoke`).
4. Level walls (§7), drawn directly with their own effects.
5. In a world-space batch (linear clamp): the **mid** level objects.
6. (`world-rendering.md` §3.2 step 5 continues: back structures of "draw behind subs"
   outposts, alpha and additive water particles behind subs, then the step-2 `scene`
   target — the back structures of all subs — composited on top.)

Consequences (derived): the walls cover the back objects, the creatures and the water
particles; mid objects lie over the walls; every submarine part (back structures here,
everything else in later steps) is drawn over the level walls, so a sub pushed into a wall
is shown on top of it, and characters and items outside a sub are drawn over the walls too.
The whole background target stays visible in LOS-hidden areas (×LOS colour, §4.5).

### 4.3 Main scene (step 6)

After the deformable/"draw last" character batch, the **front** level objects (z < −1) are
drawn into `scene` in a world-space batch (linear clamp; `level-objects.md` §6.5). They are
therefore in front of characters, items and the sub's back structures, but **behind** the
sub's damageable walls (composited in step 10) and the over-water entities (step 11), and
they are seen through the outdoor water quad (distorted and tinted, step 9) like the rest of
`scene`.

### 4.4 Lighting

- The whole level (background target content and front objects) ends up in `final` and is
  multiplied by the light map in step 13 (`final ← 2 · lightMap · final`). With no lamp
  nearby a level pixel is `2 · ambient ÷ 255 · pixel`.
- Level light sources: level object lights and background creature light sprites are
  **background lights** (`world-rendering.md` §4.5 step 3): drawn into the light map before
  the hull rectangles black it out, so they never light hull interiors.
- Lights whose world position is above the level top (y > H) are skipped.
- **Level walls are neither light occluders nor LOS occluders.** The only convex hulls are
  those of structures with `castshadow`, doors and docking ports (`world-rendering.md` §4.7);
  no level wall, extra wall, level object or barrier creates one. Light passes through level
  walls and the player sees through them (a creature inside a wall is visible if lit).
- Lighting disabled: no multiply; the level is drawn at its unlit colours.

### 4.5 Line of sight

The LOS overlay (step 15) replaces hidden pixels with the background target × LOS colour, and
the LOS colour is derived from this frame's ambient (incl. flash, `world-rendering.md` §5.4).
Hence in hidden areas: the clear colour, backdrop, back and mid objects, background creatures,
water and background particles and the level walls remain, darkened to about the ambient
(undistorted and untinted by the water quad, which only `final` received); front objects and
the barriers (§8) are replaced.

### 4.6 After lighting (step 14 batch)

In the batch of the character front overlays (non-premultiplied, linear wrap, world space),
after them and the light debug drawing: the level's debug overlay (cells etc., only with debug
drawing) and, **always**, the top and bottom barriers (§8). They are not lit by the light map
(they use the ambient as their tint instead) and are covered by the LOS overlay.

### 4.7 Post-processing and camera

The level's aberration share and the collapse effect (§11) feed `world-rendering.md` §7 and
`camera.md`. Submarines whose world y is below the level's maximum entity depth (−1 000 000)
are not drawn.

---

## 5. Backdrop sprites (screen space)

Drawn only when the set has a `BackgroundTop` sprite; otherwise nothing (even if `Background`
exists). Let S = the top sprite's height in texels (2048 in vanilla), used as the tile **width
and height for both sprites**. b = (camera view centre x, −camera view centre y) × 0.05
(texels). If b.y ≥ S: nothing.

1. If b.y < 0: the top sprite's source rectangle becomes (trunc(b.x), trunc(b.y), S,
   trunc(min(−b.y, S))) and it is tiled (`map-entity-prefabs.md` §2.8; texture coordinates
   outside the texture wrap) from the screen's top-left over (screen width,
   min(−b.y, screen height)).
2. If −b.y < screen height and a `Background` sprite exists: its source rectangle becomes
   (trunc(b.x), trunc(max(b.y, 0)), S, S) and it is tiled from (0, trunc(−b.y) if b.y < 0
   else 0) over (screen width, trunc(min(ceil(S − b.y), S))).

Tint `BackgroundTextureColor`, no transform, linear wrap. The source origin is truncated to
whole texels, so the backdrop moves in 1-texel steps (one step per 20 world units of camera
motion). The source rectangles are stored back on the shared sprites (no visible effect).

Worked example (Cold Caverns, 1920×1080): camera at y 30 000 → b.y = −1500: the top sprite
covers the upper 1080 rows (band min(1500, 1080)), the background is not drawn (−b.y ≥ 1080).
Camera at y 10 000 → b.y = −500: top band rows 0–499 show the top texture's rows 1548–2047;
the background follows from row 500 with its rows from 0. Camera at y −45 000 (abyss) →
b.y = 2250 ≥ 2048: no backdrop, only the clear colour.

## 6. Water particle layers (world space)

### 6.1 Drawing

Nothing when the set has no `WaterParticles` sprite or zoom ≤ 0.05. T = the particle
texture's size (texels), k = `WaterParticleScale`, o = the particle offset (§6.2),
origin = (V.x, −V.y) (top-left in batch coordinates). For layer i = 0…3:

1. s = 1 − 0.2 i; alpha a = InverseLerp(0.05, 0.1, zoom × s) (clamped to [0, 1]); a = 0 →
   skip.
2. n = (o − origin) × s + (V.w, V.h) × (1 − s) ÷ 2 − (256 i, 256 i).
3. Wrap n per axis into (−T × s, 0] by adding or subtracting **T × s** (note: not T × s × k).
4. Tile the sprite from origin + n over the size (V.w, V.h) − n with texture scale s × k and
   colour `WaterParticleColor` × a (all four channels scaled, truncated).

Quirk (reproduce): with k ≠ 1 the wrap period (T·s) differs from the drawn tile period
(T·s·k); each time step 3 wraps, the pattern jumps by T·s, i.e. by 1/k of a tile (half a tile
in the Hydrothermal sets, k = 2; a third with k = 3). The wrap happens whenever the camera
moves by T along an axis (from the −origin term) or the scroll crosses a multiple. With k = 1
the wrap is invisible.

### 6.2 Offset

o starts at (0, 0) per level. Each tick (§3.2 step 7): o += (v.x, −v.y) × k × dt, then each
axis := remainder (sign of the dividend) by T × k. Without a level the test mode advances the
same offset by `WaterParticleVelocity` directly (`world-rendering.md` §3.5).

Worked example (`wastesbasic`, T = 1024, k = 2, velocity `0,25`, no currents, v settled):
o.y decreases by 50 per second and wraps at −2048. Layer 0 tiles are 2048 world units;
the four layers have tiles 2048, 1638.4, 1228.8, 819.2 and fade out below zoom 0.1, 0.125,
0.1667, 0.25 respectively (all gone at zoom ≤ 0.05). At zoom 1 all four are fully opaque
(× the texture's own, nearly zero, alpha).

---

## 7. Level walls

### 7.1 Three materials

All wall meshes are drawn with fixed-function-style effects: vertex colour on, lighting off,
fog off, world transform = the camera's shader transform (`world-rendering.md` §2.1, incl.
the camera rotation) followed by an orthographic projection of the backbuffer size with near
−1 and far 100 (wall z is 0.9–1.0, inside it; no depth buffer exists, z has no visible
effect). Back-face culling is off. Sampler slot 0: linear, wrap in both axes.

| Material | Texture | Colour factor | Used for |
|---|---|---|---|
| fill | none | vertex colour | static fill triangles |
| wall | wall texture | texture × vertex colour | static wall band, extra wall triangles, destroyed overlay |
| edge | edge texture | texture × vertex colour × **0.8** (RGB) | edge strips |

Effect alpha α (1 except for fading destructible walls and the destroyed overlay): the
material's RGB factor is **multiplied by α** and its alpha factor is α, so the shader output
is (texture × vertex colour × factor × α, texture.a × vertex.a × α). The blend state is the
one left by the preceding sprite batch, non-premultiplied (src·srcA + dst·(1 − srcA)); a
fading wall therefore contributes colour × α² over (1 − α) of the background (derived).

### 7.2 Static walls: buffers and grouping

The client builds one mesh triple per wall batch (`level-generation.md` §18.3, §19.1): fill
triangles (black), wall band (outer `WallColor` → inner black, z 0.9), edge strips
(`WallColor`, z 0.9), with the batch's textures: the cave's `Wall`/`WallEdge` when the batch
belongs to a cave whose parameters define them, otherwise the set's. Batches are merged by
**texture pair**: a batch whose (wall texture, edge texture) pair equals an existing group's
is appended to that group (its fill to the group's fill, band to band, edge to edge);
otherwise it starts a new group at the end. Groups keep first-appearance order (main batch
first, then caves in cave order).

Drawn every frame without culling, per group in order: all fill triangles, then all wall band
triangles with the group's wall texture, then all edge strips with the group's edge texture.
So within a group the fills of every batch lie under every band and every edge strip; the
next group is drawn over the previous one.

### 7.3 Order of all wall drawing

1. **Destructible extra walls** (cave destructible chunks, floating ice chunks, ice spires —
   in the extra walls list order — then the unsynced fragments in their list order), skipping
   destroyed ones and those failing the visibility test (§7.5). Per wall: wall triangles (§7.4),
   then the destroyed overlay if damaged, then its edge strips.
2. **Static groups** (§7.2).
3. **Other extra walls** (vanilla: only the sea floor wall), skipping invisible ones: per wall
   its wall triangles (the set's `Wall` texture, α = 1) then its edge strips (the set's
   `WallEdge` texture).

Consequence: destructible walls are drawn **behind** the static level walls: where a spire
grows out of a wall or a cave chunk touches it, the wall's edge strip covers the chunk's edge.

Early-out quirk: when no static group exists (no static batch had vertices — vanilla
`endlocationoutpost`, `NoLevelGeometry`), **nothing** of §7.3 is drawn, extra walls included,
although their bodies collide (reproduce; UNVERIFIED §19.5; "Decisions for the user" 1).

### 7.4 Extra wall meshes and destructible walls

Extra wall meshes (`level-generation.md` §19.3) are body-local: drawn with the body transform
(translation of the body position in display units; plus the body rotation unless the body
has fixed rotation) before the camera transform. Their wall triangles carry the wall's colour
over the whole polygon (no band, no black fill): white for every destructible wall (chunks,
spires, fragments), `WallColor` for the sea floor. UV = body-local position ÷
`WallTextureSize`, so the texture moves and turns with the body.

Destructible wall textures at **draw** time (the mesh's stored textures are ignored):
- wall triangles: `DestructibleWall` if the set has it, else `Wall`; α = the wall's alpha;
- edge strips: `DestructibleWallEdge` if present, else `WallEdge`; α = the wall's alpha;
- **destroyed overlay**, when damage > 0: `WallDestroyed` (no fallback; a set without it
  cannot show the overlay — every vanilla set has it), α = lerp(0.2, 1, damage ÷ max health)
  × the wall's alpha, drawn over the wall triangles with the wall mesh still bound but with
  the **edge mesh's** triangle count (quirk). Abyssal draws the first min(edge triangle count,
  wall triangle count) triangles of the wall mesh: when the edge mesh is larger (the usual
  case: 6 vertices per solid edge against 3 per fan triangle) the whole wall is overlaid and
  the original's extra triangles read past the buffer (zero vertices on Direct3D, degenerate,
  invisible; UNVERIFIED §19.3).

Alpha of a destructible wall: 1, except during the last second of a fade-out (fragments: 20 s
fade-out): clamp(duration − timer, 0, 1). Fragments start with damage = max health, so they
always show the full overlay (α 1 × alpha).

Client meshes of destructible walls: the edge strips get z = an **unsynced** draw in
[0.9, 1.0) (§14), drawn once per mesh build (no visible effect). Spires: the constructor builds
the mesh, then the client marks the spire's base edge (the one on the original wall edge)
non-solid and **rebuilds** it — no edge strip along the base (two z draws per spire).

### 7.5 Visibility test of extra walls

Per fixture of the wall's body: the fixture's box as computed when the fixture was created
(the body was then at the origin with angle 0, so it is body-local; later moves do not update
the stored copy), offset by the current body position (rotation ignored), in sim units. The
wall is drawn if any box overlaps the view rectangle (sim units; box left ≤ V.right, box
bottom ≤ V.top, box right ≥ V.left, box top ≥ V.bottom). Abyssal may cull conservatively or
not at all; the only visible consequence of the original's test is that a rotated fragment
near the view border can vanish a frame early (negligible).

### 7.6 Texture mapping

- **Wall band, fill-free extra wall triangles**: u = x ÷ `WallTextureSize`, v = y ÷
  `WallTextureSize` with world (static) or body-local (extra walls) coordinates, **Y up**:
  the texture's row index grows upward on screen, i.e. it appears vertically mirrored
  compared with an image viewer. Do not "fix" it. Vanilla: 512 units per repeat; a 1024²
  texture is shown at 2 texels per unit, the Great Sea's 512² at 1.
- **Edge strips** (`level-generation.md` §19.2): u from the polar angle around the cell's
  bounding-box centre, repeats = max(trunc(circumference ÷ 2 ÷ `WallEdgeTextureWidth`), 1) —
  the **parameter**, also for cave batches, not the texture width; the stretch guard uses the
  same parameter. v = 0 on the outer side (`WallEdgeExpandOutwardsAmount` outside the
  physical edge), 1 on the inner side; the whole texture height spans the strip.
- Worked example (Cold Caverns): a cell with circumference 6000 → repeats = trunc(6000 ÷ 2 ÷
  1024) = 2: one 4096-texel repeat per 3000 units of perimeter (≈ 1.37 texels per unit). An
  edge of length 400 whose angular span gives u2 − u1 < 400 × 0.1 ÷ 1024 ≈ 0.039 (span below
  ≈ 0.12 rad) gets u2 = u1 + 400 ÷ 2 ÷ 1024 ≈ u1 + 0.195 instead. The strip is 128 units
  outward + up to 128 inward (at least 100): 512 texel rows over ≈ 256 units.

### 7.7 Colours on screen (worked)

Cold Caverns at k = 1, lighting on, no lamp: a wall band texel of grey 128 at the physical edge
shows 2 × (4,6,8) ÷ 255 × 128 ≈ (4, 6, 8); 1000 units inside the band it has faded to black;
beyond it the black fill. The same texel in an edge strip shows × 0.8 ≈ (3, 4, 6). In a lamp's
cone (light map saturated) the band shows up to 2 × its unlit colour, clamped.

**Decided 2026-12-21 (coordinator; design decisions delegated by the user):** reproduce the
original — on levels without static wall geometry the extra walls stay solid and undrawn, behind a
named constant so it can be switched if the in-game check (§19 item 5) shows otherwise.

---

## 8. Top and bottom barriers

Drawn every frame in the §4.6 batch with the set's `WallEdge` texture (tw × th texels;
vanilla 4096 × 512) and colour c = the current ambient (lighting on) or `WallColor`
(lighting off). Out = `WallEdgeExpandOutwardsAmount`.

**Top**, when V.y ≥ H − 1024:
- x0 = Round(V.x − tw, tw) (multiples of tw, rounding toward zero; always ≤ V.x); width =
  (V.w integer-divided by **1024** + 4) × tw.
- A black filled rectangle from world y V.y down to H + 60, x0 to x0 + width (when V.y < H +
  60 its height is negative and it lands outside the view: nothing visible).
- The edge texture stretched over x0…x0 + width (u 0 → width ÷ tw, wrapping) and world y
  H − out … H − out + th, with v running 0 → −1 from top to bottom (wrap): the texture is
  vertically mirrored, its outer row (v = 0) facing down into the level.

**Bottom**, when V.bottom < `SeaFloorTopPos` + 1024:
- x0 = Round(V.x − tw, tw); width = (V.w integer-divided by **tw** + 4) × tw.
- A black filled rectangle from world y `BottomPos` − 60 down to V.bottom − 60 (invisible when
  V.bottom > `BottomPos`).
- The edge texture over world y `BottomPos` + out − th … `BottomPos` + out, upright (outer
  row at the top, facing up into the level).

Not lit by the light map, covered by LOS; the black fills are pure black after lighting.
Worked example (H = 60 000, 1920×1080 at zoom 1, camera y 59 800): V.y = 60 340 ≥ 58 976 →
drawn; black from 60 340 down to 60 060; strip from 59 872 to 60 384; width (1 + 4) × 4096 =
20 480 from x0 = Round(V.x − 4096, 4096). At zoom 0.1 (V.w 19 200) the top width is
(18 + 4) × 4096 = 90 112 and the bottom width (4 + 4) × 4096 = 32 768.

---

## 9. Level objects and background creatures

Fully specified in `level-objects.md` §6 (per-object setup, per-tick update of only the
visible objects, swing and scale pulse, background lights with parallax, emitters, sounds,
positional deformation pushed by triggers, the 2000-unit object grid and the three visible
lists of at most 600, refresh rules, layer split by z, parallax 0.0001 × z, depth tint toward
`BackgroundTextureColor`, batches and restarts) and `level-creatures.md` §12.6 (creatures in
the back list, fade toward `BackgroundColor`, flashes, light sprites in the light map). Nest
objects (`level-objects.md` §4.9) are ordinary level objects for drawing. Triggers affect
drawing through the active prefab override (sprite, swing, pulse, lights, emitters, sounds),
trigger-bound lights/emitters/sounds, the positional deformation push, and the water flow
sum of §3.2.

Additions from this spec:
- Placement in the frame: §4.2 (back, mid), §4.3 (front), §4.4 (lights), §4.5 (LOS).
- A deformable sprite is drawn **immediately** with its own shader, while ordinary sprites of
  the same batch are queued until the batch ends; this is why the batch restarts whenever an
  object with a deformable sprite follows one without (or the reverse). Within a run of
  objects that all have deformable sprites, every deformable sprite of the run is therefore
  under every ordinary sprite queued in that run (derived; reproduce the visible order).

## 10. Flash

Only when `FlashInterval.y` > 0 (vanilla: `endlocationoutpost`). State: cooldown (starts 0),
timer (starts 0), colour (starts transparent black).

Per tick (§3.2 step 3):
1. cooldown −= dt; if ≤ 0: timer := 1; play the flash sound (if any) non-positionally at gain
   1 in the default category (instance limit as `world-audio.md` §4.7); cooldown :=
   **unsynced** `Range(FlashInterval.x, FlashInterval.y)` (float). So the first flash comes on
   the first tick of the round.
2. If timer > 0: brightness = 1.1 × timer − 0.1 × M(T, 0.66 T) (T = total time, `perlin-noise.md`
   §3.2); colour := `FlashColor`.Multiply(clamp(brightness, 0, 1)); timer −= 0.5 × dt (a flash
   lasts 2 s). Else colour := transparent black.

The colour is added to the ambient (§4.1 step 5). An external "flash" request (the end
mission) sets timer := 1; it shows only on levels that flash at all, because the colour is
computed only there.

Worked example (`endlocationoutpost`, k = 1, ambient `32,16,0`, flash `102,102,255,255`):
timer 1 → brightness ∈ [1.0, 1.1] → full colour → ambient `134,118,255`; timer 0.5 with
M = 0.5 → brightness 0.5 → `51,51,127,127` → ambient `83,67,127`; after 2 s back to `32,16,0`.
The next flash follows 10–60 s later (the cooldown counts from the flash start).

## 11. Chromatic aberration share and the collapse effect

### 11.1 Aberration share

A strength in [0, 100] (setter clamps), decaying 10 per second (§3.2). The post-process adds
(−0.03, −0.015, 0) × strength to the aberration vector, **independently of the chromatic
aberration setting** (only the base `(−0.02, −0.01, 0)` is gated by it; `world-rendering.md`
§7). Sources: the collapse effect (§11.2, 50 × the requested value) and the end mission's
boss-death cinematic (5 × the cinematic timer, i.e. up to 100 at 20 s).

### 11.2 Collapse effect

A strength (decays 1 per second, §3.2) and an origin. Set by:
- a status effect property on a character (`collapseeffectstrength`; vanilla: the end boss
  projectile, value 1.3, `alienitems.xml`), only for the **controlled** character: strength =
  clamp(value, 0, 1); origin = its submarine's world position, else its own; camera shake =
  max(strength³ × 100, current shake); camera rotation = strength × (M(0.01 T, 0.05 T) − 0.5);
  aberration share = 50 × value (unclamped value, then the [0, 100] clamp);
- the end mission after the boss dies (each tick while the cinematic runs, timer t in
  seconds, nominal length 20 s): camera shake clamp(t³, 5, 200); camera rotation =
  max((t − 5) × 0.05, 0) + (M(0.1 t, 0.05 t) − 0.5) × 0.5 × t ÷ 20; a flash request when an
  **unsynced** `Range(0, 100)` < t (probability t % per tick); aberration share 5 t; origin =
  the boss's world position; strength t ÷ 20 (no clamp here; it exceeds 1 after 20 s).

While strength > 0: every item and structure that is not in a **player** submarine is drawn
offset by (origin − its draw position) × strength^lerp(1, 4, (id mod 1000) ÷ 1000) +
100 × strength × (M(0.1(T + id), 0.5(T + id)) − 0.5, M(0.1(T + id), 0.1(T + id)) − 0.5),
and entity culling uses the union of the view and the whole level. Level walls, level objects
and characters are not moved.

## 12. Particles and sounds of the level presentation

The level renderer itself creates no particles and plays only the flash sound. Elsewhere:
level object emitters and sounds (`level-objects.md` §6.2), destructible wall hit particles,
fragment particles and the `icebreak` sound (`level-generation.md` §24.2), background-order
particles drawn only in the level background (§4.2 step 3, `particles.md` §8.4).

## 13. Sonar

What the sonar shows of the level (walls, extra walls, objects, currents): `sonar-level-content.md`.

## 14. Random number use

All client-side, none on the synced stream (`random.md` §3.1):

| Draw | Stream | When, order |
|---|---|---|
| Destructible wall edge-strip z, [0.9, 1.0) | unsynced | each client mesh build of a destructible wall: cave chunks (stage 13), floating chunks (15), spires twice (17), fragments at destruction; no visible effect |
| Flash cooldown `Range(x, y)` | unsynced | after each flash (§10) |
| End-mission flash request `Range(0, 100)` | unsynced | each tick of the boss-death cinematic |
| Level object swing/pulse phases, emitters, sound pitch | unsynced | `level-objects.md` §6.1–§6.2 |
| Background creatures | client-only stream, then unsynced | `level-creatures.md` §12.3–§12.5 |
| Wall hit and fragment particles | unsynced | `level-generation.md` §24.2 |

Abyssal may use any local generator for all of them (free per `random.md` §8), but must never
draw them from the synced streams.

## 15. Edge cases and quirks

1. No `BackgroundTop` → no backdrop at all (§5).
2. Backdrop tiles are S × S with S from the top sprite (§5).
3. Water particle wrap ignores `WaterParticleScale` (§6.1, reproduce).
4. Static groups by texture pair (§7.2); destructible walls behind static walls (§7.3).
5. No static group → no extra walls drawn (§7.3).
6. Destroyed overlay drawn with the edge mesh's triangle count (§7.4).
7. Fading walls darken by α² (§7.1).
8. Flash request without a flash interval has no effect (§10).
9. Light map ambient lags one frame (§4.1).
10. Barrier strip widths: top uses V.w ÷ 1024, bottom V.w ÷ tw (integer divisions, §8).
11. A batch whose wall band would be empty makes the original throw while generating (no wall
    vertices); not reachable with vanilla data. Abyssal reports it and skips that batch.
12. Missing textures: a missing `Wall`/`WallEdge` of the set is a content error (the set
    cannot be drawn); Abyssal reports it and draws the untextured parts (fill) only.

## 16. Exact vs free

- **Exact**: layer order of §4 and §7.3, grouping of §7.2, colours and factors (0.8, α rules,
  ambient arithmetic incl. truncation, flash formula), backdrop and particle arithmetic incl.
  the quirks, barrier geometry, `WavePos` and offset updates, which textures are used where,
  UV rules.
- **Free**: culling (draw more is fine), buffer layout, how the meshes are uploaded, sampler
  implementation details (linear, wrap), the unsynced generator, summation order of the flow
  sum, the debug overlay of cells.

---

## 17. Worked examples (summary)

- Ambient vs depth: §4.1 table and `coldcavernsbasic` depths.
- Backdrop positions: §5 (Cold Caverns).
- Water particles: §6.2 (`wastesbasic`).
- Wall UVs and colours: §7.6, §7.7 (Cold Caverns).
- Barriers: §8.
- Flash: §10 (`endlocationoutpost`).

## 18. Test plan

### 18.1 Unit tests (hand-written fixtures)

- Ambient: the §4.1 table (all rows, k = 1, 0.8, 0.6, 0.3, 0.1) from the byte inputs; flash
  addition saturates (e.g. `200,200,200` + `102,102,255`).
- Flash timeline with a scripted generator and a constant M: first flash at tick 1, colours at
  timer 1 / 0.5 / 0, cooldown from the scripted draw, no update when `FlashInterval.y` ≤ 0.
- Water flow: velocity ramps from 0 by lerp(dt); the target adds the largest flow per object
  (fixture triggers); `WavePos` −= (0, 1)·dt + v·dt per tick.
- Particle layers: offsets, wrap with k = 1 and k = 2 (the half-tile jump at the wrap), alpha
  per layer at zooms 0.04, 0.06, 0.08, 0.12, 1.
- Backdrop: the §5 example positions (band heights, source rows), no top sprite → nothing,
  b.y ≥ S → nothing, truncation of b.
- Wall drawing order: fixture level with a main batch and two caves sharing a texture pair and
  one with another pair, a spire, a floating chunk, a fragment and the sea floor: the emitted
  draw list order (§7.2–§7.3), textures per item, α values (fragment at fade timer 19.5 →
  0.5), the overlay triangle count rule, the early-out with no static group.
- Edge factor 0.8, α premultiplication of the material colour, extra wall transform with and
  without fixed rotation.
- Barriers: rectangles and UV ranges for the §8 example and the zoom 0.1 widths; nothing drawn
  when the view is far from both.

### 18.2 Screenshot comparisons the user can take with the original

Use the same seed and parameter set in both (campaign or mission mode), the console commands
`freecam`, `lighting`, `los`, `debugdraw`, and pass the same camera position to Abyssal
(`play --camera`). Take each with lighting on and once with `lighting` off.

1. **Wall look** (any biome, freecam at zoom 1 next to a main-path wall): band texture scale
   (2 texels/unit), mirrored orientation, edge strip 80 % brightness, fade to black 1000 units
   inside, black fill.
2. **Cave textures**: a cave mouth where cave and biome walls meet (texture switch; later group
   drawn over the earlier one).
3. **Ice spire base** (`Europan Ridge`, a spire in view): the level wall's edge strip lies over
   the spire's foot; no edge strip along the spire base.
4. **Damaged ice** (`explosion` console command at a cave chunk or spire): the `DestroyedWall`
   overlay grows with damage over the whole chunk; fragments after destruction show the full
   overlay and fade out in their last second (record a short video).
5. **Depth darkening**: lighting on, LOS on, camera at the level top, middle and bottom of
   `coldcavernsbasic`; measure a hidden area (= clear colour × LOS colour) and a lit-free wall
   texel; compare with §4.1.
6. **Backdrop**: Cold Caverns at camera y 30 000 (top band only) and 10 000 (band + background
   boundary at screen row 500).
7. **Water particles**: Hydrothermal Wastes, freecam moving slowly to the right at zoom 1:
   watch for the half-tile jump of the particle pattern every 1024 units of movement (§6.1).
8. **Top barrier**: freecam to the level top: black above, mirrored edge strip, not lit by a
   nearby lamp, colour ≈ ambient.
9. **Flash**: the final outpost level (`endlocationoutpost`): thunder at round start, ambient
   flash for 2 s, next one 10–60 s later.
10. **Level layers vs LOS**: in a hidden area back/mid level objects and walls stay visible
    (darkened); front objects (z < −1) disappear.
11. **Currents**: park at a main-path current: water distortion and particles stream with the
    current (compare direction and speed over 10 s).

## 19. UNVERIFIED

1. Whether the shipped build matches reference commit 0ff1b79 in `LevelRenderer.cs`, the client
   `Level.cs`, `LevelWall.cs`, `DestructibleLevelWall.cs`, `LevelGenerationParameters.cs` and
   `CaveGenerator.cs`. Check: probe IL comparison (`random.md` §9.4), or the screenshots of §18.2.
2. The ambient round trip for `4,16,4` → `3,16,3` at k = 1 (single-precision rounding of the
   lightness and saturation). Check: probe call of the two colour conversions on `4,16,4`.
3. The overlay read past the wall mesh (§7.4) is invisible on Direct3D (zero vertices) and on
   the Linux/macOS OpenGL builds. Check: §18.2 item 4 on Windows and Linux.
4. The water particle jump (§6.1) is visible as described. Check: §18.2 item 7.
5. No extra walls are drawn in `endlocationoutpost` (§7.3) — the floating ice chunks of that
   set (count 20) would be invisible if placed. Check: freecam in the final outpost level near
   the sea floor and wherever the sonar shows chunks.
6. The first flash at the first tick of the round and the thunder sound. Check: §18.2 item 9.
7. The deformable-sprite ordering inside a run (§9) matches on screen. Check: a Europan Ridge
   area with several deformable plants overlapping ordinary ones.
8. The end mission runs in the end location's outpost level (`endlocationoutpost`), so its flash
   requests are visible. Check: the boss-death cinematic shows blue flashes.

## Decisions for the user

1. **Invisible extra walls on geometry-less levels** (§7.3 early-out). Reproducing it makes the
   sea floor and any ice chunks of `endlocationoutpost` invisible but solid, exactly like the
   original; drawing them would look better but differ. Recommended: reproduce (compatibility
   first), behind a named constant so it can be changed if the check of §19.5 shows otherwise.

## 20. Implementation status (Abyssal)

State on 2026-12-22. Code: `crates/abyssal-render/src/level/` (`scene.rs`: draw order and
textures; `barriers.rs`; `mod.rs`: the pass), `crates/abyssal-render/shaders/level.wgsl`,
`crates/abyssal/src/view/level.rs` (scene and per-frame walls), `view/level_effects.rs`
(water scroll, flash, ambient), `view/level_objects.rs` (level objects), `view/biome.rs`
(backdrop, particle layers), `view/audio/level_objects.rs` (object sounds, thunder). The
numbers are those of the difference list this section held before.

1. **Static wall order** (§7.2): done.
2. **Extra wall order** (§7.3): done.
3. **Destructible textures** with their fallbacks (§7.4): done.
4. **Destroyed overlay** (§7.4), with the triangle-count rule: done. **Fragments** (2026-12-22):
   `crates/abyssal/src/view/ice_fragments.rs` takes them from the simulation
   (`Simulation::take_level_wall_events`), moves them (they touch nothing: their bodies have no
   collision category) and makes the particles of hits and breaks; `LevelScene::pieces` draws
   them between the destructible and the static walls. Install test `ice_falls_to_pieces`.
5. **Fade-out** with the α² look (§7.1): done; only fragments fade in vanilla (see 4).
6. **Edge factor 0.8**: done.
7. **Camera rotation**: done for every world pass, not only the level: the spin of `camera.md`
   §3.3 was computed but no shader applied it. The outdoor water quad always covers the
   screen and its bump pattern does not turn (the original turns the quad with the view,
   which leaves its corners uncovered). Marks of the HUD at places in the world turn with the
   view (2026-12-22, `HudCamera::rotation`), what is drawn at them stays upright.
8. **Early-out** (§7.3): done, constant `DRAW_EXTRA_WALLS_WITHOUT_STATIC`.
9. **Ambient** (§4.1): done, incl. truncation, flash, the one-frame lag of the light map and
   the LOS colour.
10. **Backdrop** (§5): done.
11. **Water particles** (§6): done, incl. the wrap quirk, the ramp from rest and the flow of
    visible objects' triggers at full strength (the fluctuation of `level-objects.md` §5.3
    needs the trigger runtime).
12. **Background order** (§4.2, §4.3): back, mid and front level objects and the
    Background-order particles are drawn. The background
    creatures (`level-creatures.md` §12) swim between the back objects (2026-12-22). What
    triggers control: `level-objects.md` §16.
13. **`WavePos`** (§3.4): done (outdoor and indoor pattern, surface sines, post-process
    distortion offset). It restarts at zero with every round.
14. **Barriers** (§8): done.
15. **Flash** (§10): done with its sound, and the end mission's extra flashes.
    **Aberration share** (§11.1): done, both sources. **Collapse effect** (§11.2): done
    2026-12-22 (`crates/abyssal/src/view/end_scene.rs`): in a level of the end biome every item
    and structure outside the player's submarines has its own entry in the renderer's table of
    submarine offsets, so the static scene moves on the GPU; items drawn per frame are moved on
    the CPU. Wires, door leaves, lights, shadows and hull water of the ruin stay where they are,
    **as in the original** (checked in the source 2026-12-22: only the sprites of `Item` and
    `Structure` take the offset; components, light sources, hulls and occluders do not). Pictures: test
    `the_last_level_falls_into_its_boss`.
16. **Culling**: extra walls outside the view are skipped (free).
17. **Time** (2026-12-22, release, 1920×1080, `time_a_crowded_level` in `view/level_scene_tests.rs`:
    world, level and objects; no characters, particles or line of sight): recording takes
    0.3–0.8 ms per frame, submitting 0.6–1.4 ms, at the places with the most objects (up to 686)
    and lights (up to 496) of Cold Caverns, Europan Ridge and Great Sea. No frame of a trip through a
    level records longer than 0.6 ms. The first frame loads all textures and takes 310–440 ms;
    the "10 ms per frame" noted before was most likely the mean of a short run with that frame in it.

## 21. Cross-spec changes (applied 2026-12-21)

- `world-rendering.md` §3.4: details now here; §3.5: `WaterParticleVelocity` default `0,10`
  settled from the attribute default (was UNVERIFIED); §4.4: level walls are not occluders;
  §7: only the base aberration is gated by the setting.
- `level-generation.md` §19 (pointer, §19.2 points settled: "no neighbour" uses the cell
  centre, UVs use the `WallEdgeTextureWidth` parameter, the step-6 skip compares with the
  possibly adjacent-cell neighbour only; §19.3 textures at draw time), §25 (pointer), §28
  (level rendering specced), §33 Q8–Q9 answered.
- `level-objects.md` §6.5: pointer to the frame placement here.

## 22. Ledger notes (applied 2026-12-21)

`ledger/map.toml`:
- `C/Map/Levels/LevelRenderer.cs` — studying; notes replaced by a whole-file summary (update,
  background order, wall materials and order, destructible textures and overlay quirk,
  barriers) with this spec's sections and the pointer to §20.
- `C/Map/Levels/Level.cs` — studying; appended: ambient arithmetic, clear, front objects,
  barriers (§4.1, §4.3, §8).
- `C/Map/Levels/LevelWall.cs`, `C/Map/Levels/DestructibleLevelWall.cs` — appended: draw
  transform, visibility test, alpha, overlay, draw order (§7.1, §7.4–§7.5).
- `C/Map/Levels/LevelGenerationParameters.cs` — appended: backdrop and particle rules with a
  level, the wrap quirk (§5–§6).
- `C/Map/Levels/CaveGenerator.cs` — appended: `level-generation.md` §33 Q8–Q9 answered (§7.6).
- `C/Map/Levels/LevelObjects/LevelObject.cs`, `LevelObjectManager.cs`, `LevelObjectPrefab.cs`,
  `LevelTrigger.cs` — todo → studying, with the `level-objects.md` §15 client notes plus this
  spec's frame placement, immediate deformable drawing and flow-sum notes.
- `C/Map/Levels/WaterRenderer.cs` — appended: `WavePos` rules (§3.4).
- `C/Map/MapEntity.cs` — appended: collapse offset (§11.2).
- `S/Map/Levels/LevelGenerationParams.cs` — appended: visual attributes, sprite children,
  flash sound (§2).

`ledger/screens.toml`:
- `C/Screens/GameScreen.cs` — appended: level parts of the frame, ungated aberration share
  (§4, §11.1).

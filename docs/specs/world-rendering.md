# World rendering: frame composition, camera, lighting, line of sight, water (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
client draws the game world around and inside a submarine, so that Abyssal can
reproduce the same image with its own wgpu passes (`docs/ARCHITECTURE.md` §9). Written
in our own words; no code or shader code copied. Facts marked "derived" follow from
reading the code (or measuring install data) but have not been compared on screen yet.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `SH/` = `Barotrauma/BarotraumaClient/Shaders/`,
`L/` = `Libraries/`. Install paths are relative to the game folder.

Colours are written as 8-bit RGBA unless noted; "×" on colours is per-channel
multiplication with channels in 0..1.

## Sources

- `C/Screens/GameScreen.cs` (render targets, pass order, LOS colour, post-process selection)
- `S/Screens/GameScreen.cs` (camera target selection, initial camera position, update order)
- `C/Screens/SubEditorScreen.cs`, `C/Screens/EditorScreen.cs` (editor draw path, editor
  camera, editor ambient light, background colour)
- `C/Camera.cs` (transforms, zoom, free camera, follow camera)
- `C/Map/Lights/LightManager.cs` (light map, limb light map, highlight map, LOS texture,
  hull darkening, halo, light limits, multiplicative blend state)
- `C/Map/Lights/LightSource.cs` (light parameters, brightness animation, light volume
  generation, recalculation rules, light sprites)
- `C/Map/Lights/ConvexHull.cs` (shadow-casting rectangles, LOS segments, LOS shadow and
  penumbra geometry)
- `C/Map/Levels/WaterRenderer.cs` (water and air passes, distortion constants, water colour)
- `C/Map/Hull.cs`, `S/Map/Hull.cs` (water surface, waves, hull geometry for water and air,
  hull ambient light)
- `C/Map/Structure.cs`, `S/Map/Structure.cs`, `S/Map/StructurePrefab.cs` (back/front
  split, damage drawing, drop shadows, convex hull creation)
- `S/Map/MapEntity.cs`, `C/Items/Item.cs` (draw-below/over-water rules)
- `C/Map/Submarine.cs` (culling, back/front/damageable draw lists)
- `C/Items/Components/Door.cs`, `S/Items/Components/Door.cs`,
  `S/Items/Components/DockingPort.cs` (other convex hull owners)
- `C/Items/Components/LightComponent.cs`, `S/Items/Components/Signal/LightComponent.cs`
  (item lights: colour × brightness, `castshadows`, `drawbehindsubs`)
- `S/Items/Components/Turret.cs` (child light components, barrel rotation)
- `C/CameraTransition.cs`, `C/GameSession/GameModes/SinglePlayerCampaign.cs`,
  `C/GameSession/GameModes/MultiPlayerCampaign.cs`, `S/GameSession/GameSession.cs`
  (round-start LOS fade-in, LOS enable at round start)
- `S/Extensions/IEnumerableExtensions.cs`, `S/Utils/Rand.cs` (test-mode biome pick)
- Install (read only, measured): `Content/Map/Biomes/**/*.xml` (biome colours),
  `Content/Effects/losshader*.xnb` (shipped LOS shader, same maths as the source)
- `C/GameSession/GameModes/TestGameMode.cs`, `C/Map/Levels/LevelGenerationParameters.cs`,
  `S/Map/Levels/LevelGenerationParams.cs` (level-less background, ambient, water particles)
- `C/Map/Levels/Level.cs`, `C/Map/Levels/LevelRenderer.cs` (level background path, depth
  darkening, wave scrolling, flash colour, chromatic aberration from level)
- `C/Utils/GraphicsQuad.cs` (full-screen quad, half-pixel offset)
- `C/Utils/TextureLoader.cs` (textures are not premultiplied)
- `C/GUI/GUI.cs` (`ReferenceResolution`, `UIWidth`)
- `S/Settings/GameSettings.cs` (graphics defaults; see `settings.md`)
- `S/Timing.cs` (fixed 60 Hz update, draw interpolation)
- `L/Farseer Physics Engine 3.5/ConvertUnits.cs` (display/sim ratio)
- `L/BarotraumaLibs/BarotraumaCore/Extensions/ColorExtensions.cs` (colour multiply clamps)
- `L/XNATypes/Color.cs` (float → byte colour conversion truncates)
- Shaders (HLSL sources; the `_opengl` variants are the same maths):
  `SH/losshader.fx`, `SH/watershader.fx`, `SH/damageshader.fx`, `SH/postprocess.fx`,
  `SH/grainshader.fx`, `SH/blurshader.fx` (unused by the game screen), `SH/solidcolor.fx`
  (highlights only)
- Install (read only, measured): `Content/Lights/pointlight_bright.png`,
  `Content/Lights/penumbra.png`, `Content/Lights/visioncircle.png`,
  `Content/Lights/pointlight_rays.png`, `Content/Lights/lightcone.png`,
  `Content/Lights/alphaOne.png`, `Content/Items/Weapons/coilgun.xml` and
  `turrethardpoint.xml` (turret beam lights), the Humpback `.sub` (saved turret lights),
  `Content/Map/walldamage.png`,
  `Content/Effects/waterbump.png`, `Content/Effects/distortnormals.png`,
  `Content/UI/HighlightRaster.png`

Related specs: `settings.md` (`losmode`, `lightmapscale`, `visiblelightlimit`,
`chromaticaberration`, `radialdistortion`, `enablemouselook`, `subeditorbackground`),
`ui-style.md` (GUI scale, `ReferenceResolution`).

## 1. Conventions shared by all passes

### 1.1 Coordinates

- World units ("display units") are pixels at zoom 1. 100 display units = 1 physics
  (sim) unit (Farseer `ConvertUnits`, ratio 100).
- World Y points **up**. Screen Y points down. Sprites are submitted at `(x, −y)` and the
  camera transform (§2.1) flips back.
- Submarine entities store positions relative to their submarine; the drawn position adds
  the submarine's interpolated draw position.
- Rectangles of map entities use "top-left with Y = top edge, height extends downwards"
  in world space (so the bottom is `Y − height`).

### 1.2 Blend states used (XNA definitions)

| Name | Colour | Alpha |
|---|---|---|
| NonPremultiplied | src·srcA + dst·(1−srcA) | src + dst·(1−srcA) |
| AlphaBlend (premultiplied) | src + dst·(1−srcA) | same |
| Additive | src·srcA + dst | same |
| Opaque | src | src |
| Multiplicative (custom) | src·dst + dst·src = **2·src·dst** | src (default factors One/Zero) |

The alpha factors of NonPremultiplied are those of the graphics library bundled with the
game (One, InverseSourceAlpha; corrected 2026-12-22), not of XNA: a target that is opaque
stays opaque. A sprite batch started without a blend state uses NonPremultiplied.

Textures loaded from the install are **not** premultiplied, so sprites use
NonPremultiplied. Float colours are converted to bytes by truncation (`0.1 → 25`).
`Color.Multiply(f)` scales all four channels and clamps to 0..255. The **multiplication
operator** of a colour and a number (`colour × f`) scales **only the alpha** and leaves the
rgb alone; which of the two a rule uses changes the result, so this spec names it.

### 1.3 Sprite batches and depth

Sprite batches in "back to front" mode sort by sprite depth descending (depth 1 =
furthest back, drawn first). Deferred batches keep submission order. Render targets have
no depth buffer; ordering comes only from batch order and depth sorting.

### 1.4 Fixed update and interpolation

Game logic (camera movement, hull water, light brightness timers) runs at a fixed
60 Hz. Drawing interpolates camera position/zoom and physics draw positions between the
last two updates by the accumulator fraction.

## 2. Camera

Gameplay behaviour in detail (free and follow modes, offset amount, zoom, shake, spin,
transitions): `camera.md`. This section keeps the transforms and zoom limits; §2.3–§2.5
are summaries.

### 2.1 Transforms

Camera state: position `P` (world, centre of view), zoom `z`, rotation `r` (only
non-zero during shakes/impacts), backbuffer size `W×H`.

- **World → screen** (used by all sprite batches): a world point `(x, y)` maps to screen
  pixel `((x − Px)·z, (Py − y)·z)`, rotated by `r` about the origin, then offset by
  `(W/2, H/2)`. Screen → world is the inverse (with Y negated back).
- **Shader transform** (used for light volumes, LOS shadows, water geometry): maps a
  world point (Y up, no flip) to `((x − Px)·z, (y − Py)·z)` pixels from the screen centre,
  rotation `−r`; followed by an orthographic projection of size `W×H` to clip space. The
  extra uniform ×0.5 applied to that matrix in the original also scales `w` and has no
  visible effect.
- **World view rectangle**: width `W/z`, height `H/z` (truncated to integers), centred on
  `P`; used for culling and for many pass parameters.
- Light map, limb light map, highlight map and LOS texture are drawn with the sprite
  transform followed by a uniform scale of `lightmapscale` (they are smaller targets).

### 2.2 Zoom and resolution

- Limits: `MinZoom` default 0.1, `MaxZoom` default 2.0 (sub editor: 10). Setter clamps:
  `MinZoom` to 0.001..10, `MaxZoom` to 1..10. With debug draw on, the effective minimum is
  0.01 (free camera: 0.1 × MinZoom).
- **Global zoom scale** `g = |(UIWidth, H)| / |(1920, 1080)|`, where `UIWidth = W`
  except on ultrawide screens (aspect > 2.3), where it is `H·16/9`. When the resolution
  changes (including at construction), the current zoom, target zoom and previous zoom
  are multiplied by `g_new / g_old` (initially `g_old = 1`). So the default zoom equals
  `g`, and the visible world area is roughly 1920×1080 units at any 16:9 resolution.
- Because `MaxZoom` is not scaled, on large screens the camera cannot zoom in as far
  in world terms (e.g. at 3840×2160, `g = 2` and zoom stops at 2 = the 1080p "zoom 1"
  framing) (derived).
- `DefaultZoom` = 1.3 when mouse look (`enablemouselook`) is on, else 1.0, unless
  overridden (override clamped 0.5..2).

### 2.3 Free camera (no view target: editors, spectating, test mode without a character)

Per fixed update:

1. Speed = `20 / z` world units per update, ×2 while Left Shift is held, ×0.5 while Left
   Control is held. Input direction from the `Left/Right/Up/Down` key bindings (WASD by
   default), ignored while a text box has focus or during a movement lock timer.
2. Velocity eases toward the input direction: `v ← lerp(v, input, dt·10)`; displacement
   `= v · speed · dt · 60 · FreeCamMoveSpeed(1)`.
3. In the game screen (not paused, "follow sub" on by default) the closest submarine's
   velocity (converted to display units × dt) is added, so the camera rides along.
4. Zoom: the wheel changes a target, `target ← clamp(target + wheelDelta/1000 · z, min,
   max)` (one notch = 120 → +12 % of the current zoom). The zoom then eases to the
   target: `z ← lerp(z, target, dt·10)`; with Left Control held instead
   `z ← z + (target − z)/(8·10)`. After the zoom change the position is corrected so the
   world point under the mouse cursor stays under it (not while F is held).
5. Sub editor extra: holding the middle mouse button pans by the mouse delta:
   `P.x −= Δmouse.x·(dt·60)/z`, `P.y += Δmouse.y·(dt·60)/z`. While Control is held the
   keyboard movement is disabled (shortcuts). Zoom only when the mouse is not over UI.

### 2.4 Follow camera (a view target exists)

- Target = view target world position (a controlled character, or a turret's barrel),
  shifted so the character appears at 60 %/40 % of the width when the health window is
  open, or 40 % of the height in conversations.
- Mouse-look offset: cursor offset from screen centre normalised by `(0.4·W, 0.3·H)`,
  clamped to length 1, times `OffsetAmount` (250 for humans; mass-based 250..1500 for
  non-humanoids; aim offsets of held items; 0 when mouse look is off); the amount is
  reset to its base every tick and then moved 5 % toward its target once (not eased
  over ticks, `camera.md` §4.2).
- Zoom: `zoomOut = min(|offset|/1000, 1)`; `scaled = lerp(DefaultZoom, MinZoom,
  zoomOut)·g`; then multiplied by `1 + lerp(0.3·(1 − min(g, 1)), 0, k)` where
  `k = sqrt(unscaled offset length)` with mouse look on, else 0.3 (zooms in a bit on
  small screens). Zoom moves 1/8 of the way to that value per update. Position moves
  1/8 of the way to `target + offset` per update.
- Shake (Perlin noise, decays with `lerp(shake, 0, dt·2)`) and a rotational spring
  (damping 0.05, stiffness 0.2) exist for gameplay only.

### 2.5 Initial position

The game screen camera starts at `(−10, 50)`; on entering the screen it jumps to the
controlled character, else to the main submarine's position.

## 3. Frame composition (game screen, `GameScreen` draw)

### 3.1 Render targets

All game-screen targets are backbuffer-sized RGBA8 without depth, recreated on
resolution change:

| Target | Purpose |
|---|---|
| `scene` | main scene accumulation (contents preserved between uses) |
| `background` | what remains visible through the LOS overlay |
| `water` | copy of the scene for the water shader to sample |
| `final` | composed, lit image before post-processing |
| `damageable` | walls drawn through the damage shader |

Light manager targets, all `W·s × H·s` with `s = lightmapscale` (default 1, 0.5..1),
truncated: `lightMap`, `limbLightMap`, `highlightMap` (backbuffer format) and
`losTexture` (RGBA8). Recreated when `s` changes by more than 0.01.

### 3.2 Pass order

Before drawing: camera transform update (interpolated), entity culling (§9), character
visibility checks, submarine and particle transforms.

1. **LOS texture** (§5), if LOS or vision obstruction is active.
2. **Back structures** → `scene` (cleared transparent): structures whose sprite depth is
   ≥ 0.9 or that have a background sprite, excluding outposts flagged "draw behind
   subs" and structures on hidden layers. Back-to-front, NonPremultiplied. Each such
   structure draws its background sprite (tinted with its colour) and drop shadow
   (§8.2) if it has one, and its **main sprite only when its depth is > 0.5**: a wall
   (depth ≤ 0.5) contributes only its background sprite here, never its front plating.
   This target is the only scene content that stays visible in LOS-hidden areas (§5.4).
3. **Damageable walls** → `damageable` (cleared transparent): structures with a physics
   body that are not platforms, depth-sorted (back first), through the damage shader
   (§8.1), linear wrap sampling.
4. **Light map** (§4.5), using `damageable` to black out walls.
5. **Background** → `background`:
   - with a level: the level background (§3.4);
   - level-less test mode: clear to the biome `BackgroundColor`, draw the biome
     background sprites in screen space, then water particles in world space (§3.5);
   - otherwise: clear to `(11, 18, 26)`.
   Then back structures of "draw behind subs" outposts, then alpha-blended particles that
   are in water and behind subs, then additive ones, then `scene` (the back structures of
   step 2) composited on top in screen space (NonPremultiplied).
6. **Main scene** → `scene`: `background` drawn full-screen (it is opaque, so it
   replaces the step-2 content, which it already contains). Then, in one back-to-front
   batch: every entity that draws below water except structures of depth ≥ 0.9 (items,
   hull decals, ballast flora, structures with depth in 0.5..0.9, background sprites again),
   hull painted colours at depth 0.8, and non-deformable characters not flagged
   "draw last". Then a deferred batch with deformable characters and the "draw last"
   characters. Characters are iterated newest first. Then the level foreground objects.
7. **Water copy** → `water`: `scene` copied (opaque), then alpha particles that are in water
   inside a sub.
8. → `scene`: alpha particles not in water, then additive particles not in water.
9. **Water and air** → `final` (§6.4): full-view water quad sampling `water`, indoor
   water volumes, then hull "air" regions sampling `scene` without distortion.
10. → `final`: `damageable` composited (NonPremultiplied), so walls are never distorted
    or water-tinted.
11. → `final`: entities that draw over water (back-to-front): structures with depth ≤ 0.5
    that are not damageable walls, items with depth ≤ 0.5 (unless in a character
    inventory), selected wiring in the editor.
12. → `final`: additive particles inside a sub and electrical discharges.
13. **Lighting**: if lighting is enabled, `lightMap` stretched over the screen with the
    Multiplicative blend (linear sampling): `final ← 2 · lightMap · final`, per channel,
    clamped.
14. → `final`: character "front" overlays (name tags, health bars, debug), drawn after
    lighting so they are not lit.
15. **LOS overlay** (§5.4), if LOS is enabled, mode ≠ None and there is a view target.
16. **Grain** (only with a controlled character; gameplay): full-screen quad, colour
    `grainColor × hash(uv, seed)`, alpha `intensity · |uv − (0.5, 0.5)|²`,
    NonPremultiplied, new random seed per frame.
17. **Post-process** → backbuffer (§7): positional distortions (gameplay), then one
    full-screen pass selecting blur / chromatic aberration / distortion, or a plain copy.
18. Speech bubbles (`chat.md` §10.3), fade-to-black rectangle (`lerp(transparent, black,
    fade)`), debug LOS.
19. HUD and GUI (separate batch with the GUI sampler state).

### 3.3 What a resting submarine needs

For a level-less view of a submarine with nobody aboard, the visible passes are 2, 3,
4, 5 (test-mode or plain background), 6, 9, 10, 11, 13 and the post-process chromatic
aberration (on by default, §7). LOS, grain, blur, distortion, highlights, limb lights,
gap glow and particles only matter in gameplay.

### 3.4 Level background (with a level)

Not needed for the first level-less view; summary for later:

- Ambient light is set every frame from the biome `AmbientLightColor` with its HLS
  luminance scaled by `clamp(1.1 + (camY − levelHeight)/100000, 0.1, 1)` (darker with
  depth), plus the level flash colour.
- Clear to the biome `BackgroundColor`, background sprites (§3.5), background level
  objects, water particles, background particles, level walls, mid level objects; the
  level foreground objects are drawn in step 6. Full rules (order, wall materials and
  textures, backdrop, water particles, barriers, flash, ambient arithmetic incl. byte
  truncation and the one-frame light-map lag): `level-rendering.md` §3–§11 (applied
  2026-12-21).
- The level renderer scrolls the water distortion (`WavePos`) by the water particle
  velocity (with level trigger flows); **without a level `WavePos` never changes**, so
  water distortion is static in world space (derived).

### 3.5 Level-less background (test mode)

The original's "test sub" mode picks a **random** biome (any level generation params not
allowed in the end zone) and uses:

- Ambient light = biome `AmbientLightColor` (default `27,30,36`).
- Clear colour = biome `BackgroundColor` (default `20,40,50`).
- Background sprites (screen space, linear wrap, tinted `BackgroundTextureColor`,
  default `20,40,50`): parallax position `b = (camCentre.x, −camCentre.y)·0.05`. If
  `b.y < 0` the `backgroundtop` sprite is tiled over the top `min(−b.y, H)` rows with its
  source rectangle starting at `b`; below that, if any screen is left, the `background`
  sprite is tiled for at most one texture height. Nothing is drawn once `b.y` exceeds the
  top sprite height.
- Water particles (world space): four layers `i = 0..3`, layer scale `s = 1 − 0.2·i`,
  alpha `inverseLerp(0.05, 0.1, z·s)` (skipped at alpha 0; nothing at `z ≤ 0.05`),
  texture scale `s · WaterParticleScale`, colour `WaterParticleColor × alpha`, tiled over
  the view with an offset of `(scroll − viewOrigin)·s + viewSize·(1 − s)/2 − 256·i`,
  wrapped into one texture size. `scroll` advances by `WaterParticleVelocity` (Y
  flipped) × scale × dt and wraps at the texture size.

Abyssal's level-less view follows this path (Q1 decided, ADR 0017): the same uniform
random pick, or the entry named by `--biome <identifier>`.

Data read from each entry (element children of a `LevelGenerationParameters` file other
than `<Biomes>`; `<Override>` children replace entries of other packages; identifier =
`identifier`, else the element name; `biomes` = comma list): `AmbientLightColor`,
`BackgroundColor`, `BackgroundTextureColor` (defaults above), `WaterParticleColor`
(default white), `WaterParticleScale` (default 1), `WaterParticleVelocity` (default
`0,10`, the attribute's own default in `S/Map/Levels/LevelGenerationParams.cs`; settled
2026-12-21 by `level-rendering.md` §2.1 (applied 2026-12-21)),
and the sprites `<Background>`, `<BackgroundTop>`, `<WaterParticles>` (texture paths
relative to the install, whole texture when no `sourcerect`).

**Biome pick** (`C/GameSession/GameModes/TestGameMode.cs` start, only when no level is
loaded; the editor's Test button and every other test-mode start take this path): the
candidates are all loaded level generation entries whose `biomes` list does not contain
`endzone` (an entry with `biomes="any"` qualifies); they are ordered by their numeric
identifier hash and one is taken **uniformly at random** with the client's *unsynced*
RNG (a process-local, time-seeded generator, not the round seed). The pick is not
reproducible and need not be: Abyssal may use any local RNG with a uniform choice. The
chosen entry is kept for the round. Then the light manager's ambient is set to the
entry's `AmbientLightColor` **once** (no depth darkening, no flash, unlike §3.4), and the
background pass (§3.2 step 5) clears to its `BackgroundColor`, draws its `Background` /
`BackgroundTop` sprites tinted `BackgroundTextureColor` (only entries that have them)
and its water particles.

Vanilla entries in 1.15.40.0 (measured; `waterparticlecolor` is `255,255,255` and scale 1
unless noted; the particle textures are nearly transparent, mean alpha 0.1/255, so they
hardly change brightness). 34 candidates:

| Entries (count) | `AmbientLightColor` | `BackgroundColor` | `BackgroundTextureColor` | Background sprites |
|---|---|---|---|---|
| outpost test entry `outpostlevel` (biomes any) (1) | `4,6,8` | `2,4,5` | `8,16,20` | none |
| The Great Sea: basic, vertical, open, outpost, 2 PvP (6) | `4,6,8` | `2,4,5` | `8,16,20` | none |
| The Great Sea: `plateautransition` (1) | `7,8,4` | `3,3,3` | `34,38,10` | none |
| Cold Caverns: tutorial, basic, advanced, maze, outpost, 2 PvP (7) | `4,6,8` | `0,0,5` | `0,25,40` | background + top |
| Europan Ridge: basic, advanced, outpost, 2 PvP (5) | `4,16,4` | `0,20,15` | `4,16,4` | none |
| Europan Ridge: `coldcavernstransition` (1) | `4,6,8` | `0,10,10` | `2,22,22` | background + top |
| Aphotic Plateau: basic, advanced, garden, outpost, 2 PvP (6) | `10,10,0` | `4,2,1` | `60,60,0` | none |
| Aphotic Plateau: `ridgetransition` (1) | `7,13,7` | `2,11,8` | `32,38,2` | none |
| Hydrothermal Wastes: basic, abyss, outpost, 2 PvP (5; particle scale 2, velocity `0,25`) | `32,8,0` | `16,8,0` | `128,64,0` | none |
| Hydrothermal Wastes: `greatseatransition` (1) | `18,7,4` | `12,7,2` | `64,40,10` | none |

The defaults `27,30,36` / `20,40,50` / `20,40,50` are never used by vanilla content.
Consequences: the ocean in the original test mode is near black (`0..16` per channel
before lighting, ×`2·ambient` ≈ 0.03–0.25 where visible, ≈ 0 where LOS-hidden), and the
LOS-hidden areas (§5.4: background target × ambient) are 4–7 times darker than Abyssal's
level-less view with the default colours (ADR 0010), i.e. practically black. Odds per start: blue-grey `4,6,8`
15/34 (44 %), green `4,16,4` 5/34 (15 %), olive/yellow (`10,10,0`, `7,13,7`, `7,8,4`)
8/34 (24 %), dark red-brown hydrothermal (blue = 0) 6/34 (18 %).

### 3.6 Sub editor draw path

The sub editor does not use the game screen passes:

1. If editor lighting is on (the `lighting` tick box of the editor's visibility panel,
   "ShowLighting", off by default, and the light manager's lighting enabled): render the light map
   (§4.5) without a wall obstructor target, so walls are blacked out by drawing the
   damageable walls directly through the damage shader's solid-colour variant.
2. Clear the backbuffer to `subeditorbackground` (default `13,37,69`).
3. Background images (user reference images; only outside image editing mode), back
   structures (depth ≥ 0.9 or background sprite), all other below-water entities and
   painted colours, damageable walls **without** the damage shader, over-water entities,
   placement previews, selection, grid. In image editing mode the background images are
   drawn **here instead**, after batch D (over the sub), together with their outlines and
   the edit-mode caption (`sub-editor/01-screen.md` §14).
4. If lighting is on: the light map multiplied over the backbuffer (Multiplicative).
5. HUD.

No water, no LOS, no post-processing. Ambient light in the editor is the loaded level's
ambient if any, otherwise `(3, 3, 3, 3)` (nearly black outside hulls). Lights inside hidden
containers or only visible when worn are given a transparent colour in the editor
(in the game, worn items' lights do shine: `light-component.md` §5.3).

## 4. Lighting

### 4.1 Light sources

Parameters (from a `<light>` / `LightComponent` element; names are data-format facts):

| Attribute | Default | Meaning |
|---|---|---|
| `color` / `lightcolor` | white | RGB tint; alpha scales intensity |
| `range` | 100 | radius in world units, clamped 0..4096 |
| `castshadows` | true | builds a shadowed light volume |
| `drawbehindsubs` | false | "background light" (§4.5); never casts shadows |
| `directional` | false | skip shadow casters behind the light (texture unchanged) |
| `flicker`, `flickerspeed` | 0, 1 | Perlin flicker amount 0..1 |
| `pulsefrequency`, `pulseamount` | 0, 0 | sine pulse (Hz clamped 0..60, amount 0..1) |
| `blinkfrequency` | 0 | on/off blink (Hz clamped 0..60) |
| `scale`, `offset`, `rotation` | 1, 0, 0 | light sprite scale; offset; rotation (degrees) |
| `<lighttexture>` | `Content/Lights/pointlight_bright.png` | override texture (origin matters) |
| `<sprite>`/`<lightsprite>` | none | additive glow sprite, no shadows; `alpha` overrides its alpha |
| `<deformablesprite>` | none | deformable glow sprite |

Item lights set the effective colour to `lightcolor × brightness` (all channels,
clamped), where brightness follows power: unpowered-consumption lights are 1;
otherwise it eases toward `min(voltage, 1)` by 0.1 per update, with random zaps to 0 at
low voltage. Off or broken lights are disabled. Where the item is decides too: lights of
items inside containers that hide their items, or inside another item in a character's
inventory, or in a hotbar/bag slot, are off; lights of **worn** items are **on** (a
holdable worn in a head or clothes slot, and lights nested in a worn wearable's sprite,
which follow the limb). Full rules, transform (offset, rotation, mirroring, cone
textures, bodies followed per frame) and update order: `light-component.md` (§5.3 is the
case table; it supersedes the earlier "worn items are off" summary here).

Effective range for the culling test: `TextureRange` (= range × (1 + max |origin − 0.5|)
for override textures), or larger if the light sprite or tiled target size reaches
further.

### 4.2 Brightness animation

With a global light timer `t` (seconds, wraps at 100000):

- Blink: if `frac(t·blinkfrequency) > 0.5` the brightness is 0 for this frame.
- Pulse: brightness × `1 − amount·(sin(2π·frac(t·f)) + 1)/2`.
- Flicker: brightness × `1 − amount·perlin(u, u/2)` with `u = (t·flickerspeed) mod 255`
  where `perlin` is the **cached noise map** `M` (`perlin-noise.md` §3), not the direct
  noise (settled 2026-12-22). The map repeats at whole numbers, so at speed 1 the flicker has
  a period of 2 s and changes by about 0.14 per tick on average.

The timer advances with the game screen's fixed updates; it stands still while the game is
paused.

A light with brightness ≤ 0, colour alpha < 1 or range < 1 contributes nothing
(except light sprites with an alpha override).

### 4.3 The light texture and falloff

There is no analytic falloff: a light's shape is its texture. The default
`pointlight_bright.png` (1024², opaque, greyscale) maps the texture edge to `range`.
Measured profile (value vs. distance/range, derived from the install file): 1.00 at 0,
0.91 at 0.125, 0.74 at 0.25, 0.56 at 0.375, 0.42 at 0.5, 0.29 at 0.625, 0.13 at 0.75,
0.02 at 0.875, 0 at 1. Abyssal loads the texture from the install; it does not
approximate it.

### 4.4 Light volumes (shadow-casting lights)

A shadow-casting light draws a mesh covering the area visible from the light within a
square of half-size `TextureRange` (+5 when an override texture's origin is within 5 % of
its edge), centred on the light position shifted by the rotated texture origin offset:
with the texture origin (u, v) in 0..1 the centre lies `TextureRange · (0.5 − u)` ahead of the
light along its direction and `TextureRange · (0.5 − v)` across it (Y down in the texture).
So a cone with origin (0, 0.5) and range R has half-size 1.5 R + 5 and its centre 0.75 R
ahead.

**Occluders** are convex hulls (§4.7). For each submarine (and the entities without one),
hulls whose bounding box intersects the circle of radius `TextureRange` around the
**light position** are candidates. For a cone (origin at the texture's edge, `TextureRange`
= 1.5 R, reach 2 R) walls beyond 1.5 R therefore do not stop the light (level walls, extra
walls and level objects never create hulls: light passes through them, `level-rendering.md`
§4.4, applied 2026-12-21); directional lights also drop
hulls entirely behind them. Only hull edges facing the light are used.

**Visibility polygon** (described as rules, not as the original's code):

- The square's four edges are always occluders, so the polygon is bounded.
- Edges are split where they cross each other (ignoring parallel axis-aligned pairs and
  crossings within ~2.2 units of an endpoint). Edges with an endpoint outside the square
  are dropped.
- Candidate points are the edge endpoints, merged when within 6 units on both axes,
  sorted clockwise around the light.
- For each point, two rays are cast from the light in its direction. Each is twice the
  half-size long and its **far end** is moved sideways by ±6 units, so the two rays leave the
  light at an angle of only `6 / (2 · half-size)` to the point's direction and pass the point
  itself at a fraction of a unit (corrected 2026-12-22; the earlier text could be read as 6
  units at the point). The nearest edge hit by each ray decides: both rays end on an edge
  passing within 5 units of the point → the point is a polygon vertex; exactly one of them
  does and the other ends on another edge → add the **other ray's** hit, plus the point
  itself unless that hit is clearly nearer (its squared distance below 0.8 of the point's);
  neither does and the edges differ → both hits; same non-point edge → nothing.
- Resulting vertices are merged within 6 units and sorted clockwise. Fewer than 3
  vertices → no volume.

**Mesh**: a fan from the light centre to the polygon vertices (vertex colour opaque
white) plus a soft rim: each polygon vertex gets a second vertex pushed **outward** along
the mitred normals of its two adjacent polygon edges by 25 units, with a white vertex
colour of alpha 0. So light leaks ~25 units into walls and fades there. Two details: a
normal is scaled so that its **larger component** is 1 (a slanted edge's rim is up to 25·√2
wide), and a mitre longer than 100 units is scaled so that its larger component is 100. When
the two offset lines do not meet (parallel edges) the vertex moves along the normal toward the
next vertex.

**Texture coordinates**: `0.5 + (vertex − light)/(2·range)` with V flipped; for override
textures the offset is rotated by the light direction, scaled by the source-rect/size
ratio and shifted by the origin offset; flip effects mirror U or V.

**Shading**: texture × vertex colour × `light.rgb · (light.a/255) · brightness`,
blended Additive. The rim's outer vertices keep a white rgb, so only the blend's source
alpha falls and the rim fades **linearly** (corrected 2026-12-22: the colour operator scales
the alpha only, §1.2).

**Non-shadow-casting lights** skip the mesh: the texture is drawn as a sprite of
diameter `2·range` (scale `range / (textureWidth/2)`, centred, or at the override
texture origin), rotated, colour `light × brightness` on all channels, Additive. Net
intensity is therefore ∝ brightness² here but ∝ brightness for shadowed volumes
(checked in the source 2026-12-22; reproduce as is).

**Light sprites** (glow on the lamp itself): drawn into the light map additively with
colour `(light.rgb, (alphaOverride ?? a/255)·brightness)`, tiled over the target size
for structure lights. Item light components may also draw the light sprite on the item
in the scene with alpha blending.

### 4.5 Light map composition (`RenderLightMap`)

Each frame, if lighting is enabled:

1. **Select active lights**: enabled, visible (alpha ≥ 1 and range ≥ 1, or sprite alpha
   override), not above the level top, effective-range circle intersects the view.
   Priority = range × 2 (if in the controlled character's sub) × 10 (if shadow-casting) ×
   (alpha override ?? a/255) × per-light multiplier; sorted descending. Outside editors,
   shadow-casting lights beyond `visiblelightlimit` (default 100) are dropped. Then the
   list is re-sorted by last recalculation time (stalest first) to share the
   recalculation budget (§10).
2. **Limb light map** (cleared opaque black): light sprites attached to visible character
   limbs, back-to-front, NonPremultiplied (so they occlude each other instead of adding).
   Gameplay.
3. **Light map**, cleared to the **ambient light** colour:
   - Additive: background creature lights (level), background lights
     (`drawbehindsubs`: volume or sprite, plus their light sprites), additive in-water
     particles, item components that draw into the light map.
   - Opaque: every visible hull rectangle filled with the hull's `AmbientLight`
     multiplied by its own alpha (`rgb·α`), or **black** when it is `0,0,0,0` (the default).
     So ambient and background lights never reach hull interiors.
   - Additive: gap glow at open hull breaches (§8.3, gameplay).
   - Walls blacked out: the `damageable` target drawn over the whole light map in black
     using its alpha (game screen), or the damageable walls drawn directly in black (sub
     editor). Background lights and ambient never light walls (derived).
   - Additive: light sprites of non-background, non-limb lights.
   - Additive: highlight map (focused/hovered items; gameplay).
   - When `z > 0.5`: characters in hulls drawn as solid silhouettes in their hull's ambient
     colour (opaque), held items black, so light sprites and highlights behind them are
     hidden. Gameplay.
   - Additive: the limb light map, electrical discharges, **light volumes** of all
     non-background lights (§4.4), additive non-water particles, and the **halo**.
4. **Halo**: around the controlled character, or (with no controlled character) around
   every living human aboard a submarine. Texture `pointlight_bright.png`, 512 units wide,
   colour white × `(0.3 − ambientBrightness)` on all channels (clamped ≥ 0), Additive,
   where `ambientBrightness` = mean of the ambient RGB in 0..1. Net added value ≈
   `(0.3 − ambientBrightness)²` × texture (derived).

Result in the scene (§3.2 step 13): `final = 2 × lightMap × final`, clamped, with the
light map stored as **8-bit** (so each sum saturates at 1 and the brightest possible
result is 2× the unlit sprite colour). A light map value of 0.5 leaves the scene
unchanged.

Consequences for a resting sub (derived): with all lamps off, hull interiors and walls
are black except the halo; outside hulls the scene is multiplied by `2·ambient`
(≈ 0.21..0.28 for the default biome ambient).

**Outside the hulls (exterior of the submarine).** No rule brightens the exterior. Pixel by
pixel, the light-map value there is built only from the steps above:

| Pixel | Light-map value before the multiply |
|---|---|
| open water, background, items and turrets not over a hull or wall | ambient + background lights (+ volumes, light sprites, additive particles, halo) |
| inside a hull rectangle | hull ambient (`rgb·α`, black by default) + the after-blackout additions |
| on a wall (any pixel where `damageable` has alpha: exterior shell, inner walls) | **black** + only the after-blackout additions |

"After-blackout additions" are the light sprites of normal lights, the highlight map, the
limb light map, electrical discharges, normal light volumes (which stop at the wall face
and reach ~25 units into it through their rim, §4.4), additive non-water particles and the
halo. Background lights (`drawbehindsubs`), including all turret and searchlight beams,
come before the hull fill and the blackout, so they never light a hull interior or a wall.

So, for the four common cases:
1. **Exterior shell** (the outer walls): treated like every other wall. It is black in the
   light map along its whole thickness, outside face included. It gets only the ~25-unit
   rim of interior lamps on its inner face, light sprites, and the halo when a character
   is close. The ambient never reaches it.
2. **Items outside the hull** (turrets, hardpoints, searchlights, exterior decorations):
   each pixel follows the table. Over open water the pixel is `2·ambient·colour` plus
   background beams. Over a wall it is black. Turret sprites have depth 0.01, so they are
   drawn over the walls in step 11, but the light map is still black where a wall lies
   under them. Over a hull rectangle the hull ambient applies.
3. **Turret beams**: vanilla turrets (`coilgun`, `railgun`, the double coilgun, `searchlight`,
   …) carry a child `LightComponent` with `drawbehindsubs="true"`, `directional="true"`,
   texture `Content/Lights/lightcone.png` (origin `0,0.5`) and colour `1,0.8,0.8`. They
   are lit with no power, because their power consumption is 0 (`turrets.md` §13 for
   rotation). Sub files save their own `Range`/`IsOn`/`LightColor`; the Humpback saves
   range 2048, colour `255,204,204,255`, on. The cone is 0 at its apex column and ≥ 0.98
   from 5 % of its length on. Along its axis it stays near 1 to the middle of the texture.
   Its half-width is about 19° at half length. Inside the beam the light map saturates at
   1, so the scene there is **2× its unlit colour**, clamped. The turret base sits at the
   apex and stays dark; the barrel lies along the axis and is lit. The turret hardpoint
   light uses `alphaOne.png`, which is opaque **black** (16×16), so it adds nothing; it
   exists for AI sight range only.
4. **Level present**: the same rules with the level ambient of §3.4 (HLS lightness scaled
   by the depth factor, plus flash). Background creature lights and level lights are also
   added. Level walls are lit as described in §3.4.

Worked numbers (test mode, no lamp nearby, unlit colour 128):

| Biome entry (§3.5) | Ambient | Exterior pixel | Wall pixel | In a turret beam |
|---|---|---|---|---|
| Cold Caverns / Great Sea / outposts | 4,6,8 | 4,6,8 | 0,0,0 | ≈ 255,211,213 |
| Europan Ridge | 4,16,4 | 4,16,4 | 0,0,0 | ≈ 255,221,209 |
| Aphotic Plateau | 10,10,0 | 10,10,0 | 0,0,0 | ≈ 255,215,205 |
| Hydrothermal Wastes | 32,8,0 | 32,8,0 | 0,0,0 | ≈ 255,213,205 |

These follow from `2·ambient/255·128 = ambient`; in the beam the 8-bit light map holds
`min(255, ambient + (255,204,204))` and the scene gets `2·that/255·128`, clamped. A sub exterior that is almost black,
apart from turret beams, lamps seen through windows and the halo, is therefore the
original's look in every vanilla biome. The original screenshot `original_window_view`
matches it: outside the lit cones the level reads (1,2,2), the cave lit through the door
window reads ≈ (20,25,19) on average with a falloff from the window, and a lamp glow
outside the station's left side reads ≈ (48,47,52). Of the vanilla entries, only the
Hydrothermal Wastes leave a visible (dark red) tint on the exterior.

### 4.6 Ambient light sources

| Situation | Ambient |
|---|---|
| Light manager default | `20,20,20,255` |
| Level loaded | biome ambient with depth darkening + flash (§3.4) |
| Test mode without level | biome `AmbientLightColor` (random biome) |
| Sub editor | level ambient if a level exists, else `3,3,3,3` |
| Hull interior | the hull's `AmbientLight` attribute (default transparent → black) |

### 4.7 Convex hulls (shadow casters)

- **Structures** with `castshadow` (prefab attribute, instance may override) create one
  hull per physics-body rectangle. Undamaged neighbouring wall sections merge into one
  body; destroyed sections leave gaps (no hull there, light and sight pass through).
  Rectangles longer than 1024 units are split into equal parts ≤ 1024; rotated bodies
  rotate their hulls. Hulls are made only together with the wall bodies, so a structure
  **without a body** creates none, whatever its `castshadow`: prefabs without `body="true"`,
  instances with `DisableCollision`, and stairs (their slope body is not a wall body).
  Vanilla has 21 body-less prefabs with `castshadow="true"` (decorative shells, the
  separatist sub exterior parts `piratesub*` that the Mule and other subs use as
  background, `sshell*`, `shellaboard*`, the Thalamus decorative walls…): they cast no
  light shadow and do not block sight. (Re-derived 2026-12-22 from `S/Map/Structure.cs`:
  convex hulls are created only by the wall-body builder, which runs only when the
  prefab has a body and collision is not disabled; stairs build their own bodies
  without hulls.)
- **Doors** create a hull covering the closed part of the door (two hulls when the door
  has a window: the parts above/below or left/right of it); disabled when fully open.
  Their LOS merge distance is 35.
  The shadow rectangle is the closed part of the **leaf** (`shadowscale` times its size),
  for a mirrored door measured from the other end. A broken door blocks nothing.
- **Docking ports** create hulls while docked.
- Each hull is a rectangle with an orientation (horizontal if wider than tall) and a
  **LOS segment** along its centre line on the long axis.
- **LOS segment merging**: each segment end may be stretched to touch the LOS segment of
  a neighbouring hull in the same submarine, so that corners where walls meet have no
  gaps. Allowed stretch along the segment: `clamp(0.65 × neighbour thickness, 16, 512)`
  (or the hull's explicit maximum, e.g. 35 for doors), limited to half the segment length
  when the end does not touch the neighbour's box (inflated by 2); sideways: at most
  `min(along, 0.35 × own thickness)`. The end moves to the nearest point of the
  neighbour segment, or to the lines' intersection when that lies outward and close; it is
  not moved if that would bring the two ends too close. Merges are recomputed when a hull
  is added, moved, re-shaped or removed (and propagate to hulls overlapping it).
- A hull's "last change time" updates whenever its vertices change or it is enabled or
  disabled; lights use it to decide recalculation (§10).

## 5. Line of sight

### 5.1 When LOS applies

LOS is drawn only when all hold: LOS enabled (cheats, camera transitions and death can
turn it off), mode ≠ None, and a **view target** exists (the controlled character, or the
item it views through). Without a controlled character (editor, spectator, free camera)
there is no LOS. Mode comes from the `losmode` setting in single player/editor and from
the server in multiplayer. `LosAlpha` is 1 except during camera transitions (§5.5).

At round initialisation (`S/GameSession/GameSession.cs`, level initialisation) LOS is
enabled unless the game runs in dev mode (or, in multiplayer, the client has no
character), `LosAlpha` is set to 1, and in single player the mode is read from the
`losmode` setting. Test mode starts no camera transition, so LOS is fully on from the
first frame the character is controlled.

### 5.2 LOS texture

Size `W·s × H·s` (light map scale). Red channel = visibility (1 visible, 0 hidden).

1. Clear to white; or, when the character's vision is obstructed (`ObstructVisionAmount`
   > 0, e.g. some wearables; gameplay), clear to black and draw `visioncircle.png`
   stretched toward the cursor (horizontal scale `clamp(|offset|/256, lerp(3.5, 1.5, a),
   10)`, vertical `lerp(4, 1.25, a)`, origin 20 % from the back edge divided by the
   horizontal scale, rotated toward the last cursor offset longer than 20 units).
2. Eye position: the character's head (draw position), unless the head pokes through a LOS
   segment relative to the collider, then the collider position; a turret seen through a periscope uses the barrel,
   for as long as its HUD is shown (`turret-hud.md` §1).
3. Convex hulls within `0.75 × view width` of the view target that intersect the view:
   for each LOS segment, a **shadow quad** from the segment to the segment ends extruded
   9000 units away from the eye, filled black.
4. **Penumbra** wedges at both segment ends, textured with `penumbra.png` (black with an
   alpha ramp): apex at the segment end (texture `(0, 1)`), far edge 9000 units out
   between a direction computed as if the eye were moved 20 units sideways (outer edge,
   texture `(0.05, 0)`) and one moved 1 unit the other way (inner edge, texture `(1, 0)`).
   This mimics an eye of ~20 units radius.
5. Both are drawn in world space with the shader transform, effectively alpha-blended
   black over the white/visible base (blend state UNVERIFIED: inherited device state;
   any state that blends black by texture alpha gives the same result). No back-face
   culling may drop triangles (the original reverses winding for that reason).

### 5.3 Visibility rules that follow

Only shadow-casting structures, doors and docking ports block sight; since the LOS
segment is the wall's centre line, the near half of a wall stays visible. Lights are not
involved in LOS.

### 5.4 LOS overlay

Full-screen pass over `final` (NonPremultiplied, point clamp sampling):

- Visibility = average of four LOS texture taps at the pixel's UV ± `(0.005, 0.005)` and
  ± `(0.005, −0.005)`; `obscure = 1 − visibility`.
- Output colour = `background target × losColour`, alpha = `obscure × LosAlpha`.
  So hidden areas show only the background target (§3.2 step 5: ocean/level background,
  background structures), unlit, tinted.
- `losColour`: mode Opaque → black. Mode Transparent ("Translucent") → the ambient
  colour blended toward red by `r = min(damageOverlayTimer·0.5, 0.5)` (red flash when the
  character is hurt), then its HLS luminance replaced with the ambient's luminance.
  The result is stored as bytes (truncated). With `r = 0` the round trip returns the
  ambient unchanged (checked for `27,30,36`, `4,6,8`, `32,8,0`, `10,10,0`).

Exact rules (re-derived 2026-12-20 from `C/Screens/GameScreen.cs`,
`C/Map/Structure.cs`, `S/Map/Structure.cs`, `S/Map/MapEntity.cs`, `SH/losshader.fx`;
the shipped `Content/Effects/losshader*.xnb` contain the same maths and parameter set):

1. **Order**: after the light-map multiply (step 13) and the character front overlays
   (step 14), before grain and post-processing. Nothing drawn earlier shows through a
   fully hidden pixel; name tags and health bars of characters in hidden areas are
   covered too. Grain, post-process, speech bubbles and the HUD are drawn over it.
2. **Blend**: NonPremultiplied, so `result = bg × losColour × a + final × (1 − a)` with
   `a = obscure × LosAlpha`. In a fully hidden pixel (`a = 1`) the lit scene contributes
   nothing; only penumbra edges (and the 0.005-UV blur band along shadow borders) mix the
   two.
3. **No other term**: no minimum brightness, no extra scaling, no light-map factor.
   Hidden areas are unlit; lamps, light volumes, the halo and hull ambient light have no
   effect there. Brightness of a hidden pixel is exactly
   `backgroundTarget × ambient` (Transparent) or 0 (Opaque).
4. **What the background target holds** (and therefore what is visible in hidden
   areas), in drawing order: the level or test-mode background (clear colour, biome
   background sprites, water particles; with a level also background level objects,
   background particles, level walls and mid objects, §3.4), back structures of
   "draw behind subs" outposts, in-water particles behind subs, then step 2's back
   structures: structures with depth ≥ 0.9 (background walls, panels, labels,
   decorative pipes), every structure's **background sprite** with its colour tint and
   50 % black drop shadow, and the main sprite of structures that have a background
   sprite and depth in 0.5..0.9.
5. **Not in it** (never visible in hidden areas): wall plating (front sprites of
   damageable walls), structures with depth < 0.9 and no background sprite, every item
   (including doors, hatches, lamps, devices, turrets, wires), characters and their
   items, hull decals, painted hull colours, platforms' front sprites, in-hull water
   (the water quad samples a different target), lights and their sprites, and particles
   not behind subs.
6. Consequence for walls: a hidden wall shows its **background sprite**, which for
   vanilla walls looks different from the plating: exterior shells use the separate
   rusty `ExteriorWallsABack.png`; inner walls reuse their plating texture tinted
   `60,60,60`, so hidden inner walls and floors are almost black. A gap between rooms
   therefore reads as a dark band in hidden areas.

**Worked example A** (Abyssal, Humpback, level-less view with default colours
`ambient 27,30,36`, `background 20,40,50`, LOS Transparent, zoom ≈ 0.64, 1920×1080,
character in the medbay; measured on `abyssal_humpback_los.webp`, which follows this
section): expected `losColour = (0.106, 0.118, 0.141)`. This is Abyssal's own render,
kept as a check of the formula: hidden rooms there look "dim grey with walls" **only
because** the default ambient is 4–7 times brighter than any vanilla biome's; the pass
order and target contents are right. With a vanilla biome ambient the same frame
becomes the near-black image of example B.

| Hidden element | Source in the background target | Expected | Measured |
|---|---|---|---|
| Ocean around the sub | clear colour `20,40,50` (+ water particles) | `(2, 5, 7)` | `(3, 5, 7)` uniform |
| Exterior shell (top) | `ExteriorWallsABack.png`, opaque texel mean `84,79,74`, median `70,65,62` | mean ≈ `(9, 9, 10)`, median ≈ `(7, 8, 9)`, highlights up to ≈ `(27, 30, 36)` | mean `(9.4, 9.7, 10.1)`, median `(8, 8, 8)`, 95th pct `(21, 22, 23)`; ratio to texture `(0.111, 0.123, 0.138)` |
| Floors / inner walls between rooms | plating texture × `60,60,60` (mean ≈ 12) | ≈ `(1, 1, 2)` | `(1, 1, 1)` |
| Background walls in hidden rooms | depth-0.98 panels, texel 30–110 | ≈ `(3..12)` | room means `(4..8)`, max ≈ 19 |
| Stripes, labels, deco pipes (depth ≥ 0.9) | their texture × `losColour` | dim, hue kept | red stripe `(9, 4, 6)`, blue stripe `(4, 5, 12)` |
| Items, characters, lamps, doors in hidden rooms | not in the target | absent | absent |

Ratio checks: hidden ÷ texture equals `losColour` within webp noise, and there is no
offset (a black texel stays black), so the rule above is the whole story.

**Worked example B** (original, campaign outpost with a level; the user's
`original_outpost_los.webp`): the level ambient is a biome ambient after depth darkening
(§3.4), a few units per channel, so hidden rooms above the corridor measure
mean `(1, 1, 1)`, 99th percentile `(2, 2, 2)`: background walls are only just
distinguishable, as predicted. No item, machine or character of a hidden room is drawn
at any brightness; what a player calls "seeing the next room" is always LOS-visible
area.

**Worked example C** (original, outpost, `original_shadows.webp`): the character stands
in the upper corridor.
- The lower-left room (machines, cabinet, stairs; mean `(13, 16, 20)`) shows items, so
  it is **visible**, not hidden: sight reaches it through the stair opening, because
  platforms and stairs cast no LOS shadow and no wall lies between. It is dim only
  because it is poorly lit (`2·lightMap·scene`, §4.5); the overlay plays no part.
- The red area below the ladder shaft is a visibility wedge through the open hatch:
  items lit by a red lamp are drawn inside the wedge, and its sides fade over the
  penumbra wedges (§5.2 step 4) plus the 4-tap blur.
- The area to the right of the wedge (mean `(3, 1, 1)`, dark red) is hidden: background
  target × level ambient, nothing else.
- Soft LOS borders: the penumbra ramps the LOS texture over an angle equivalent to a
  ~20-unit eye; the overlay then averages four point-sampled taps ±0.005 UV
  (±9.6 px horizontally, ±5.4 px vertically at 1920×1080), so a hard LOS edge becomes
  a band about 19 × 11 px wide made of 0, 25, 50, 75, 100 % steps (UNVERIFIED on
  screen: needs a zoomed crop of a hard edge).

**Worked example D** (original, `original_window_view.webp`): the character stands in
a vertical shaft next to doors with windows. Two visibility cones leave through the
door windows (the window rectangle is cut out of the door's LOS segment, `doors.md`
§11, §4.7 here). Inside a cone the level outside is fully drawn and lit: level
background, level walls (with a level these are part of the background target, already
tinted by the ambient when lighting is on, `C/Map/Levels/LevelRenderer.cs`), then
`2·lightMap` from lights and ambient. Outside the cones the level shows only as
background target × ambient, i.e. black (`(1, 1, 1)` measured below the shaft).

**Expected original test mode** (UNVERIFIED, no screenshot yet): with a random vanilla
biome (§3.5), e.g. The Great Sea (`ambient 4,6,8`, `background 2,4,5`), the Humpback
of example A would show the hidden ocean as `(0, 0, 0)`, the exterior shell at mean
≈ `(1, 2, 2)` with highlights ≤ `(4, 6, 8)`, inner walls `0`; Hydrothermal Wastes would
tint everything dark red with blue = 0. Verify by testing Humpback in the original's
editor test mode a few times (the biome is random) and measuring the same regions.

### 5.5 LOS fade-in at round start (camera transition)

Source: `C/CameraTransition.cs`, `C/GameSession/GameModes/SinglePlayerCampaign.cs`,
`C/GameSession/GameModes/MultiPlayerCampaign.cs`, `C/Characters/Character.cs`.

Why "all rooms are visible while loading": during the round-start camera transition
the controlled character is taken away (`Character.Controlled = null`), which also
clears the LOS view target, so §5.1 draws no LOS at all: the whole sub and outpost are
shown lit, as in the free camera.

Single-player campaign, after the loading screen closes:
- **First round** (or after a campaign reset): camera centred on the start outpost (or
  the main sub) with zoom `0.8 / (max(border width, height) / camera width)` (also
  lowering the minimum zoom to that), waits until the intro slideshow's last text is
  shown, then a transition with a **1 s wait** and a **5 s pan**.
- **Later rounds**: a transition with no wait and a 5 s pan from zoom 0.5, toward the
  controlled character (or the main sub when there is none; then LOS is not faded in).
- Both: end zoom 1.0, no fade to black, Escape interrupts, the character keeps its
  inputs cleared and its AI off during the transition.

Transition timeline (`t` counts from `−wait` to the pan duration `P`; `p = max(t,0)/P`):
- camera position `smoothstep(start, end, p)`, zoom `smoothstep(startZoom, endZoom, p)`
  (the end position follows the character as it moves);
- while `p > 0.8` (the last 20 % of the pan, 1 s for `P = 5`): LOS is enabled, the view
  target becomes the character, and **`LosAlpha = (p − 0.8) · 5`**, a linear ramp from 0
  to 1, written each frame; the overlay alpha is `obscure × LosAlpha` (§5.4), so hidden
  areas fade from fully shown to fully covered;
- after the pan: an end wait of 0.1 s holding the end position and zoom, then LOS on,
  `LosAlpha = 1`, control returned to the character.
- Dev mode skips the LOS parts (LOS stays off).

Multiplayer campaign uses the same transitions; for the first round the client also
sets `LosAlpha = 0` before starting it. Test mode, sub editor test and plain single-player missions start no
transition: LOS is on with `LosAlpha = 1` from the first controlled frame (§5.1).

## 6. Water

### 6.1 Hull water surface

Simulation rules: `hull-water.md` §2.2, §2.5, §2.6, §3. What drawing needs:

- Hull volume = width × height. Water volume is clamped 0..volume × 1.05.
- Target surface height = hull bottom + **water volume** / width. The simulated surface
  ignores depths below 1 unit; the drawn surface ("draw surface") does not.
- Both ease toward the target by `dt·10`, never below the bottom and **not clamped at the
  top** (an overfull hull's surface may sit up to 5 % of its height above the top). The
  draw surface eases **every tick**; the simulated surface only while the hull updates.
  Loading or moving a hull sets both directly to the target.
- Water is drawn from the **draw surface** plus the wave offsets.
- A hull whose water is zero, whose interior wave offsets are ≤ 0.1 and whose draw surface
  is within 1 unit of the bottom stops updating; a non-updating hull draws no water at all
  (§6.4).

### 6.2 Waves (simulation, summary)

Wave columns every 32 units (`ceil(width/32) + 1` points; the last one may lie beyond the
right edge). Per fixed update (not scaled by dt): position += velocity; points pushed past
the hull top or bottom are clamped and their velocity reversed and halved; acceleration
`−0.01·y − 0.02·v`; spread to neighbours with factor 0.02 (two passes into velocities,
then the same deltas twice into positions), plus coupling across open horizontal
room-to-room gaps when both surfaces lie within the gap's height. Gaps also set or add
edge-column velocities when water flows. Full rules: `hull-water.md` §3, §7.2, §8.3;
rendering only reads the offsets.

### 6.3 Water shader

Inputs per vertex: position (world), colour channels used as parameters:
R = horizontal distortion strength, G = vertical distortion strength, B = water colour
strength, A = output alpha. Texture coordinates = the vertex's own screen UV (so an
undistorted sample reproduces the scene).

Per pixel:

1. Bump sample from `waterbump.png` (linear, wrap) at `uvOffset + uv·bumpScale` (the
   original averages two taps, which coincide because the bump position is always zero).
2. Sample position = `uv + ((bump.r − 0.5)·waveWidth·R, (bump.g − 0.5)·waveHeight·G)`,
   with `waveWidth = 0.01·z` and `waveHeight = 0.33·z`.
3. Colour = scene sample at that position; alpha = A; then
   `colour = lerp(colour, colour × waterColour, B)` with `waterColour` =
   `(0.375, 0.4, 0.45)` stored as bytes `95,102,114`.
4. A blurred variant (four diagonal taps) exists for a global blur amount that is 0 in
   vanilla.

Bump mapping placement: `bumpScale = (viewWidth/W · 2, viewHeight/H · 1.5)`, i.e. the
bump texture repeats every `W/2` world units horizontally and `H/1.5` vertically
(resolution dependent, derived). `uvOffset` anchors the pattern in world space:
`((WavePos + camera-dependent term) · (2, 1.5))` divided by the screen size, Y negated,
wrapped to 0..1. For indoor water the submarine's world position is subtracted so the
pattern moves with the sub. On Linux/macOS builds the outdoor offset gets one extra view
width (a phase shift only).

### 6.4 Water and air passes (§3.2 step 9)

Drawn into `final`, NonPremultiplied:

1. **Full-view water quad** covering the camera view, parameters `(0.1, 0.1, 0.5, 1)`
   (bytes `25,25,127,255`), sampling the `water` target. Everything not covered later —
   the ocean around the sub, anything outside hulls — appears slightly distorted (about
   ±1.65 % of the screen height vertically at `z = 1`, ~±0.1 % horizontally, scaled by
   bump deviation) and tinted to ≈ `(0.69, 0.70, 0.72)` of its colour.
2. **Indoor water** (only when `z > 0.6`), per wave column of each visible hull that is
   updating:
   - water body from the bottom up to `surface − 10` (offset by two sines of amplitude 2:
     frequencies 0.01 and 0.05 per unit of x, phases from `WavePos.x`·0.25 and
     −`WavePos.x`), parameters `(0.1, 0.1, 0.5, 1)`;
   - a surface band from the wave surface down to that offset line, parameters
     `(0.5, 0.5, 0, 1)` at the surface and `(0.2, 0.1, 0.9, 1)` at the band bottom
     (strong distortion and no tint at the surface line, strong tint below). The band
     shrinks to nothing as the surface comes within 10 units of the hull top.
   At `z ≤ 0.6` hull water simply shows the full-view water quad.
3. **Air**: for each visible hull, the part above the (wavy) surface, or the whole hull
   rectangle when the hull is not updating, drawn with the `scene` target, point
   sampling, exact screen UVs, no distortion or tint. Consecutive columns with an
   unchanged surface height are merged into one quad.

Buffer limits: 2000 air vertices per frame and 3000 indoor vertices per entity grid; a
hull that does not fit is skipped (if its air quad is skipped, the whole hull looks like
outside water). Abyssal need not reproduce the limits (derived; low impact).

### 6.5 Water outside the submarine without a level

The full-view quad still applies (tint and static distortion over the background).
`WavePos` does not move without a level, so the outdoor distortion is fixed in world
space and indoor surface sines are frozen (derived; verify in test mode).

## 7. Post-processing

Chosen per frame from:

- Chromatic aberration (only the base share is gated by the setting; the level and
  character shares below are added either way, `C/Screens/GameScreen.cs`,
  `level-rendering.md` §11.1, applied 2026-12-21): setting on (default) → base strengths
  `(−0.02, −0.01, 0)` for
  R, G, B; level renderer adds `(−0.03, −0.015, 0) × levelStrength`; a controlled
  character adds afflictions' `(−0.03, −0.015, 0) × strength` and, with the radial
  distortion setting, `−radialDistortStrength` on all channels.
- Blur (character only): distance `blurStrength · 0.005`.
- Distort (character only): `distortStrength`, UV offset `WavePos · 0.001`, texture
  `distortnormals.png`.

The technique is the concatenation of the active effects (Blur, ChromaticAberration,
Distort in that order); none active → plain copy. Final pass: Opaque, linear clamp.

Maths:

- Radial distortion per channel with strength `k`: `c = uv − (0.5, 0.5)`, `d = k·|c|²`,
  sample at `uv + (d² + d)·c`. With the default strengths red is sampled up to ~1 % closer
  to the centre at the corners (about 10 px at 1920 wide), green half that, blue exact.
- Blur: average of four diagonal taps at ±distance.
- Distort: average of two `distortnormals` taps at `uv ± offset`/`uv − 2·offset`,
  displacement `(n.rg − 0.5) · distortScale`.
- Positional distortions (≤ 10 per frame, gameplay): each pulls the image toward an
  origin with strength and radius (radius `r/1000 · z`, aspect corrected), applied one at
  a time with ping-pong targets before the main post pass.

Implementation status (Abyssal): `abyssal-render/src/world/screen_fx.rs` and
`shaders/post.wgsl`, values in `WorldFrame::screen` (`ScreenEffects`, computed by the
viewer from the controlled character's health, `character-hud.md` §8.5).

- Step 16 grain: drawn into `final` after the LOS overlay, NonPremultiplied, colour ×
  a per-pixel hash (our own function; visual noise only), alpha `intensity · |uv − c|²`
  clamped to 1, a new seed every frame (frame counter).
- Step 17: with blur or distortion active one pass combines them: the distortion moves
  the sampling point (two `distortnormals.png` taps, wrap sampling, the normal map
  stretched over the screen), then every channel is sampled at its radially distorted
  point through the four-tap blur. The composition order inside the combined technique is
  UNVERIFIED (check: a screenshot of the original with blur and aberration together).
  Otherwise the aberration-only pass or a plain copy as before.
- Aberration: base `(−0.02, −0.01, 0)` while the chromatic aberration setting is on;
  afflictions and the level's strength (`level-rendering.md` §11.1) `(−0.03, −0.015, 0) ×
  strength` and `−radial` on every channel (when the `radialdistortion` setting is on)
  whatever that setting says (2026-12-22).
- `WavePos` is 0 without a level, so the distortion offset is 0; with one it follows
  `level-rendering.md` §3.4.
- Not yet: positional distortions (no gameplay source yet).

## 8. Other visible passes on a resting submarine

### 8.1 Wall damage shader

Walls (structures with a body, not platforms) are drawn per section through the damage
shader, which samples `walldamage.png` (stencil) **with the wall sprite's own texture
coordinates** (wrap):

- `cutoff = lerp(0, 0.65, sectionDamage / maxHealth)`; colour cutoff = `1.2 × cutoff`.
- Pixels with stencil alpha < cutoff are discarded (holes).
- Alpha = `min((stencilA − cutoff)·50, spriteA)`.
- Colour = `lerp(stencil.rgb, sprite.rgb·tint, clamp((stencilA − 1.2·cutoff)·200, 0, 1))`
  (stencil colour shows along hole edges).
- The stencil alpha is never below 10/255 (measured), so undamaged walls render exactly
  as their plain sprite. An undamaged wall is drawn as one piece instead of per section.
- Batches are restarted when a section's cutoff differs from the current one by > 0.01.

In the sub editor walls are drawn without the shader.

### 8.2 Background sprites and drop shadows

A structure prefab's background sprite (revealed through holes) is tiled over the
structure rectangle with `BackgroundSpriteColor`, slightly behind the structure. Structures
with a body draw a **drop shadow** by default: the background sprite again in black at
50 % alpha, offset by `dropshadowoffset`, or automatically 10 units toward the
submarine's centre (vertically for horizontal walls, horizontally for vertical walls).
Drop shadows are visible on a resting sub.

### 8.3 Gap glow (gameplay)

For each open gap leading outside through a wall: `pointlight_rays.png` drawn additively
into the light map, centred on the gap, whole texture, **uniformly** scaled: a square whose
side is the longer side of the gap × `lerp(0.5, 2, n₁)`, rotated clockwise by `n₂·2π`. Colour =
the current ambient light with its HSV value raised to at least 0.4, opaque, × `lerp(0.5, 1,
n₀)` on the **alpha only**. The noise is the cached map (`perlin-noise.md` §3) at the total
game time `T` and the gap's own phase `φ` (one unsynced draw in 0..1 when the gap is made):
`n₀ = M(0.05·T, φ)`, `n₁ = M(0.01·T, φ)`, `n₂ = M(0.001·T, φ)` (settled 2026-12-22). So the glow
breathes over tens of seconds and hardly turns.

### 8.4 Hulls themselves

Hulls draw nothing in game except decals and ballast flora (back pass) and painted
section colours (main pass, depth 0.8). Hull outlines, water bars and oxygen tint are
editor/debug only.

## 9. Culling

Entities are culled against the view rectangle inflated by a margin; the visible set is
rebuilt only when the view moved more than a threshold or after an interval (values in
`Submarine.cs`, to be captured in the entity spec). Submarines below the level's max
entity depth are skipped. Characters have their own visibility check, which also enables
or disables their limb lights.

## 10. Performance notes (what the original does on the CPU)

| Work | Original | Caching / budget | Abyssal plan |
|---|---|---|---|
| Light volumes (visibility polygons) | CPU ray casts on a background thread (polled every 10 ms) plus CPU mesh building | Recalculated only when needed; at most **5** recalculations started per frame, stalest lights first; results arrive ≥ 1 frame later | CPU polygons as in the original, cached per light and rebuilt when a door reaching the light moves; per-frame lights every frame; no budget or delay (ADR 0016, Q2); meshes rasterised on the GPU |
| Recalc triggers | light moved ≥ 10 units (smaller moves translate the old mesh), rotated ≥ 0.02 rad, range changed ≥ 10, target size changed, a hull in range changed after the last calculation (only hulls that were visible to the light, or became visible), another sub moved > 5 units relative to the light's sub, hull lists of subs refreshed; flashlights always | per light | same rules decide when cached GPU data is stale |
| LOS shadows | CPU per frame: 2 quads + 2 penumbra wedges per hull in range | none | GPU: extrude segments in a vertex/compute shader |
| LOS merge offsets | CPU on hull add/move/remove | cached on the hull | precompute on load and on change |
| Water/air geometry | CPU per frame, per 32-unit column | none | GPU from the wave height buffer |
| Hull darkening, halo, sprites | sprite batches | none | instanced quads |
| Light map | `W·s × H·s` RGBA8 | recreated on resolution/scale change | same size; clamp to 1.0 before the multiply if a float format is used |

Characters stop occluding light sprites below zoom 0.5 (an original optimisation that
changes the image; reproduce).

## 11. Edge cases and errors

- Invalid (NaN/infinite) hull vertices mark the hull invalid; it is ignored by lights.
- A light exactly on a polygon point skips that point.
- If light volume generation fails, the light is disabled.
- Light map scale changes take effect on the next frame (targets recreated).
- Very long walls are split (§4.7) so 9000-unit extrusion stays sufficient.

## 12. UNVERIFIED items

1. Settled 2026-12-22: the LOS shadows and penumbrae are drawn with the state left by the
   last HUD batch, NonPremultiplied, i.e. ordinary alpha blending.
2. Settled 2026-12-22: flicker and gap glow use the cached noise map (§4.2, §8.3).
3. Exact on-screen magnitude of the water distortion (§6.3–6.4). The source and the texture give
   at most ±0.41 % of the screen height in open water at zoom 1 (`waterbump` green 99–159), i.e.
   4.4 px at 1080 rows, and five times that at a hull's surface line. A screenshot of a flooded
   hull at zoom 1 and 2 would confirm it.
4. Settled 2026-12-22: without a level nothing moves `WavePos`.
5. Which biomes the test mode can pick and whether the background top sprite is visible
   at the test sub's position. Verify by starting test mode several times.
6. Settled 2026-12-22 from the source: both use the multiplication that scales all four
   channels, so the halo and the lights without shadows go with the square.
7. Settled: the user's install is the Windows build, which is also the build Abyssal follows (Q3).
8. Wheel delta per notch (assumed 120, as MonoGame reports on Windows). Verify on the
   SDL backend by logging one notch.
9. Hidden-area brightness in the original's test mode (§5.4, "Expected original test
   mode"). Verify with a Humpback LOS screenshot from the original's editor test mode
   and the region ratios of §5.4 worked example A.
10. Exterior lighting in test mode (§4.5 "Outside the hulls"): the exterior shell black,
    turrets ≈ `2·ambient·colour` off-beam, ≈ 2× inside their beam. Verify with an original
    editor test-mode screenshot of the Humpback (a known biome, read from the background
    colour) by sampling a turret base, its barrel and the outer shell face.

## 13. Test plan

Fixtures are hand-written minimal submarines/prefabs (no install files in the repo).
Install-dependent checks are `#[ignore]` and read `ABYSSAL_GAME_DIR`.

- **Camera numeric tests**: world→screen and back for several `(P, z, W×H)` values; global
  zoom scale for 1280×720, 1920×1080, 2560×1080 (ultrawide uses 16:9 width), 3840×2160;
  zoom clamping; free-camera displacement after N updates with a held key (velocity
  easing); wheel zoom keeps the world point under the cursor fixed; middle-mouse pan.
- **Light falloff**: render one non-shadow light into an otherwise black light map and
  compare the radial profile with the texture profile in §4.3 (ignored test reading the
  install texture). Check `2·lightMap·scene` with a 0.5 map leaves the scene unchanged
  and saturation at 8 bits.
- **Brightness animation**: blink, pulse and flicker values at fixed times.
- **Light volume geometry**: hand-made hull layouts (single wall, L-corner, door with
  window, box room) → compare the visibility polygon with expected vertices; rim offset
  25 units; mitre cap 100.
- **LOS segment merging**: two walls meeting at a corner and a T-junction → merged end
  points as per §4.7 limits.
- **Water**: surface easing toward the target; band shrinking near the hull top; air quad
  merge rule; zoom 0.6 threshold.
- **Damage shader**: cutoff → discard/alpha/colour values for chosen stencil alphas;
  undamaged wall identical to the plain sprite.
- **LOS content** (§5.4): fixture sub with one wall that has a background sprite
  (tinted), one depth-0.95 structure, one depth-0.6 structure with a background sprite,
  one depth-0.6 structure without, one item and one character, all behind a LOS wall:
  the hidden pixels equal `backgroundTarget × losColour` and contain exactly the
  background sprite (plus drop shadow), the depth-0.95 sprite and the depth-0.6 sprite
  with a background sprite; the wall plating, the plain depth-0.6 structure, the item and
  the character are absent; lamps lighting the area change nothing.
- **Screenshot parity** (manual first, then automated): original in test mode (fixed biome
  once Q1 is decided) vs. Abyssal at 1920×1080, zoom 1: (a) sub with lights on, empty
  hulls; (b) lights off; (c) half-flooded hull at zoom 1 and 0.5; (d) LOS Transparent and
  Opaque with a character; (e) sub editor with lighting toggled on and off; (f) chromatic
  aberration on/off.

## 14. Open questions for the user

- **Q1**: The original picks a random biome for the level-less test view. Should Abyssal
  use a fixed biome by default (which one), a user choice, or random like the original?
  **Decided 2026-12-20 (ADR 0017, replacing ADR 0010's "default colours")**: random like
  the original, uniform over the candidates of §3.5, with a `--biome <identifier>`
  override for reproducible screenshots.
- **Q2**: Light volumes: recompute everything on the GPU every frame (smoother, may
  differ slightly from the original's lagging updates) or reproduce the 5-per-frame
  budget and asynchronous delay for exact parity?
- **Q3**: Match the Windows or the Linux build where they differ (half-pixel offset, water
  UV phase)?
- **Q4**: The sub editor starts with lighting off, like the original. Keep that default?

## 15. Implementation status (Abyssal)

**With a level** (2026-12-22): the level parts of the frame are drawn as in
`level-rendering.md`; what is done and what is missing is listed there in §20.

Implemented (`crates/abyssal-render/src/world/`, shaders `world.wgsl`, `screen.wgsl`,
`light.wgsl`, `water.wgsl`, `los.wgsl`; `abyssal play --sub <name>`):

- §2 camera transform, zoom scale and limits; the gameplay camera (free and follow
  modes, computed zoom, offset, shake) as in `camera.md` (status there). Middle-mouse pan
  of the free camera only with `play --dev` (the game screen has none).
- §3.2 passes 1–13 and 15–17 for a level-less view: back structures, walls, light
  map, background, main scene, water copy, water and air, walls, front entities, light
  multiply, LOS overlay, grain, post-process (blur, chromatic aberration, distortion;
  status in §7).
- §4: ambient clear, background lights, hull ambient fill, walls blacked out, light
  sprites, light volumes (ADR 0016, `world/light_volume.rs`, `light.wgsl`
  `vs_volume`): the §4.4 visibility polygon and its fan + mitred 25-unit rim are built
  on the CPU and drawn additively into the light map at light-map resolution, so
  shadow edges are smooth at any zoom and every boundary fades over the rim (the
  earlier per-light shadow-mask atlas, which showed stair steps when zoomed, is gone).
  Readings of §4.4 the code makes (to confirm against the reference): an edge is
  split at a crossing unless the crossing is within 2.2 units of that edge's own end
  (the other edge may still split); in the "different edges" case the far hit is the
  farther of the two ray hits and the point is added when the nearer hit is at least
  0.8 × the point's squared distance; "neither ray near the point, different edges"
  adds both hits; merging keeps the point with the smaller x. The light square is
  `range` (no override textures, so no origin offset or rotation; directional lights
  not done). Lights inside a hull see none of its edges (none face the light).
  Regression test: a light 0.01–100 units above a long split floor lights nothing
  below it (the extruded-quad shadows of an earlier version leaked there).
  Structure shadows use the physics body rectangle (`bodywidth`/`bodyheight`/
  `bodyoffset`/`bodyrotation`, the same rectangle as `physics.md` §3.11); structures
  without a body (and `DisableCollision` instances and stairs) cast none (§4.7; until
  2026-12-22 they used their sprite rectangle, which put full-height black bands across
  rooms behind the Mule's `piratesub10` background parts). Doors cast shadows from
  their closed part (top part for doors, left part for hatches, none when fully open;
  the window, scaled from the leaf sprite pixels and moving with the leaf, is cut out
  of both the shadow and the LOS segment, `doors.md` §11); a door that moved more than
  5 units or reached 0/1 rebuilds the volumes of the lights it reaches and re-uploads
  the LOS segments: every door has a LOS segment (merged at build as if closed) cut to
  its closed part, none when fully open. Merged ends are not recomputed while doors
  move (the original does). Per-frame lights (`WorldFrame::dynamic_lights`, fires)
  get their volumes rebuilt every frame.
- §4.2 brightness animation (blink, pulse, flicker with Perlin noise at (u, u/2),
  UNVERIFIED noise); light sprites follow their light's brightness.
- §4.7 LOS segment merging (intersection or nearest point within the stretch limits;
  doors limited to 35 units).
- §5: LOS texture from wall centre-line segments with penumbra wedges. The view point
  is the controlled character's head (interpolated draw position; the torso's while the
  head pokes through a sight segment, §5.2 step 2), else the debug point (key V). Translucent mode flashes red with the damage overlay timer (§5.4). Vision
  obstruction: see the 2026-12-22 fixes below. Hidden-area content and brightness
  match §5.4 worked example A (measured 2026-12-20, ratios within webp noise).
- §6.3–6.4: full-view water quad, indoor water body and surface band (zoom > 0.6), air.
- §8.1 damage shader: walls of the damage pass carry a wall tag; the fragment finds its
  section along the wall's unrotated axis (sections from `wall-damage.md` §3) and applies
  the stencil cutoff, alpha and edge colour with the section damage of the frame
  (`WorldFrame::wall_damage`). Batching by cutoff is not needed (one draw per texture run).
- §6.1–6.2 per frame: hull water comes from the simulation (`hull-water.md`): draw surface
  and wave heights; water is drawn per 32-unit column with the surface linear between
  the column's two wave points (`water_columns`, `WorldFrame::hull_water`).

Abyssal deviation (decided by the user 2026-12-20): a water column whose surface is less
than one screen pixel above the hull bottom is drawn as air. Without it the residual
waves of a nearly empty hull (hundredths of a unit) flip the row above the floor between
air and the strongly distorted surface band every tick, a visible flicker while pumping
out. The original most likely shows the same flicker (same per-pixel rule, UNVERIFIED);
screenshot parity may differ in that one row.

Decisions (ADR 0010, ADR 0017): random vanilla biome with a `--biome` override (Q1, ADR
0017; it replaced the earlier default colours); light
volumes always current, no recalculation budget (Q2, ADR 0016); Windows behaviour where builds
differ (Q3); editor lighting off by default when the editor exists (Q4).

Implementation impact of the 2026-12-20 LOS review (§3.5, §5.4, §5.5):
1. LOS pass order, blend, colour and background-target contents are correct; hidden
   rooms showing walls and panels is the expected result of the default ambient, not a
   pass bug. No change to `los.wgsl` or the step 2/5 targets.
2. Level-less view colours: take ambient, clear colour, background texture colour, the
   `Background`/`BackgroundTop` sprites and water particles (texture, colour, scale,
   velocity) from a vanilla level generation entry picked as in §3.5 instead of the
   built-in defaults (ADR 0017: uniform random pick, `--biome <identifier>` override,
   chosen identifier logged, unknown identifier → i18n error listing valid ones). This
   darkens the ocean, the ambient-lit areas and the LOS-hidden areas together.
3. Round-start camera transition with the `LosAlpha` ramp (§5.5) when campaigns exist;
   test mode needs none.
4. Optional parity check: the 4-tap blur band (§5.4, example C) and a test-mode
   screenshot of the original (§12 item 9).

Implementation impact of the 2026-12-20 exterior-lighting review (§4.5 "Outside the
hulls"):
1. A nearly black sub exterior (shell, turret bases, hardpoints) is the original's result
   for every vanilla biome. The rules are: ambient clear, hull fill, wall blackout before
   normal lights, and background lights before both. The light map pass in
   `renderer.rs` (step 4) already follows them, so no change is needed there, nor to the
   ambient, nor to ADR 0017.
2. **Change: turret child lights must use the sub's saved values.** `view/turrets.rs`
   builds each beam from the prefab's `TurretDef::lights` (`is_on`, `range`, `color`,
   `cast_shadows`, `draw_behind_subs`). The item's saved `LightComponent` element is
   ignored. `abyssal-sim/src/submarine.rs` builds `LightState` from the saved element,
   but only for top-level `prefab.lights`. Apply the same per-instance reading (saved
   `range` clamped 0..4096, `lightcolor`, `ison`, `castshadows`, `drawbehindsubs`, the
   prefab-upgrade colour rule) to turret child lights. For example, the Humpback saves
   range 2048, but Abyssal now draws the prefab's 2500, and a beam switched off in a
   save stays lit. Test: a fixture sub whose turret light is saved with `IsOn="False"`
   and `Range="1000"` gives no beam, and with `IsOn="True"` a beam of range 1000.
3. Halo (§4.5 step 4), already listed under "not yet". It is the only light that reaches
   the exterior shell near a controlled character. It is drawn after the blackout and
   casts no shadows. At ambient 4,6,8 it adds up to ≈ 0.076 (≈ 19/255) at the
   character, so a wall there shows ≈ 15 % of its unlit colour.
4. Gap glow (§8.3) at open breaches, not done. It is the only ambient-coloured light that
   reaches into a hull.
5. Optional check: sample a test-mode screenshot (§12 item 10).

- §3.5 level-less biome (ADR 0017, 2026-12-20; `crates/abyssal-content/src/levels.rs`,
  `crates/abyssal/src/view/biome.rs`): uniform random pick over the non-end-zone entries
  ordered by identifier hash (process-local RNG), `play --biome <identifier>` (any entry,
  letter case ignored; unknown → error `view-biome-unknown` listing the identifiers), the
  chosen identifier logged at `info`; ambient and clear colour from the entry, default
  colours only when no entry is loaded. Background sprites: `b = (camX, −camY) × 0.05`,
  the top sprite over the first `−b.y` rows (source from `b`, wrapping), then the
  background sprite from texel row `max(b.y, 0)` down to its bottom edge (one texture
  height at most; nothing once `b.y` passes its height; reading of "at most one texture
  height", to confirm), tinted `BackgroundTextureColor`. Water particles: four layers as
  above, the tile period is the texture size × `s` × `WaterParticleScale`, the scroll
  advances by the velocity × `WaterParticleScale` per second and wraps at the texture
  size. Both are drawn first in the background pass (`ParticleLists::backdrop`).
  Positions follow the real world (sub drift added back), quads are placed in the drawn
  frame.

- §4.5 highlight map (2026-12-20, `item-sprites.md` §17): a screen-sized target cleared
  to opaque black, the focused item's silhouettes, blurred black copy and scanlines
  (`highlight.wgsl`, drawn by the character pass with frame textures), added to the light
  map after the light sprites and before the character silhouettes. Items drawn per frame
  (`item-sprites.md` status) interleave with the front list by depth
  (`SceneLists::front_depths`) and join the characters' sorted batch below water.

Submarines drawn at their own positions (§1.1; 2026-12-21,
`abyssal-render/src/world/placement.rs`, `crates/abyssal/src/view/sub_frames.rs`): the view
still draws in sub 0's frame (simulation world minus sub 0's drift since load; the camera of
`camera.md` is unchanged), and every other submarine is drawn at its own body position in that
frame. The static scene is built once with each sub where it was loaded and tags each element
with its sub (load index + 1): sprites in `WorldSprite::pad[1]`, lights, occluders, doors, LOS
segments and hulls in `WorldScene::subs`. Each frame carries one offset per sub
(`WorldFrame::sub_offsets` = the sub's current position in the drawn frame − its load
position). Sprites (all scene lists, walls through the damage shader with the section lookup
in the built frame, the hull ambient fill) move on the GPU after their body transform; water
columns move exactly each frame; lights, light volumes, door shadows and LOS segments are
re-placed on the CPU when a sub moved more than 0.5 units from where they were last placed
(the lights of the moved subs and every shadow-casting light reaching a moved sub's casters,
before or after, get new volumes; a welded sub's joint jitter stays below the tolerance).
Per-frame items, labels, wires, turret barrels and searchlights follow the same offsets;
characters, particles, decals, gap glows and other simulation positions were already in world
space. LOS segment merging (§4.7) now merges only within the same submarine. Translation only:
submarine bodies have fixed rotation (`physics.md` §3.3). Not moved: the console's debug hull
outlines (scene rects) and the indoor water bump offset (§6.3, not implemented). Docking hulls
created at run time are still not drawn (`docking-port.md` §24).

Electrical discharges (2026-12-21, `misc-item-components.md` §2.13): `WorldFrame::electrical_arcs`
is drawn additively into the light map after the character silhouettes (§4.5 step 3) and into
`final` after the additive particles in subs (§3.2 step 12), through the per-frame sprite
buffer of the glows (slot 2).

The visible light limit (§4.5 step 1) is `view/light_limit.rs`; whether a light belongs to
the player's submarine is told by its place inside that submarine's borders.

Not yet: positional
distortions, culling (the whole scene is
drawn every frame), screenshot parity with the original.

Measured (RTX 3050 Laptop, 1920×1080, everything on, vsync off): Humpback (2,050
sprites, 39 lights) ≈ 550 frames/s, Typhon (3,075 sprites, 66 lights) ≈ 440 frames/s;
the scene is built in 14–20 ms. Light volumes (2026-12-20, same machine, 1920×1022 window,
other builds running): Humpback's 14 volumes are built in 0.4–0.6 ms at upload, a
moving door rebuilds 3–10 of them in 0.2–0.5 ms; frame rate 490–800 frames/s against
340–640 with the mask atlas (noisy, not slower).

Halo, gap glow, damage shader check and debug pass (2026-12-21, from this spec only):
- §4.5 step 4 halo (`crates/abyssal/src/view/glow.rs`, `WorldFrame::halos`): `pointlight_bright.png`,
  512 units wide, colour `(0.3 − mean ambient rgb)` on all four channels (≥ 0), drawn with
  the additive sprite pipeline as the **last** light-map draw; around the controlled
  character's interpolated collider position, else around every living `human` aboard a
  submarine. At the Cold Caverns ambient (4,6,8) it adds `0.2765² ≈ 0.0764` (19.5/255)
  at the centre, the "≈ 19/255" of item 3 above. Only with lighting on.
- §8.3 gap glow (`view/glow.rs`, `WorldFrame::gap_glows`): drawn additively right after the
  hull fill and before the wall blackout. A gap qualifies when it is the breach gap of a
  wall section (`WallSection::gap`), open > 0 and links fewer than two hulls. Abyssal
  readings (UNVERIFIED, the section leaves them open): the quad is the gap rect's
  **width × height** × `lerp(0.5, 2, n₀)` centred on the rect, rotated by `n₁ · 2π`,
  coloured `raise_value(ambient, 0.4) × lerp(0.5, 1, n₂)` (alpha too); `nᵢ` = Perlin
  `noise01(u, u/2, i)` with `u = 255 · phase + 0.5 · t` (t in seconds); the phase is the gap's own unsynced draw
  (`GapState::glow_phase`, `hull-water.md` §11).
- §8.1: the damage shader was already complete; the section lookup and the per-pixel rule
  now have CPU mirrors with tests (`abyssal-render/src/world/wall_damage.rs`:
  `WallView::{to_unrotated, from_unrotated, section_at, section_centre}`, the spec formula
  against a reference texel function, holes growing monotonically with the ratio).
- Debug lines (Abyssal's own pass, after the post-process into the surface, before the GUI;
  `world/overlay.rs`, `debug.wgsl`, `WorldFrame::debug_lines`): world-space segments as
  constant-pixel-width quads, alpha-blended. Used by the console's `debugdraw`
  (`debug-console.md` §20).

Lights without shadows (2026-12-20): drawn at their texture origin and rotated (§4.4;
`WorldLight::origin`, `WorldLight::rotation`, `light.wgsl`); scene lights still use the
centred, unrotated default, turret searchlights use both (`turrets.md` §13). Per-frame
background lights ("draw behind subs") are drawn with the scene's background lights, before
the hulls are filled (§4.5); the other per-frame lights after the scene's. Shadowed volumes
ignore origin and rotation. The character pass accepts client-made textures
(`CharacterFrame::generated`, glyph atlas pages of `ItemLabel` text).

Turret child lights (2026-12-20, §4.5 "Implementation impact" item 2): `view/turrets.rs`
draws each beam from the loaded light state (saved `Range`, `CastShadows`, `DrawBehindSubs`
over the prefab's, with the prefab-upgrade colour rule, via the loader's `LightState`) and the
simulated on/off and colour (signals, `Simulation::light`); a beam switched off in the save
or by a signal draws nothing; brightness = voltage (0–1) when the light consumes power.
Nested light components other than turret children (nav terminal, sonar, controller lights)
are now in the item's light list and drawn by the static scene like top-level lights.

Lighting parity fixes (2026-12-22, `docs/audits/2026-12-22-parity-lighting.md`; where they
differ from the paragraphs above, these hold):

- **Searchlights were drawn twice.** The items' per-frame lights (`view/items/lights.rs`)
  repeated every turret light without the barrel's rotation, so a second full-strength cone
  lay along each turret's own axis. It lit the sea, the hull's underside and the light rim of
  the shell's background sprite, which showed as white (with aberration: red, green, blue)
  stretches along the hull. `ItemPrefab::is_turret_light` now decides for the static scene,
  the per-frame items and the turrets alike. The rim itself is in the texture and is drawn by
  the original too; at the ambient light alone it is nearly black.
- §4.4 volumes: the shape of `light_volume.rs` follows the corrected rules (rays 6 units
  apart at the far end, square around the texture, rim normals per axis, linear fade).
  Light colours come from a buffer each frame, so `set_color` acts at once.
- §4.7 casters: `view/casters.rs` builds them from the simulation and replaces them when a
  wall section breaks or is repaired and when ports dock (`LightFrame::casters`). The tunnel
  between docked ports is a hull of the frame (`LightFrame::tunnels`): ambient, water, air.
- §4.5: `lightmapscale` sizes the light, highlight, limb light and sight maps. Limb glow
  sprites have their map (`character-rendering.md` §7). Silhouettes skip the focused
  character and include held items in black. Halo and gap glow use the ambient of the moment.
- §8.3 as corrected: square, alpha only, cached noise.
- §5.2 obstructed vision: `view/vision.rs`, `Simulation::obstructed_vision`; the sight
  overlay has a strength (`LosView::alpha`) for §5.5, which still needs the camera
  transition.
- §6.3–6.4: the band follows the wave columns and vanishes in full rooms; the scene is
  sampled with wrapping.
- Structures' `<light>` children are drawn (`SceneBuilder::structure_lights`).
- GPU tests: `abyssal-render/tests/lighting_gpu.rs`.

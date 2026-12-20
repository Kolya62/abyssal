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
  `Content/Lights/pointlight_rays.png`, `Content/Map/walldamage.png`,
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
| NonPremultiplied | src·srcA + dst·(1−srcA) | same factors |
| AlphaBlend (premultiplied) | src + dst·(1−srcA) | same |
| Additive | src·srcA + dst | same |
| Opaque | src | src |
| Multiplicative (custom) | src·dst + dst·src = **2·src·dst** | src (default factors One/Zero) |

Textures loaded from the install are **not** premultiplied, so sprites use
NonPremultiplied. Float colours are converted to bytes by truncation (`0.1 → 25`).
`Color.Multiply(f)` scales all four channels and clamps to 0..255.

### 1.3 Sprite batches and depth

Sprite batches in "back to front" mode sort by sprite depth descending (depth 1 =
furthest back, drawn first). Deferred batches keep submission order. Render targets have
no depth buffer; ordering comes only from batch order and depth sorting.

### 1.4 Fixed update and interpolation

Game logic (camera movement, hull water, light brightness timers) runs at a fixed
60 Hz. Drawing interpolates camera position/zoom and physics draw positions between the
last two updates by the accumulator fraction.

## 2. Camera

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
  non-humanoids; aim offsets of held items; 0 when mouse look is off), eased by 0.05 per
  update. Gameplay detail.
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
   subs". Back-to-front, NonPremultiplied. Includes wall background sprites and their
   drop shadows (§8.2).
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
18. Speech bubbles, fade-to-black rectangle (`lerp(transparent, black, fade)`), debug LOS.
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
  level foreground objects are drawn in step 6. Details belong to a level-rendering spec.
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

Abyssal's level-less view should follow this path with a chosen biome (open question
Q1).

### 3.6 Sub editor draw path

The sub editor does not use the game screen passes:

1. If editor lighting is on (toolbar toggle, off by default): render the light map
   (§4.5) without a wall obstructor target, so walls are blacked out by drawing the
   damageable walls directly through the damage shader's solid-colour variant.
2. Clear the backbuffer to `subeditorbackground` (default `13,37,69`).
3. Background images (user reference images), back structures (depth ≥ 0.9 or background
   sprite), all other below-water entities and painted colours, damageable walls **without**
   the damage shader, over-water entities, placement previews, selection, grid.
4. If lighting is on: the light map multiplied over the backbuffer (Multiplicative).
5. HUD.

No water, no LOS, no post-processing. Ambient light in the editor is the loaded level's
ambient if any, otherwise `(3, 3, 3, 3)` (nearly black outside hulls). Lights inside hidden
containers or only visible when worn are given a transparent colour in the editor.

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
low voltage. Off or broken lights are disabled. Lights in hidden containers or worn
items are off.

Effective range for the culling test: `TextureRange` (= range × (1 + max |origin − 0.5|)
for override textures), or larger if the light sprite or tiled target size reaches
further.

### 4.2 Brightness animation

With a global light timer `t` (seconds, wraps at 100000):

- Blink: if `frac(t·blinkfrequency) > 0.5` the brightness is 0 for this frame.
- Pulse: brightness × `1 − amount·(sin(2π·frac(t·f)) + 1)/2`.
- Flicker: brightness × `1 − amount·perlin(u, u/2)` with `u = (t·flickerspeed) mod 255`
  (Perlin implementation: UNVERIFIED, belongs to a noise spec).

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
its edge), centred on the light position shifted by the rotated texture origin offset.

**Occluders** are convex hulls (§4.7). For each submarine (and the level), hulls whose
bounding box intersects the light circle are candidates; directional lights also drop
hulls entirely behind them. Only hull edges facing the light are used.

**Visibility polygon** (described as rules, not as the original's code):

- The square's four edges are always occluders, so the polygon is bounded.
- Edges are split where they cross each other (ignoring parallel axis-aligned pairs and
  crossings within ~2.2 units of an endpoint). Edges with an endpoint outside the square
  are dropped.
- Candidate points are the edge endpoints, merged when within 6 units on both axes,
  sorted clockwise around the light.
- For each point, two rays are cast from the light toward it, offset sideways by ±6
  units and reaching twice the half-size. The nearest edge hit by each ray decides:
  both rays end on an edge passing within 5 units of the point → the point is a
  polygon vertex; the rays end on different edges → add the far hit, plus the point
  itself when nothing clearly nearer blocks it (hit not closer than 0.8 of the squared
  distance); otherwise both hits; same non-point edge → nothing.
- Resulting vertices are merged within 6 units and sorted clockwise. Fewer than 3
  vertices → no volume.

**Mesh**: a fan from the light centre to the polygon vertices (vertex colour opaque
white) plus a soft rim: each polygon vertex gets a second vertex pushed **outward** along
the mitred normals of its two adjacent polygon edges by 25 units (mitre capped at 100
units), with fully transparent vertex colour. So light leaks ~25 units into walls and
fades there.

**Texture coordinates**: `0.5 + (vertex − light)/(2·range)` with V flipped; for override
textures the offset is rotated by the light direction, scaled by the source-rect/size
ratio and shifted by the origin offset; flip effects mirror U or V.

**Shading**: texture × vertex colour × `light.rgb · (light.a/255) · brightness`,
blended Additive (so the rim fades with the square of its interpolation factor,
derived).

**Non-shadow-casting lights** skip the mesh: the texture is drawn as a sprite of
diameter `2·range` (scale `range / (textureWidth/2)`, centred, or at the override
texture origin), rotated, colour `light × brightness` on all channels, Additive. Net
intensity is therefore ∝ brightness² here but ∝ brightness for shadowed volumes
(derived; reproduce as is).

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
  rotate their hulls.
- **Doors** create a hull covering the closed part of the door (two hulls when the door
  has a window: the parts above/below or left/right of it); disabled when fully open.
  Their LOS merge distance is 35.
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
the server in multiplayer. `LosAlpha` is 1 except during camera transitions.

### 5.2 LOS texture

Size `W·s × H·s` (light map scale). Red channel = visibility (1 visible, 0 hidden).

1. Clear to white; or, when the character's vision is obstructed (`ObstructVisionAmount`
   > 0, e.g. some wearables; gameplay), clear to black and draw `visioncircle.png`
   stretched toward the cursor (horizontal scale `clamp(|offset|/256, lerp(3.5, 1.5, a),
   10)`, vertical `lerp(4, 1.25, a)`, origin 20 % from the back edge divided by the
   horizontal scale, rotated toward the last cursor offset longer than 20 units).
2. Eye position: the character's head (draw position), unless the head pokes through a LOS
   segment relative to the collider, then the collider position; turrets use the barrel.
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

- Chromatic aberration: setting on (default) → base strengths `(−0.02, −0.01, 0)` for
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
- Aberration: base `(−0.02, −0.01, 0)`, afflictions `(−0.03, −0.015, 0) × strength`,
  `−radial` on every channel (when the `radialdistortion` setting is on), all only while
  the chromatic aberration setting is on (reading of "setting on →"; UNVERIFIED whether
  affliction aberration also shows with the setting off).
- `WavePos` is 0 without a level, so the distortion offset is 0.
- Not yet: positional distortions (no gameplay source yet), the level's aberration share.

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
into the light map at the gap, scaled to the gap size × `lerp(0.5, 2, perlin)`, rotated by
`perlin·2π`, colour = ambient with HSV value raised to at least 0.4, × `lerp(0.5, 1,
perlin)` on all channels.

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
| Light volumes (visibility polygons) | CPU ray casts on a background thread (polled every 10 ms) plus CPU mesh building | Recalculated only when needed; at most **5** recalculations started per frame, stalest lights first; results arrive ≥ 1 frame later | GPU compute (visibility from hull edges) every frame, or keep the dirty rules for parity (Q2) |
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

1. Blend state used for LOS shadow/penumbra drawing (§5.2). Verify: render a test sub
   with LOS and compare penumbra softness with Abyssal using alpha blending.
2. Perlin noise function used for flicker, gap glow and shake. Verify from the noise
   utility source in a separate spec.
3. Exact on-screen magnitude of the water distortion (§6.3–6.4). Verify with
   screenshots of a flooded hull at zoom 1 and 2.
4. Static `WavePos` without a level (§6.5). Verify in test mode: water surface sines
   must not move.
5. Which biomes the test mode can pick and whether the background top sprite is visible
   at the test sub's position. Verify by starting test mode several times.
6. Halo intensity formula (§4.5 step 4) and brightness² for non-shadow lights (§4.4):
   derived from blend state reasoning. Verify by reading pixel values of the light map
   via a debug capture, or by screenshot ratios.
7. Platform differences: the full-screen quad has a half-pixel UV offset on Linux/macOS
   builds, and the outdoor water UV offset differs (§6.3). Decide which build to match
   (the user's install is a 1.15.40.0 build; check whether it is the Windows or Linux
   build).
8. Wheel delta per notch (assumed 120, as MonoGame reports on Windows). Verify on the
   SDL backend by logging one notch.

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
- **Screenshot parity** (manual first, then automated): original in test mode (fixed biome
  once Q1 is decided) vs. Abyssal at 1920×1080, zoom 1: (a) sub with lights on, empty
  hulls; (b) lights off; (c) half-flooded hull at zoom 1 and 0.5; (d) LOS Transparent and
  Opaque with a character; (e) sub editor with lighting toggled on and off; (f) chromatic
  aberration on/off.

## 14. Open questions for the user

- **Q1**: The original picks a random biome for the level-less test view. Should Abyssal
  use a fixed biome by default (which one), a user choice, or random like the original?
- **Q2**: Light volumes: recompute everything on the GPU every frame (smoother, may
  differ slightly from the original's lagging updates) or reproduce the 5-per-frame
  budget and asynchronous delay for exact parity?
- **Q3**: Match the Windows or the Linux build where they differ (half-pixel offset, water
  UV phase)?
- **Q4**: The sub editor starts with lighting off, like the original. Keep that default?

## 15. Implementation status (Abyssal)

Implemented (`crates/abyssal-render/src/world/`, shaders `world.wgsl`, `screen.wgsl`,
`light.wgsl`, `water.wgsl`, `los.wgsl`; `abyssal play --sub <name>`):

- §2 camera transform, zoom scale and limits, free camera (keys from the bindings,
  Shift/Ctrl speed, wheel zoom about the cursor, middle-mouse pan).
- §3.2 passes 1–13 and 15–17 for a level-less view: back structures, walls, light
  map, background, main scene, water copy, water and air, walls, front entities, light
  multiply, LOS overlay, grain, post-process (blur, chromatic aberration, distortion;
  status in §7).
- §4: ambient clear, background lights, hull ambient fill, walls blacked out, light
  sprites, light volumes; shadows on the GPU with cached masks (ADR 0010).
  Each shadow-casting edge is drawn over its light's whole mask tile and the fragment
  tests the shadow wedge exactly (behind the edge, between the rays through its ends).
  An extruded quad left holes when a light sat nearly level with a long edge (light
  leaked through floors and ceilings and drew a straight band in the room next to it).
  Structure shadows use the physics body rectangle (`bodywidth`/`bodyheight`/
  `bodyoffset`/`bodyrotation`, the same rectangle as `physics.md` §3.11); structures
  without a body keep their sprite rectangle (UNVERIFIED). Doors cast shadows from
  their closed part (top part for doors, left part for hatches, none when fully open;
  the window, scaled from the leaf sprite pixels and moving with the leaf, is cut out
  of both the shadow and the LOS segment, `doors.md` §11); a door that moved more than 5 units or reached 0/1 redraws
  only the mask tiles of the lights it reaches and re-uploads the LOS segments: every
  door has a LOS segment (merged at build as if closed) cut to its closed part, none
  when fully open. Merged ends are not recomputed while doors move (the original does).
- §4.2 brightness animation (blink, pulse, flicker with Perlin noise at (u, u/2),
  UNVERIFIED noise); light sprites follow their light's brightness.
- §4.7 LOS segment merging (intersection or nearest point within the stretch limits;
  doors limited to 35 units).
- §5: LOS texture from wall centre-line segments with penumbra wedges. The view point
  is the controlled character's head (interpolated draw position; the head-through-a-
  wall fallback to the collider of §5.2 step 2 is not done), else the debug point
  (key V). Translucent mode flashes red with the damage overlay timer (§5.4). Vision
  obstruction (`visioncircle.png`) is not done.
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

Decisions (ADR 0010): default biome colours instead of a random biome (Q1); light
masks always current, no recalculation budget (Q2); Windows behaviour where builds
differ (Q3); editor lighting off by default when the editor exists (Q4).

Not yet: biome background sprites and water particles (§3.5), merge propagation when
hulls move (§4.7, static scenes only), halo, positional
distortions, `lightmapscale` and `visiblelightlimit`, culling (the whole scene is
drawn every frame), screenshot parity with the original.

Measured (RTX 3050 Laptop, 1920×1080, everything on, vsync off): Humpback (2,050
sprites, 39 lights) ≈ 550 frames/s, Typhon (3,075 sprites, 66 lights) ≈ 440 frames/s;
the scene is built in 14–20 ms.

# Parity audit: light, shadows and shaders (2026-12-22)

Comparison of our renderer with the reference source (1.15.40.0, commit 0ff1b79) and the vanilla data. The findings
come from reading both sides and from numbers worked out by hand or with small scripts on the install's textures and
XML. **No original frame was captured** for the comparison.

- **Confirmed: yes** = the rule was read in the reference and the matching place in our code was read, or its absence was
  searched for. **Partly** = the entry says what is open.
- Size: S = one place, M = several files of one subsystem, L = a new part.
- Paths: `C/` = `BarotraumaClient/ClientSource/`, `S/` = `BarotraumaShared/SharedSource/`, `SH/` = `BarotraumaClient/Shaders/`,
  `L/` = `Libraries/`; ours: `render/` = `crates/abyssal-render/src/`, `wgsl/` = `crates/abyssal-render/shaders/`, `view/` =
  `crates/abyssal/src/view/`. Our line numbers are those of the state before the fixes.
- Not listed: the finished level work (`level-rendering.md` §20) and the turned lamp sprites (`view/scene.rs`).
- Which build: the install is the **Windows** build (`Barotrauma.exe`), so the shaders without `_opengl` apply. The public
  `damageshader.fx` names an undeclared input in that variant; its `_opengl` twin shows the intended maths.
- The state of each fix is in §12, with one defect found after the comparison (F1).

## 1. The 15 differences the eye notices first

| # | Difference | Entry |
|---|---|---|
| 1 | Machine screens and LEDs do not glow: nav terminal, sonar and status monitors, reactor, engines, fabricators, junction boxes, buttons, switches and others | A1 |
| 2 | A diving suit does not narrow the view; in the original only a lit oval toward the cursor remains | C1 |
| 3 | Shadows are too wide: near a corner the lit area ends up to tens of units too early | B1 |
| 4 | Light fades out too fast at every shadow edge and wall face (square instead of linear) | B2 |
| 5 | A hole in a wall lets no light and no view through | B3 |
| 6 | Glowing monsters are dark (120 limb lights, 73 with a glow sprite) | A2 |
| 7 | Diving helmet lights do not shine | A3 |
| 8 | Flickering lights sway slowly instead of flickering | A4 |
| 9 | The glow of a focused item is up to 38 % too weak | D1 |
| 10 | The glow at a breach is a thin turning bar instead of a slow round glow | D2 |
| 11 | Lamps recoloured by a signal keep their old colour | A5 |
| 12 | A broken door and a tunnel made by docking in play keep the wrong shadows | B4, B5 |
| 13 | Glowing ruin walls and cracked ice walls do not glow | A6 |
| 14 | Turret beams start at the turret's centre, 20–36 units off the barrel | A7 |
| 15 | A nearly full room keeps a wavy band under its ceiling | E1 |

## 2. Does anything reflect or bounce light, or use normal maps?

**No.** A light is a texture multiplied by a colour and added to the light map; walls only stop it, and nothing computes
a second bounce or an angle of incidence.

Evidence:
- The light map is drawn with the graphics library's basic textured effect, additive (`C/Map/Lights/LightSource.cs:1500`–`1610`).
  Its lighting options are never switched on. No shader in `SH/` reads a light position, a normal or a height.
- Two textures look like normal maps, `waterbump.png` and `distortnormals.png` (mean colours 128,126,253 and 128,127,242). They
  are read only as offsets for the sampling position (`SH/watershader.fx`, `SH/postprocess.fx`).
- What looks like bounced light is painted: `pointlight_bounce.png`, used by the ordinary `lamp`, has a second bright ring. Its
  value is 0.69 at a quarter of the range, 0.78 at half and 0.29 at three quarters; `pointlight_bright.png` falls evenly (0.74,
  0.42, 0.13). The ring does not depend on the walls. We load the same texture.

## 3. Light sources

| # | Original | Ours | Reference | Our code | Effect | Size | Confirmed |
|---|---|---|---|---|---|---|---|
| A1 | A light whose colour has alpha 0 is still drawn when its sprite has an `alpha`; it is a pure glow sprite. 26 vanilla items work like this. Items with a body or a changing picture draw their glow sprites too (about 73 prefabs) | Lights with colour alpha 0 are skipped, and the glow sprites of all items drawn per frame are dropped, both the light-map copy and the copy on the item | `C/Map/Lights/LightManager.cs:271`, `LightSource.cs:1347`, `C/Items/Components/LightComponent.cs:104` | `view/scene.rs:1303`, `:1309`; `view/items/lights.rs:198` | Screens, buttons and warning lamps are dead in a dark room | M | yes |
| A2 | Limbs carry lights: 120 in the data, 73 with a sprite, 34 with a deformable one. The sprites go to a separate map first, so they cover each other instead of adding up | Parsed as a count only; no such map | `C/Characters/Limb.cs:334`, `:699`; `LightManager.cs:340`, `:496` | `content/characters/appearance.rs:306` (also C9 of the parity audit) | Glowing monsters are dark | L | yes |
| A3 | Lights nested in a worn sprite follow the limb (9) | The loader does not create them | `S/Items/Components/Wearable.cs:103` | `light-component.md`, "Not done" (also C2) | No helmet light | M | yes |
| A4 | Flicker reads the prepared noise table, which repeats every second at speed 1. Mean change per tick 0.138 | Direct noise at the same coordinates: 0.0054 per tick, about 25 times slower | `LightSource.cs:567`, `S/ProcGen/PerlinNoise.cs:91` | `view/scene.rs:1586` | 89 item lights and 27 limb lights sway instead of flicker | S | yes |
| A5 | `set_color` changes the light at once | The simulation knows the new colour, but lamps of the static scene keep the one they were built with | `S/…/Signal/LightComponent.cs`, `ReceiveSignal` | `view/scene.rs:1340`, `view/items/lights.rs:156` | Alarm and RGB lamps keep their colour | S | yes |
| A6 | Structures may have a `<light>`: a glow sprite tiled over the wall, pulsing. 11 in the data | Not read | `S/Map/Structure.cs:563`, `LightSource.cs:1440` | none in `view/scene.rs` | Weakened ruin walls, ruin decals and cracked ice do not glow | M | yes |
| A7 | A turret's light sits at the barrel position | At the item's centre. Coilgun 21, chaingun and pulse laser 20, railgun, flak and double coilgun 36 units off | `C/Items/Components/LightComponent.cs:78` | `view/turrets.rs:558` | The beam runs beside the barrel | S | yes |
| A8 | The light sprite drawn on the item: only its **alpha** follows the brightness | All four channels, so it dims with the square | `C/…/LightComponent.cs:130`, `L/XNATypes/Color.cs:1739` | `wgsl/world.wgsl:130` | Glow too dark at low voltage: at 0.5, 0.25 instead of 0.5 | S | yes |
| A9 | The light timer stands still while the game is paused | Wall clock | `S/Screens/GameScreen.cs:143` | `view/viewer.rs:2067`, `:2343` | Lights flicker in the pause menu | S | yes |
| A10 | More shadow lights than `visiblelightlimit` (default 100): the least important go. Weight: range × 2 in the player's submarine × 10 with shadows × alpha × 10 for turrets | The setting can be changed and does nothing; per-frame lights are cut at 256 by a similar weight without the submarine factor | `LightManager.cs:304`–`330` | `render/world/renderer.rs` (none), `view/items/lights.rs:273` | Only with very many lights | S | yes |

Equal: range clamp; blink and pulse; colour × brightness as bytes for item lights; brightness once for shadowed lights and
twice for others; cone direction and origin; fire light; explosion flash; repair tool light; halo formula.

## 4. What blocks light and sight

| # | Original | Ours | Reference | Our code | Effect | Size | Confirmed |
|---|---|---|---|---|---|---|---|
| B1 | For each corner two rays are sent, 6 units apart **at their far end** (twice the light's reach) | 6 units apart **at the corner**, so the angle is many times larger | `LightSource.cs:798`, `:982`–`987` | `render/world/light_volume.rs:236` | Shadow edges turned into the light. Range 500, corner at 50: 54 units at the edge of the range instead of 2.7; corner at 100: 24 instead of 2.4 | S | yes |
| B2 | The outer edge of the soft rim keeps its colour and loses only its alpha, so light falls **linearly** over the rim | Falls with the square | `LightSource.cs:1262` with `L/XNATypes/Color.cs:1739` | `wgsl/light.wgsl:135` | Half-way into the rim 0.25 instead of 0.5; edges look hard and dark | S | yes |
| B3 | When a wall section breaks, the wall's bodies and shadow casters are rebuilt without it | Casters and sight segments are fixed when the scene is built | `S/Map/Structure.cs:1540`–`1590` | `render/world/placement.rs:109` | Holes stay dark, nothing is seen through them | M | yes |
| B4 | A broken door casts no shadow | Keeps it (R1 of the submarine audit) | `S/Items/Components/Door.cs:601` | `render/world/mod.rs`, `DoorShadow` | As R1 | S | yes |
| B5 | Docking creates two casters along the tunnel, undocking removes them | Only for locks that exist when the scene is built (D2 of the submarine audit) | `S/Items/Components/DockingPort.cs:727`, `:861` | `view/viewer.rs:193` | As D2 | M | yes |
| B6 | A door's caster has the size of the leaf sprite times `shadowscale` (19 doors: 0.7 of the width, or 0.8 of the height) | The item's rectangle. Vanilla door 24 wide instead of 14 | `C/Items/Components/Door.cs:36`, `:75` | `view/scene.rs`, door shadows | Light stops 5 units early at a door | S | yes |
| B7 | A light reaches casters within its texture range; a cone with its origin at the edge has 1.5 × range, though it shines 2 × range | Everything within 2 × range blocks | `LightSource.cs:587`, `:35` | `render/world/light_volume.rs:101` | The far quarter of a flashlight beam (beyond 1200 of 1600 units) passes through walls in the original | S | yes |
| B8 | Rim width: 25 units measured along the larger axis, so up to 35 on slanted edges; mitre limit also per axis | 25 in every direction | `LightSource.cs:1218`–`1243` | `render/world/light_volume.rs:297` | Slanted shadow edges a little harder | S | yes |
| B9 | When something nearer hides a corner, the hit on the nearer edge is added | The farther hit | `LightSource.cs:1018`–`1048` | `render/world/light_volume.rs:248` | Rare, small corners | S | yes |
| B10 | A segment end may stretch by the hull's **own** limit (doors 35) | By the neighbour's limit | `C/Map/Lights/ConvexHull.cs`, segment merging | `view/scene.rs:130` | Small gaps or overlaps of the hidden area at doors | S | yes |

Equal: one caster per wall body, split at 1024 units; body-less structures, platforms and stairs block nothing; windows of
doors; level walls and characters never cast shadows; a light inside a caster is not blocked by it; shadows across docked
submarines; reaction to moving doors (5 units or an end position). The budget of five recalculations per frame is left out on
purpose (ADR 0016).

## 5. Line of sight

| # | Original | Ours | Reference | Our code | Effect | Size | Confirmed |
|---|---|---|---|---|---|---|---|
| C1 | Obstructed vision: the sight map starts black and `visioncircle.png` is drawn into it toward the cursor. Diving suits set 0.5 or 0.25; two afflictions set 0.5. It fades by 1 per second | The value is stored and never used | `LightManager.cs:722`–`757`, `S/Characters/Character.cs:3833` | `sim/effects/props.rs:293`, nothing in the renderer | At 0.5 the player sees about 100 units behind and at most 1180 ahead, in an oval 1340 high; now everything | M | yes |
| C2 | If the head pokes through a sight segment, the view point falls back to the body | Always the head | `LightManager.cs:788`–`810` | `view/viewer.rs:2414` | Short looks through walls and ceilings | S | yes |
| C3 | The overlay's strength fades in during the round start pan | Always 1 | `C/CameraTransition.cs:185` | `render/world/renderer.rs:2390` | Belongs to the missing camera pan (K1) | S | yes |

Equal: overlay formula, order, contents of hidden areas, four-tap blur, penumbra wedges (20 and 1 units), red tint on
damage, turret view point.

## 6. Light map composition

| # | Original | Ours | Reference | Our code | Effect | Size | Confirmed |
|---|---|---|---|---|---|---|---|
| D1 | The bundled graphics library blends the alpha channel of its non-premultiplied state with One and InverseSourceAlpha, so the highlight map stays opaque | Its alpha is multiplied by source alpha and falls to 0.62–0.75, and the map is added times that alpha | `L/MonoGame.Framework/…/Graphics/BlendState.cs`, static constructor | `render/world/character_pass.rs:711` | Inside a focused item at the pulse's bright end +0.34 instead of +0.25; on a scanline +0.17 instead of +0.11 | S | yes |
| D2 | Breach glow: a square as large as the gap's longer side times 0.5–2; noise from the table at 0.05, 0.01 and 0.001 per second; only the alpha follows the first one | Stretched to the gap's shape, direct noise 0.5 per second for all three, all channels scaled | `LightManager.cs:385`–`412` | `view/glow.rs:35`, `:103`, `:112` | A thin bar turning up to 80° per second instead of a slowly breathing round glow | S | yes |
| D3 | Silhouettes that hide glows skip the focused character and include held items in black | No exception, no held items | `LightManager.cs:473`, `:484` | `view/characters.rs:912` | Glows show through held items; a focused character hides them | S | yes |
| D4 | The focused character is highlighted like an item | Not drawn | `LightManager.cs:566`–`600` | `character-rendering.md`, "Not yet" | No glow on a person one can talk to or treat | M | yes |
| D5 | Halo and breach glow use the current ambient light (depth, flash) | The ambient the scene was built with | `LightManager.cs:380`, `:545` | `view/viewer.rs:2190` | The halo stays during a lightning flash | S | yes |
| D6 | The light map, highlight map and sight map are `lightmapscale` × the screen (default 1) | The setting does nothing | `LightManager.cs:133`–`160` | `render/world/renderer.rs:2138` | None at the default | S | yes |
| D7 | The halo sits at the main limb | At the collider | `S/Characters/Character.cs:1564` | `view/viewer.rs:2178` | A few units while crouching or swimming | S | yes |

Equal: clear with ambient, background lights, hull fill, wall blackout, order of all groups, final `2 × light × scene`, 8-bit
saturation, sprite blending into the transparent targets, surfaces drawn after the light (name tags, barriers, HUD).
The original's hook for components that draw into the light map has no user in vanilla.

## 7. Shaders

| Shader | What it does | Ours | Result |
|---|---|---|---|
| `damageshader` | Hole cut by stencil alpha, edge in stencil colour | `world.wgsl` `fs_wall` | equal |
| `deformshader` | Grid offset per vertex, three colour modes | `character.wgsl` `vs_mesh` | equal to the Windows variant; the other divides by the grid size instead of size − 1 |
| `watershader` | Distortion, tint | `water.wgsl` | E1–E3 |
| `losshader` | Hidden area overlay | `los.wgsl` | equal |
| `postprocess` | Blur, aberration, distortion | `post.wgsl`, `screen.wgsl` | equal, incl. the order distortion → radial → blur |
| `postprocess`, positional distortion | Pull toward a point | none | the original never calls it; nothing to do |
| `grainshader` | Noise over the screen | `post.wgsl` `fs_grain` | E4 |
| `solidcolor` | Silhouettes, blur | `highlight.wgsl`, `character.wgsl` | equal; blend state D1 |
| `thresholdtint` | Tint mask, husk cut-off | `character.wgsl` | tint equal; no husk cut-off (C4 of the parity audit) |
| `wearableclip` | Cuts worn sprites by the outer suit's shape | none | E5 |
| `gradientshader` | Limb figure | `abyssal-ui`, on the CPU | equal formula |
| `blueprintshader` | Status monitor outline | `view/blueprint.rs`, on the CPU | equal formula |
| `monochromeshader` | Greys out DLC covers in the settings | none found | E6 |
| `blurshader` | — | none | the original does not load it |

| # | Original | Ours | Reference | Our code | Effect | Size | Confirmed |
|---|---|---|---|---|---|---|---|
| E1 | The surface band vanishes within one unit once the water is 10 units below the ceiling | Always drawn | `C/Map/Hull.cs:640` | `wgsl/water.wgsl:146` | A distorted strip in full rooms | S | yes |
| E2 | The scene is sampled with wrapping | Clamped | `C/Map/Levels/WaterRenderer.cs`, no sampler set, so the default | `wgsl/water.wgsl:120` | The outer 4 pixels of the screen at zoom 1 | S | yes |
| E3 | The surface sines are evaluated at the wave points (32 units) and joined by lines | Per pixel | `Hull.cs:643`–`653` | `wgsl/water.wgsl:146` | Below one unit | S | yes |
| E4 | Its own hash with the seed as a factor | Another hash | `SH/grainshader.fx` | `wgsl/post.wgsl:40` | Different grain pattern | S | yes |
| E5 | Worn sprites under a suit that clips are cut where the suit is transparent (margin 2 texels, cut-off 2/255) | Drawn whole | `C/Characters/Limb.cs:1333`, `SH/wearableclip.fx` | `character-rendering.md`, "Not yet" | Clothes stick out of suits | M | yes |
| E6 | See table above | Not found in `abyssal-ui` | `C/Settings/SettingsMenu.cs:372` | — | Menu only, not this task | S | partly: only a text search |

Colour space, filtering, alpha: both sides work in plain 8-bit gamma space without sRGB conversion, with linear filtering and
textures that are not premultiplied. The original compresses textures as DXT5 with a simple encoder by default; ours uses BC7
(ADR 0023), which is closer to the source image. Anti-aliasing stays as decided in ADR 0026.

## 8. Numbers

| Case | Original | Ours |
|---|---|---|
| Lamp (range 800, white, alpha 0.5), 200 units away, in the open | 0.346 | 0.346 |
| Same lamp, wall face at 200, 10 units inside the wall | 0.207 | 0.124 |
| Same lamp, corner at 100, 400 away, exactly on the shadow line | 0.368 (94/255) | 0.013 (3/255) |
| Same, 12 units into the lit side | 0.388 (99/255) | 0.167 (43/255) |
| Damage shader, damage 50 %, stencil alpha 0.40 / 0.35 / 0.30 | sprite / stencil colour / hole | same |
| Sight overlay, one of four taps hidden, ambient 4,6,8, background 100, scene 100 | 75.4, 75.6, 75.8 | same |
| Halo centre at ambient 4,6,8 | 0.0764 | 0.0764 |
| Largest water shift in the open at zoom 1, 1080 rows (`waterbump` green 99–159) | 4.4 px | 4.4 px |

## 9. UNVERIFIED items of `world-rendering.md` §12

| Item | Answer from the source |
|---|---|
| 1 Blend state of the sight shadows | Non-premultiplied alpha: the state left by the last HUD batch, whose default is that state (`SpriteBatch.cs:159`). Ours is the same |
| 2 Noise of flicker and breach glow | The prepared table (`perlin-noise.md` §3). Ours was wrong: A4, D2 |
| 3 Water distortion | Follows from the texture, see §8. A screenshot is still useful |
| 4 `WavePos` without a level | Still: only the level code moves it |
| 6 Halo and squared brightness | Right: `Multiply` scales all four channels |
| 7 Build | Windows |
| 5, 8, 9, 10 | Need the running game |

Other spec errors found: §1.2 (alpha factors of the non-premultiplied state), §4.4 (square rim fade, ray offset),
`light-component.md` §9.4 (brightness on all channels), `item-sprites.md` §17.3 and §17.5 (alpha of the highlight map).

## 10. Coverage

Read in full on both sides: `LightManager`, `LightSource`, `ConvexHull`, `GameScreen` drawing, both parts of `LightComponent`,
`WaterRenderer`, all shaders in both variants, `GraphicsQuad`, the colour and blend types; our `light_volume`, `renderer`,
`placement`, `light`, `los`, `water`, `world`, `post`, `screen`, `character`, `highlight` shaders, `glow`, `items/lights`.
Read in part: `Hull`, `Structure`, `Door`, `DockingPort`, `Turret`, `Limb`, `Explosion`, `FireSource`, `LevelObject`, particles.

Not reached: the sub editor's lighting, painted hull colours, conditional and deformable glow sprites of level objects (level
agent), background creature lights (listed in `level-rendering.md` §20), decal and flora drawing, multiplayer only paths,
anything that needs the running original.

## 11. Work order

1. Specs: §1.2, §4.4, §4.5, §8.3 of `world-rendering.md`; `light-component.md` §9.4; `item-sprites.md` §17.
2. Shadow shape: B1, B2, B7, B8, B9. `light_volume.rs`, `light.wgsl`. Unit tests on geometry, a GPU test of the rim.
3. Glow sprites and colours: A1, A4, A5, A8, A9, A7. `scene.rs`, `items/lights.rs`, `world.wgsl`, `turrets.rs`.
4. Casters that change: B3, B4, B5, B6, B10. `placement.rs`, `renderer.rs`, `scene.rs`. A wall with a hole, a broken door.
5. Light map: D1, D2, D3, D5, D7, A10, D6.
6. Sight: C1, C2.
7. Water and grain: E1–E4.
8. Limb lights and their map: A2, D4; then A3, A6, E5.

## 12. State of the fixes

Fixed on 2026-12-22 unless listed as open. "GPU" = `abyssal-render/tests/lighting_gpu.rs`.

| Entry | State | Check |
|---|---|---|
| F1 (below) white lines along the hull | fixed | screenshots, install test `humpback_turrets_and_labels_draw`, unit test of `is_turret_light` |
| A1, A5, A8 glow sprites, colours | fixed, held items too | GPU, screenshots, `a_glowstick_glows_in_the_hand` |
| A2 limb lights and their map | fixed, reversed rows facing left too; open: fade in the fish death animation | GPU, unit tests, screenshot (`fractalguardian`) |
| A3 helmet lights | fixed, components of the simulation | `abyssal-sim/tests/presentation.rs`, screenshot |
| A4, A9 flicker noise, pause | fixed | unit tests |
| A6 structure lights | code only | not looked at in the game |
| A7 turret light at the barrel | fixed | unit test |
| A10 visible light limit | fixed (`view/light_limit.rs`); a light counts as the player's submarine's by its place inside the borders | unit tests |
| B1, B2, B7–B9 shadow shape | fixed | unit tests, GPU |
| B3–B6, B10 casters that change | fixed | unit tests, GPU; a breach and a docking were not looked at in the game |
| C1 obstructed vision | fixed | GPU, unit test, screenshot |
| C2 head through a wall | fixed | unit test of the crossing |
| C3 sight fade at round start | fixed with the opening pan (`view/cinematics.rs`) | unit test, screenshot |
| D1–D3, D5–D7 | fixed | GPU for D1 and D6; D2 not looked at in the game |
| D4 focused character | fixed for plain sprites; bent limbs left out | unit test |
| E1–E4 water, grain | fixed | GPU for E1 |
| E5 clip of worn sprites | fixed | GPU, unit test |
| E6 settings covers | **nothing to grey yet**: without Steam the Extra Content tab lists no DLC (`settings-menu.md` §10); belongs to that list | — |

### F1. White lines where the hull meets the water (user report)

- **Seen:** bright stretches one or two pixels wide along the hull's outline, split into red, green and blue by the
  chromatic aberration.
- **Line itself:** `ExteriorWallsABack.png`, the background sprite of the outer shell, has a white rim (28 % of its edge
  texels are white). At half-transparent texels it shows past the front sprite. The original draws the same texture in the
  same order and with the same blending (`C/Map/Structure.cs:430`–`470`, `C/Screens/GameScreen.cs`, `DrawMap`).
- **Cause:** the light on it. Every turret light was drawn twice: by `view/turrets.rs` along the barrel, and by
  `view/items/lights.rs` without the barrel's rotation, along the turret's own axis. On the Humpback the second cones of the
  coilguns and the searchlight covered the sea and the whole underside at full brightness.
- **Fix:** `ItemPrefab::is_turret_light`, used by the static scene and the per-frame item lights. Brightest pixel in the
  measured columns at the seam: 247 before, 1 after (ambient 4, 6, 8).
- **What remains:** a real beam that crosses the shell still shows the thin rim. By the source the original does too; no
  screenshot of the original with this shell under a beam was available, so this is **UNVERIFIED**.
- Water inside a flooded hull and the ice walls were only looked at briefly; no white seam was found in the flooded room, and
  the level views came out too dark to judge the ice walls.

### Frame rate

Release build, 1920×1080, no frame limit, other builds running, frames per second in the last full second, two runs each:

| View | Before | After |
|---|---|---|
| Rooms, zoom 0.9 | 465, 555 | 621, 595 |
| Whole submarine, zoom 0.35 | 534, 584 | 584, 581 |

No slowdown; the difference is within the noise of the machine.

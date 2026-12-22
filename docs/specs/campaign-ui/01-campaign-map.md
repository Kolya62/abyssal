# Campaign interface, part 1: the map tab (behaviour spec)

Part 1 of the campaign interface spec; index: `docs/specs/campaign-ui/README.md` (shared
terms S1–S7 are defined there). Describes the map tab of the campaign interface: the map
view (background tiles, fog of war, noise, radiation front), its view state (pan, zoom,
clamping), location icons, connections and their icons, mission icons, current and selected
location indicators, the notification bubbles, the hover overlay of a location, the news
ticker, the decorative read-outs, selecting a destination, the location info panel with the
mission list and the Start button, and the map animations. Written in our own words; no code
copied. Constants and formulas are reproduced because the look depends on them.

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Owned elsewhere (linked, not repeated):** map data, discovery and visits, location types and
displayed type, type changes and their messages, gates and locked connections, level data
(difficulty, beacon, hunting grounds, initial depth, size), radiation amount and steps
(`campaign-map.md` §5, §7–§10, §12); which missions are listed, their order, texts, reward and
reputation strings, tick-box rules and the mission limit (`missions.md` §5.1, §9.1); mission
map icon data (`missions.md` §2.7, §9.5); the Start button's click flow (outpost safety
check, no-mission prompt, ending the round: `round-flow.md` §7.6); when the map opens by
itself or is forced (`round-flow.md` §7.5–§7.6); the reputation bar and formatted reputation
(`tab-menu.md` §7.3, §7.5); sub crush depth and wall upgrades (`upgrades.md` §16.3,
`wall-damage.md`); Perlin noise (`perlin-noise.md`); tooltips (`gui-layout.md` §7).

## Sources

- `C/Screens/CampaignUI.cs` (map tab container, notification strip, location info panel,
  mission list, Start button, max-missions state, tab refresh)
- `C/Map/Map/Map.cs` (map drawing, tiles and fog of war, view update, zoom and pan, hover
  detection and overlay, selection clicks, connections and their icons, mission icons,
  notification bubbles, news ticker, decorative read-outs, map animations, crush depth
  warnings)
- `C/Map/Map/Radiation.cs` (radiation front drawing and tooltip)
- `S/Map/Map/Map.cs` (selection by index or location, end locations, discovery calls)
- `S/Map/Map/MapGenerationParams.cs` (drawing parameters and sprites, defaults)
- `S/Map/Map/Location.cs` (icon colour override, critical radiation, displayed type,
  insufficient population flag, sub tiers for sale), `S/Map/Map/LocationType.cs` (sprites,
  radiation sprite, off-screen indicator flag, portraits)
- `S/GameSession/GameModes/CampaignMode.cs` (displayed location, elapsed world steps,
  selectable mission count)
- `C/Map/SubmarineInfo.cs` (crush depth of the current or pending sub),
  `S/Map/SubmarineInfo.cs` (crush depth from structure elements)
- `S/Events/EventPrefab.cs` (unlock-path event: tooltip key, reputation, faction)
- `S/GameSession/Data/Reputation.cs` (formatted reputation text)
- `S/DebugConsole.cs` (`togglecampaignteleport`, only for §6.4)
- Install (read only): `Content/Map/MapGenerationParameters.xml`, `Content/Map/MapAtlas.png`,
  `Content/Map/MapPieces/MapPieces.png`, `Content/Map/radiationborder.png`,
  `Content/UI/noise.png`, `Content/UI/style.xml`, `Content/Map/locationTypes.xml`,
  `Content/Texts/English/EnglishVanilla.xml`, `EnglishVanillaFactions.xml`,
  `EnglishDLCCompanionUpdateFinal.xml`

## 1. Terms

- **P** = the map parameters (`MapGenerationParameters`). Attributes and children used here,
  with code defaults and vanilla values:

  | Name | Default | Vanilla |
  |---|---|---|
  | `MinZoom`, `MaxZoom` | 0.75, 1.5 | 1.0, 1.4 |
  | `MapTileScale` | 1.0 | (default) |
  | `MapTileColor` | 255,255,255,255 | 150,150,150,255 |
  | `LocationIconSize` | 15 | 50 |
  | `LocationConnectionWidth` | 5 | 6 |
  | `IndicatorColor` | 220,220,100,255 | 128,206,175,255 |
  | `ConnectionColor` | 150,150,150,255 | 128,206,175,150 |
  | `HighlightedConnectionColor` | 150,150,150,255 | 193,232,217,200 |
  | `UnvisitedConnectionColor` | 150,150,150,255 | 200,200,200,100 |
  | `ShowLocations` | true | (default) |
  | `<ConnectionSprite>`, `<PassedConnectionSprite>` | none | 45 × 16 atlas cells |
  | `<MapTile biome="…">` (several per biome) | none | 3 × 512² per biome |
  | `<FogOfWarSprite>` | none | 512² |
  | `<CurrentLocationIndicator>` (alias `<LocationIndicator>`) | none | 128² |
  | `<SelectedLocationIndicator>` | none | 186 × 205 |
  | `<MissionIcon>`, `<TypeChangeIcon>` | none | 30² |
  | `<DecorativeGraphSprite>` (sprite sheet) | none | 4 × 5 frames of 256 × 128, 3 empty |

  `<ZoneIndicator>` and unknown children are ignored by the client. Element names are matched
  case-insensitively.
- **Map tab container** C = the container of the map tab (index S1). At 1920 × 1080 (GUI
  scale 1): tab frame 1728 × 972 at (96, 54); C = 1678 × 916 at (121, 82).
- **Map area** R = the rectangle of the map's custom component (fills C).
- **Displayed location** D = `campaign-map.md`'s displayed location: in a connection level
  whose available transition is "next-empty", the level's end location; else the loaded
  level's start location; else the current location.
- **View offset** O = draw offset + offset noise (§3.2). **Zoom** z (includes the GUI
  scale). **Screen position** of a map point m: `screen(m) = centre(R) + (m + O) × z`.
- **Selected location** / **selected connection**: the map's destination selection
  (`campaign-map.md` §10.2). **Highlighted location** H: the location under the cursor (§6.1).

## 2. Layout of the map tab

Children of C, in order:

1. **Map frame**: frame 1 × 1 of C, `TopLeft`, colour black × 0.9 (default frame sprite).
   - **Map area** R: custom component 1 × 1 of the map frame; its draw is §5, its update §3–§6.
   - **News strip**: frame of absolute size (R width, trunc(40 g)), anchored `BottomCenter`
     of R, style `ChatBox`.
     - **Ticker**: custom component 0.98 × 1 of the strip, centred, clips its children
       (hide elements outside frame), draw = §8.
     - **Header**: image 0.1 × 1 of the strip, `CenterLeft`, style `GUISlopedHeaderRight`;
       in it a text block 1 × 1 with left-aligned text `breakingnews`, `LargeFont`. The header's min
       width = trunc(1.3 × the text's width).
   - **Inner glow**: frame 1 × 1 of the map frame, style `InnerGlow`, colour black × 0.9, not
     focusable (drawn over the map, under the panel).
2. **Location info panel**: frame 0.35 × 0.75 of C, anchored `CenterRight`, absolute offset
   (trunc(10 g), 0) (mirrored by the right anchor, `gui-layout.md` §2), colour black × 0.8
   (default frame sprite), initially hidden (§7). 1920 × 1080: 587 × 687.

Plugin "campaign interface created" hooks run after the panel (none in vanilla). If a
destination is already selected when the interface is created (loaded state, rebuilt UI),
the panel is filled for it (§7) at once. The map tab is then selected.

### 2.1 What stays of the HUD

While the campaign interface is shown (any tab, or the forced map):

- Hidden: the crew list and the three buttons at the top left (crew list, commands, tab menu),
  the end-round button.
- **Above the map**: the chat box with its toggle button (bottom left), the report buttons
  beside it, the objective list, message boxes and conversations.
- Opening the interface remembers whether the chat box is open and closes it (its toggle button
  stays); closing the interface sets the chat box back to what was remembered, whatever was done
  with it in between. A click on the button opens it over the map; writing works.
- The single-player map pauses the game (`round-flow.md` §7.1); the chat box and the report buttons
  are updated anyway. The chat **keys** are not (they belong to the crew HUD's own update): the
  chat is opened with the mouse there.

## 3. View state, input and update

### 3.1 State

- Draw offset (a map-space vector): at map initialisation := −(current location position)
  (or zero without a current location). Not saved.
- Zoom z: initial **3.0**; target zoom T: initial 0. Not saved; they keep their values while
  the session lives (the map object is per session).
- Current-location indicator position I: snaps to the current location's position when the
  location changes from none; otherwise animated (§3.4).
- HUD visibility h ∈ [0, 1], connection highlight state k ∈ [0, 1], hover timer, the
  hovered overlay, the queued animations (§9), the notification bubble hover flag (set while
  drawing, read by the next update).

### 3.2 Offset noise and clamping (every draw)

- **Clamp quirk** (reproduce): with view size V = (R.w / z, R.h / z) and edge buffer
  E = 0.05 × R.w (**both** components from the width), A = (−W − E + V.x/2, −Hm − E + V.y/2)
  and B = (E − V.x/2, E − V.y/2) (W, Hm = map width and height), the draw offset's x is
  clamped to [A.x, **A.y**] and its y to [**B.x**, B.y] (the original mixes the components).
  Clamping uses the XNA rule "above max → max, else below min → min" so an inverted range
  yields max.
- Offset noise N = (perlin(t·0.1 mod 255, t·0.1 mod 255, 0) − 0.5, perlin(t·0.2 mod 255,
  t·0.2 mod 255, 0.5) − 0.5) × 10, t = total game time in seconds (`perlin-noise.md`
  3-D variant). O = draw offset + N.

### 3.3 Update (map tab visible; runs from the map area's update, i.e. only while drawn)

Order:

1. Campaign interface part: if the panel's location equals D, clear the destination
   (select none). Then the map update below. Then the mission tick boxes' enabled state
   (§7.4).
2. News ticker update (§8).
3. If D is not discovered: clear fog around it (§4.2), discover it (`campaign-map.md` §8),
   and if its x is greater than the furthest discovered location's x it becomes the furthest.
4. Current-location indicator target: in a connection level with both ends:
   s = the start location's position if D is the level's start location else the end
   location's, sign = +1 if D is the start else −1, d = end − start; target = s +
   normalize(d) × min(100, 0.2 × |d|) × sign. Otherwise target = D's position + (0, 35).
   I := lerp(I, target, Δt) (frame time as the factor, not clamped).
5. Radiation map update (§5.3).
6. Mission icons: each connection's moving icons advance (§5.6); icons are removed whose
   mission is completed, failed or no longer among the connection's available missions,
   unless they still animate (animated icon whose animation is not done).
7. **Animations**: if any are queued: h := max(h − Δt, 0); step the first (§9); drop it
   when finished; **stop here** (no hover, no input while animating).
8. h := min(h + Δt, 0.75 + 0.25 sin(3 t)).
9. Hover overlay placement and hover detection (§6.1–§6.2).
10. k := min(k + Δt, 1) while a connection is selected, else 0.
11. **Keyboard pan** (no text box has focus): bindings Left, Right, Up, Down
    (`key-bindings.md`) held → move = (+x for Left, −x for Right, +y for Up, −y for Down);
    draw offset += move × 1000 / z × Δt.
12. **Zoom**: T := clamp(T, `MinZoom`, `MaxZoom`); z := lerp(z, T × GUI scale, 0.1) (per
    update, frame-rate dependent). The first open therefore zooms out from 3.0 to
    `MinZoom` × GUI scale.
13. If the mouse is on the map area (`gui-layout.md` §6):
    - **Selection click** (§6.3);
    - **wheel**: T += wheel delta / 500 (120 per notch → +0.24);
    - **drag pan**: middle button held, or primary button held while no location is
      highlighted → draw offset += mouse movement / z;
    - **debug teleport** (only after the console command `togglecampaignteleport`):
      double click on a highlighted location teleports (Alt held: load that level at once
      and hide the interface); a primary click on empty map clears the destination. §3.5.
14. Plugin map-update hooks (none in vanilla).

### 3.4 Pausing

While the map tab is shown the single-player game is paused (index S1), so the world does
not advance, but this update and the animations run on frame time.

### 3.5 Debug teleport

The command toggles it for the session and says so; without a campaign it is an error. It works for
every highlighted location, connected or not. A connection between the current location and the
target becomes passed. Then:

- **With Alt, and the location has an outpost**: the round ends with the transition *teleport*
  (`campaign-map.md` §10.3) into that location's level, which needs a leaving submarine; the summary
  names the target; the target is reached without a selected connection.
- **Else** (with Alt a warning says that there is no outpost to load): the running level goes on, but
  the party is at the target: current location (set-location rule), visited, its stores created; the
  level's start location is the target and it has no end location any more; destination cleared; one
  world step (`campaign-map.md` §10.4, radiation included); passed levels +1.

---

## 4. Tiles and fog of war

### 4.1 Tile grid (built at map initialisation)

- Tile size S = (size of the first tile sprite of the first biome entry) × `MapTileScale`.
  Grid: nx = ceil(W / S.x), ny = ceil(Hm / S.y). Vanilla: 512 → nx = ceil(8000/512) = 16,
  ny = ceil(800/512) = 2.
- Tile (x, y) sprite: the biome at map x = x × S.x (`campaign-map.md` §3.2); its tile list
  = the `<MapTile>` sprites with that biome, else the first biome entry's list (console
  error once per missing biome: "Could not find campaign map sprites for the biome …");
  sprite = list[x mod list length]. (So within a biome the sprites cycle by column; both
  rows of a column use the same sprite.)
- "First biome entry": the original takes the first entry of an unordered dictionary
  (UNVERIFIED U3); Abyssal uses the biome of the first `<MapTile>` element in file order.
  Vanilla has tiles for every biome, so this only matters for mods.

### 4.2 Discovered tiles

A boolean per tile, not saved; rebuilt every session: at map initialisation the start
location's tiles are cleared (with neighbours); then for every visited location. **Clearing around
location L** (with neighbours by default): x from max(floor(L.x / S.x − 0.25), 0) to
min(floor(L.x / S.x + 0.25), nx − 1), y likewise with ny; mark those tiles discovered; then
for every connection of L, clear around the other end **without** neighbours. Triggered by:
map initialisation (start location), the **first visit** of a location (`campaign-map.md` §8,
remote visits included), a location change to a visited location, the update of §3.3 step 3,
clearing the location history (all tiles reset, then the start location cleared). Being
**discovered** alone (missions, events) clears nothing. Loading a save clears the history and
then runs the visit rule for every saved visited location, so their fog is cleared again. The
cleared tiles are therefore always those around the start location, around every visited
location, and around displayed locations §3.3 step 3 discovered in this session.

**In fog** (location L): false in debug draw; else tile (floor(L.x / S.x), floor(L.y / S.y))
— each index clamped to [0, total tile **count**] (quirk: the bound is the array's element
count, not the axis length; harmless for locations inside the map) — is not discovered.

## 5. Drawing (map area draw, every frame)

Reset per frame: the tooltip slot (§5.11), the bubble-hover flag, the plugin blocking flag.
The resolution check: if the window size differs from the size at overlay creation, the
whole overlay is rebuilt (index S1) before drawing.

All map drawing is clipped to R ∩ the current scissor rectangle. Order:

1. Clamp and noise (§3.2).
2. Tiles and fog (§5.1).
3. Noise overlay (§5.2).
4. Plugin before-draw hooks.
5. Radiation front (§5.3).
6. If `ShowLocations`: connections (§5.4–§5.6) for every connection unless **both** ends are
   undiscovered and in fog; then locations (§5.7–§5.8); then off-screen indicators (§5.9).
7. Decorative read-outs (§5.10).
8. Tooltip (§5.11), or else the radiation tooltip.
9. Plugin after-draw hooks.

### 5.1 Tiles and fog

top-left T0 = centre(R) + O − R.position (a quirk: mixes screen and map units; only used for
the range); x from floor(−T0.x / S.x) − 1 to ceil((−T0.x + R.w) / S.x), y likewise with
R.h. For each (x, y): tile indices tx = |x| mod nx, ty = |y| mod ny; position
p = centre(R) + (O + (x, y) × S) × z; draw the tile sprite at p, origin (0, 0), scale
`MapTileScale` × z, colour `MapTileColor`. Unless debug draw: if the tile (tx, ty) is not
discovered **or** (x, y) is outside the grid: draw `FogOfWarSprite` at p (origin 0, scale
`MapTileScale` × z, colour white × c) and the noise texture tiled over (p, S × z) with a
random start offset (unsynced, within the texture size), colour white × c × 0.2, texture
scale s, where c = perlin(t·0.01, t·0.005, t·0.002) (camera noise strength) and
s = 5 × perlin(t·0.05, t·0.02, 0).

The map beyond its edges therefore repeats the tiles (mirrored index by |x|) under fog.

### 5.2 Noise overlay

Strength q = 1 + M(trunc(t × 0.1 − 1), trunc(t × 0.1 − 1)), M = the cached noise map of
`perlin-noise.md` §3. Its lookup folds both coordinates modulo 1, so whole numbers always read
the same cell: q = 1 + M(0, 0), a constant (quirk; the original intends a flicker). Three tiled draws of the noise texture (`Content/UI/noise.png`), each
with a random start offset (unsynced):

1. over R, colour white × q × 0.05, texture scale 1 + M(trunc(t − 1), trunc(t − 1)) (= q, constant);
2. over R, colour (20, 20, 20, 25), texture scale 2 × the same;
3. over the **whole screen**, colour white × q × 0.05, texture scale s of §5.1 (clipped to R
   by the scissor anyway).

All of this covers discovered tiles as well; fog only adds its own sprite and a fourth layer
of noise (§5.1). Colours are straight, not premultiplied (the bundled sprite batch defaults to
non-premultiplied blending, and colour × factor scales the alpha only). The factors apply one
after the other and the alpha stops at 255 in between: white × q (q > 1) stays white, and
× 0.05 gives alpha 12, not 19. Confirmed with two screenshots of the original (2026-12-22):
without the tile art the noise has mean 12.4 and deviation 5.1–5.2 of 255; these rules give
12.2 and 5.1.
The start offsets are new
in **every drawn frame**, not every update: on a fast screen the eye averages many patterns,
so an implementation that rebuilds its GUI 60 times a second and draws more often must pick
them while drawing, or the static looks coarser than in the original.

### 5.3 Radiation front (only when radiation is enabled, `campaign-map.md` §12)

- Every map update: sprite index := (index + `borderanimationspeed` × Δt) mod (frames + 1)
  (shared by all maps; frames = the `RadiationAnimSpriteSheet` style's frame count, vanilla
  8 × 2 = 16); while the last step's increase is still being shown, the shown increase
  shrinks by (last increase / `animationspeed`) × Δt.
- Draw: o = draw offset × z (no noise); half = (R.w/2, R.h/2) × z; top-left
  TL = (centre(R).x + o.x − half.x, centre(R).y + o.y − half.y); bottom = centre(R).y + Hm × z;
  size = ((amount − shown increase) × z + half.x, bottom − TL.y). If size.x < 0 nothing.
  The `Radiation` style sprite (vanilla the noise texture) tiled over (TL, size) with colour
  `radiationareacolor`, texture scale z. Then along the right edge x = TL.x + size.x, for
  y from 0 to size.y in steps of (frame height / 2) × z: frame (even step: floor(index),
  odd step: floor(frames + 1 − index); counting steps from 1; a frame index outside the sheet
  is clamped to its first/last frame, the sprite-sheet draw rule) of the border sheet, origin
  (0.5 × frame width, 0), colour `radiationbordertint`, scale z.
- Hover: when the mouse is inside R and left of the right edge: level =
  min(4, trunc((edge − mouse x) / (`radiationdamagemultipliedperpixeldistance` × z)) + 1);
  drawn last as a tooltip at mouse + 18 g: `RadiationTooltip` with `[jovianmultiplier]` =
  level, only when no other tooltip was set and no location is highlighted.

### 5.4 Connections

For each drawn connection:

- Colour: `ConnectionColor` if passed, else `UnvisitedConnectionColor` (debug draw: a
  gradient green → orange → red by the inverse lerp of its length between the small/large
  level connection lengths). Width w = trunc(`LocationConnectionWidth` × z).
- The connection whose level data is the **loaded level**: colour
  `HighlightedConnectionColor`, w := trunc(w × 1.5).
- Then, if the selected location is not D and the connection joins D and the selected
  location: highlighted colour, w × 2; **else** if H is not D and the connection joins D and
  H: highlighted colour, w × 2.
- **Segments**: the connection's crack segments (`campaign-map.md` §4.15; the geometry is the
  jagged line of `level-generation.md` §8.3 without bounds). If there are more
  than 2, the first and last are skipped. For segment i: start/end on screen; the first
  start and the last end are remembered as the connection's screen ends. A segment with both
  ends outside R is skipped. If exactly one end is outside, the segment is clipped: the first
  intersection found with R's edges, tested in the order bottom edge, top edge, left edge,
  right edge (the helper takes the rectangle in the y-up convention, hence the original passes
  R with its y moved to the bottom), replaces the outside end (the start if the start is
  outside, else the end).
- Alpha a = 1; if neither end is visited: if the first end is undiscovered and in fog,
  a = i / segment count; else if the second end is, a = 1 − i / count.
- Sprite: `PassedConnectionSprite` if passed, else `ConnectionSprite`; none (no texture) →
  segment skipped.
- **Selection sweep**: on the selected connection, with u = (i − first) / (last − first − 1)
  (from D's end: reversed when D is the connection's second location), segments with
  u > k are drawn at half width in the un-highlighted colour (passed/unvisited). So the
  highlight sweeps from D to the destination in 1 s.
- Draw: the sprite at the segment start, origin (0, sprite height / 2), rotation =
  angle(end − start), scale ((length − z) / source width, segment width / source height),
  colour × a, layer depth 0.01.

### 5.5 Connection icons

Only when the connection had at least one segment considered (screen ends known). Count n =
beacon + hunting grounds + locked + crush-depth warning (each 0/1).

- **Crush depth warning**: sub crush depth K (metres) = §6.4 for the current or pending sub
  (index S6). Spawn depth (display units) = level initial depth + level height × max(start
  y, end y) of its generation parameters (fractions from the top, `level-generation.md`).
  If spawn depth × 0.01 > K → style `CrushDepthWarningHighIcon`, key `crushdepthwarninghigh`;
  else if (spawn depth + level height) × 0.01 > K → `CrushDepthWarningLowIcon`,
  `crushdepthwarninglow`.
- Icons are placed along the connection centre: base = midpoint of the screen ends,
  step = normalize(end − start) × size; icon j (0-based in draw order) at
  base − step × (n − 1)/2 + step × j. Draw order: beacon, locked, hunting grounds, crush
  warning.
- Each icon: the style's default sprite, colour (hover colour if hovered, else colour) ×
  0.7, scale = size / sprite width; hovered = the squared distance to the mouse < size² and
  it is the preferred tooltip (§5.11); then it sets a **blocking** tooltip over its square.
  - Beacon (size trunc(28 z)): active if the level data's beacon is active, or this is the
    loaded level and the loaded level's beacon check passes → `BeaconStationActive` /
    `BeaconStationInactive`, tooltip `BeaconStationActiveTooltip` /
    `BeaconStationInactiveTooltip` (rich text).
  - Locked (28 z): style `LockedLocationConnection`. Gate location = the end marked as gate
    between biomes (else the second end); unlock event = the path-unlock event of the gate's
    biome and faction (`events.md`). With an event: reputation r = the current location's
    reputation, or the event's faction's when it names one; if r exists: tooltip = the
    event's tooltip key (default `lockedpathtooltip`; vanilla uses
    `lockedpathtooltipcoalitionreputation` / `…separatistreputation`) with
    `[requiredreputation]` = the formatted required reputation (coloured; normalised by r's
    range) and `[currentreputation]` = r's formatted value (coloured). If r does not exist
    no icon is drawn (but n counted it). Without an event: tooltip `LockedPathTooltip`.
  - Hunting grounds (28 z): `HuntingGrounds`, tooltip `HuntingGroundsTooltip`.
  - Crush warning (trunc(32 z)): its style; tooltip = its key with `[initialdepth]` =
    trunc(initial depth × 0.01) and `[submarinecrushdepth]` = trunc(K), each wrapped in
    `gui.orange` colour tags.

### 5.6 Mission icons on connections

- Every drawn connection (with screen ends) creates an icon record for each available
  mission that shows on the map (`showonmap`, or any in debug draw) and has none yet:
  position u = 0 if the mission has a time limit (`TimeLimitWorldSteps` > −1, derived: the
  attribute default is −1) else 0.5. Records persist with the connection (not saved).
- Moving icons (time limit > 0): target u* = min((world steps since unlocked + whole world
  steps elapsed this round) / time limit, 1); each update u := min(u + 0.1 Δt, u*).
- **Ended missions**: an icon goes when its mission is completed, failed or no longer available
  at either end **and** it does not move (no time limit > 0) or has reached u*. So the icon of a
  mission whose time ran out during the world steps still travels to the end of its connection
  the next time the map is shown, and vanishes there; u* of an ended mission uses the world
  steps it had when it left the lists. Icons of other missions vanish at once. Only icons that
  were drawn before exist (a mission that came and went between two openings has none).
- Position: from the connection's first screen end to its second; reversed when the
  mission's second location is the connection's **first** location; p = start + (end −
  start) × lerp(0.15, 0.85, u). If n > 0 (§5.5): p += unit normal (−dy, dx) × 15 ×
  sqrt(1 − |0.5 − u| × 2) × z.
- Sprite = the mission's `MapIcon` else `MissionIcon`; colour = its map icon colour; a
  submarine-encounter mission with a faction and a white icon colour uses the faction's icon
  colour.
- Hover (no location highlighted, the mission has a name or debug draw, mouse within
  icon width × `MapIconScale` × z of p): tooltip (non-blocking, 30 × 30 at p) = the name;
  plus a line `missiontooltip.destination` with `[location]` = the mission's final
  destination name, if any; plus, if the mission shows its arrival time and has a number of
  world steps until arrival: w = max(that − whole world steps elapsed this round, 0); w > 0
  → `missionmapicon.arrivingin` with `[time]` = `timeonmission.valuesingular` (w = 1) or
  `timeonmission.valueplural`, `[worldsteps]` = w; else `missionmapicon.arrivingin0`. The
  icon colour is lightened halfway to white while hovered.
- Draw: the sprite at p, rotation angle(direction) + π/2, scale `MapIconScale` × z. If the
  mission's icon does not rotate (`RotateMapIcon` false): the UI `Arrow` sprite at
  p + dir × icon width × `MapIconScale` × 0.5 × z, same colour, rotation angle(dir) + π/2,
  scale (0.5, 0.5) × z.
- Pulsating icons (`PulsateMapIcon`): additionally an off-screen indicator (§5.9) for the
  mission's first location, colour = its map icon colour, generic scale; (the computed pulse
  scale is not used for drawing — quirk, reproduce by drawing nothing extra).

### 5.7 Location icons

For each location in list order, skipping those undiscovered and in fog, and every end
location except the first (unless debug draw):

- Sprite = the type's radiation sprite when the location is critically radiated (falls back
  to the normal sprite), else the type's sprite. Icon position p = screen(location).
- Culling: the sprite's source rectangle placed with its top-left at (p.x − w/2, p.y − w/2)
  (w used for both axes, quirk) must intersect R.
- Colour: the location's icon colour override, else the type's sprite colour; unvisited →
  white; not connected to D → × 0.5.
- Scale factor f: 1.2 if it is D, else 1; × 1.2 if it is H; × 2 for end locations.
- **News pulse**: if a news ticker item related to this location is currently visible
  (§8): pulse = max(sin(2t) + 0.5, 1), cl = (pulse − 1) × 4; colour := lerp(colour,
  `gui.Yellow`, cl); f × pulse.
- Draw the sprite at p, colour, scale `LocationIconSize` / sprite width × f × z.
- **Faction icon** (location with a faction): the faction's small icon (else icon) at p +
  (−20, 20) × z, colour lerp(icon colour, yellow, cl), scale `LocationIconSize` / its width ×
  0.7 f × z.
- **D**: if a location is selected: the UI `Arrow` at screen(I) + dir × `LocationIconSize`
  × 0.6 × z, dir = normalize(selected position − I), colour `IndicatorColor`, its own
  origin, rotation angle(dir) + π/2, scale (0.5, 1) × z. Then `CurrentLocationIndicator` at
  screen(I), `IndicatorColor`, its origin, scale `LocationIconSize` / its width × 0.8 × z.
- **Selected location**: `SelectedLocationIndicator` at p, `IndicatorColor`, its origin,
  scale `LocationIconSize` / its width × 1.7 × z.
- Notification bubble (§5.8); plugin per-location hooks; debug texts (debug draw only).

### 5.8 Notification bubble (above a location)

- Type change shown: the location's time since the last type change < 3, a last change
  message exists, and `TypeChangeIcon` exists.
- Missions shown (only for locations other than the **current** location, and
  `MissionIcon` exists): M = the current location's available visible missions involving
  this location, when the current location is D, plus this location's available visible
  missions that take place in it (first location = second); distinct; shown if any.
- Neither → nothing. Bubble style `MapIconBubbleTwoIcons` (both) or
  `MapIconBubbleSingleIcon`; bubble scale b = 0.6 z; bubble size = its default sprite size ×
  b (fallback 100 × 50 × b without the style); top-left = p − (0, `LocationIconSize` × 0.5 ×
  z) − size/2. Icon height = size.y / 2. One icon at (0.5, 0.4) of the bubble; two at (0.25,
  0.4) and (0.75, 0.4). Mouse inside the bubble rectangle → bubble-hover flag (blocks
  location hover next update).
- Bubble drawn with the style colour. Type-change icon (first slot): colour lerp(`gui.Red`,
  `gui.Yellow`, pulse − 1); hovered (mouse within icon height / 2, no plugin block, and no
  tooltip or preferred) → colour halfway to white, non-blocking tooltip = the last change
  message (rich). Mission icon (second slot, or the only one): colour = the accent colour of
  the first non-vanilla mission's package, else `IndicatorColor`; hovered (preferred) →
  halfway to white, **blocking** tooltip: `mission` in `TextColorBright` colour tags,
  then one line per mission "- " + name with package line (newlines replaced by spaces).
  Icons scaled to icon height / source height.

### 5.9 Off-screen indicators

After all location icons, for each location not (undiscovered and in fog):

- Type with `ShowOffScreenIndicator`: indicator with the type's sprite, colour = icon colour
  override or type colour, scale 42 / sprite source width.
- Else the first visible, menu-shown mission of the location that takes place in it:
  generic `MissionIcon`, colour = the package accent colour for non-vanilla missions else
  `IndicatorColor`, scale 18 / `MissionIcon` source width.

Indicator (needs `MissionIcon` to exist even when drawing the type sprite): right bound =
R.right − trunc(40 g), or the left edge of the location info panel when it is visible; left
bound = R.x + trunc(40 g). Only if p.x is beyond a bound: icon at (bound ∓ trunc(60 g), p.y)
(inside), scale × z; and the UI `Arrow` at icon position ± (icon width × scale × z, 0)
pointing outwards (rotation π/2 right, 3π/2 left), scale 0.5.

### 5.10 Decorative read-outs

- Graph: `DecorativeGraphSprite` frame trunc(5 t) mod frame count (vanilla 20 − 3 = 17) at
  (R.x, R.bottom − (frame height + 30) × GUI scale), white, scale GUI scale, flipped
  vertically.
- Colour dc = `IndicatorColor` × h.
- At (R.right − trunc(170 g), R.y + trunc(5 g)), `SmallFont`, dc: the flux label followed
  by a space and (c + random(−0.02, 0.02)) × 500 as a float in the shortest round-trip form
  (c of §5.1; unsynced random each frame). At (R.x + trunc(5 g), R.y + trunc(5 g)): the
  latitude label, a space, −(draw offset y)/100, three spaces, the longitude label, a space,
  −(draw offset x)/100 (floats, same form). The labels are fixed English words in the
  original (index decision 1).
- Scroll bar: size (trunc(300 g), trunc(10 g)) centred at (centre(R).x, R.y + trunc(10 g));
  filled black × 0.8, outline dc; marker filled dc at x = left + (1 − inverse-lerp(A.x, B.x,
  draw offset x)) × width (A, B of §3.2), size (trunc(5 g), bar height).

### 5.11 Tooltips

One tooltip slot per frame: (target rectangle, rich text, blocking flag). "Preferred" at q =
the slot is empty or q is closer to the mouse than the current slot's target centre. Drawn
after the read-outs with the standard tooltip (`gui-layout.md` §7); otherwise the radiation
tooltip (§5.3) when no location is highlighted.

## 6. Hover, the location overlay and selection

### 6.1 Highlighted location (update, §3.3 step 9)

1. If the hover overlay exists and the hovered location H is shown in it long enough
   (timer > 0.5 s): place the overlay (§6.2).
2. If H exists, the overlay joins the GUI update list (on top).
3. Keep-alive: if an overlay exists for location Lo: rectangle = the overlay's rectangle ∪ a
   square of `LocationIconSize` px (not zoomed) centred on screen(Lo); kept if the mouse is
   on the overlay or inside that union; but not kept when the mouse is not on the overlay and
   H ≠ Lo. Not kept → H := none.
4. If no GUI element (or only the map area) is under the mouse and the bubble-hover flag is
   off: for each location (skipping those in fog unless connected to D; skipping positions
   outside R): sprite as §5.7, factor 1.2 for D; radius = sprite width × (`LocationIconSize`
   / sprite width × factor) × z / 2 × 1.1; the nearest location within its radius becomes H
   and the hover timer += Δt (once per update for the nearest found so far; quirk: each
   closer candidate adds Δt again).
5. No location found and no overlay → timer := 0, H := none.
6. Bubble hovered or plugin block, while the overlay is not visible → timer 0, H none.
7. H none → remove the overlay.

### 6.2 Hover overlay

Created when H's overlay should be visible and the overlay is missing or shows another
location. A frame of trunc(350 g) square, style `GUIToolTip`, colour × 0.8, on the canvas;
content: vertical layout group 0.9 × 0.95, centred, stretch, relative spacing 0.02 (resized
with the frame to (frame − (trunc(35 g), trunc(25 g)))):

1. Name, `LargeFont`, no padding.
2. If the location's type has a name: the displayed type's name, `SubHeadingFont`.
3. If below the insufficient-population threshold and type changes are not blocked:
   `location.insufficientpopulation`, `gui.Orange`, wrapping.
4. Spacer trunc(10 g).
5. Description (the displayed type's description, or the override description key of the
   displayed type), with the displayed type's sprite as icon (below).
6. Sub tiers (when the location can have subs for sale, `03` §8.2): highest tier for all
   classes t0; for each class (except undefined) whose own highest tier > t0, an override.
   t0 > 0 → `advancedsub.all` with `[tiernumber]` = t0; each override →
   `advancedsub.<class>` (`attack`, `scout`, `transport`) with its tier; icon style
   `LocationOverlaySubmarineIcon`.
7. Spacer trunc(10 g).
8. With a faction: `reputationgainnotification` with `[value]` = empty and
   `[reputationname]` = the faction name in its icon colour; spacer trunc(10 g); a
   horizontal layout group (content width, trunc(25 g)), stretch, relative spacing 0.05:
   the reputation bar (0.6 wide, `tab-menu.md` §7.5, of the location's reputation) and the
   formatted reputation text (0.4, `CenterRight`); the faction icon 0.25 × 0.5 of the
   overlay, anchored `BottomRight`, relative offset 0.05, fitted, icon colour × 0.5, not
   focusable; spacer trunc(20 g).
9. Plugin overlay hooks.

Text-with-icon rows: text block 0.9 wide, `SmallFont`, wrapping; with an icon: icon size
`SmallFont` line height × 1.5, left padding := icon size + 5, a fixed-size square image
`CenterLeft` in the text block.

Size: width = max(the frame width, trunc(450 g), max over content children of (text width +
horizontal paddings for text blocks, else min width)); height = Σ child heights (excluding
layout-ignoring children); frame size = (width, height) / content relative size (0.9, 0.95).

**Placement** (each update while visible): offset o = (trunc(25 g), trunc(25 g)); y negated
for bottom pivots, x negated for right pivots; screen offset = screen(H) + o. If the
overlay's bottom is below R.bottom: pivot := `CenterLeft` if its height > its screen offset
y, else `BottomLeft`. If its right is beyond R.right: pivot := `TopRight` if it was
`TopLeft`, else `CenterRight` if height > offset y, else `BottomRight`. The pivot persists
for the overlay's life (it never returns to `TopLeft` while open).

### 6.3 Selecting a destination (click)

Only while the mouse is on the map area, for each connection joining D and H (H ≠ D): on a
primary click with H ≠ the selected location: locked connection → a plain message box with
an empty header and `LockedPathTooltip`; otherwise k := 0, selected connection := it,
selected location := H, then the "location selected" action (fills the panel, §7). Clicking
a non-adjacent location, D itself, or empty map does nothing. No sound.

**Clearing**: the panel's update clears the selection when the selected location is D
(§3.3 step 1). Selection by index −1 clears both and empties the panel (hidden).

**Selecting by index** (other systems, e.g. the forced map clearing it, auto-selection at a
transition): selected location := the location; connection := the one joining D and it,
else the one joining the current location and it (if the selected location **is** D: the one
joining the current location and it). A locked result is a console error (and analytics)
but stays selected. The action runs only when the selected location changed.

### 6.4 Crush depth of the current or pending sub

K starts at 3500 m. If the sub is the main sub's record: K = the main sub's real-world crush
depth (minimum over its non-indestructible walls with bodies). Otherwise (pending sub or
another record), cached per sub until the map tab is selected again: if its submarine
element has structure elements with a `crushdepth` attribute (only structures whose prefab
has a body count), K = the minimum of those values (structures without the attribute count
as infinity); else K = 3500 m.

Then, with the `increasewallhealth` module (if it exists) and its first category: pending
level Lp = the displayed upgrade level of that module for this sub (`03` §3.2, capped by
this sub's max level); current level Lc = min(stored level, this sub's max level) when the
sub is the main sub's record or its structures define crush depths, else 0 (a sub whose
walls carry no crush depth has no upgrade baked in). If Lp > Lc and the module's
`<Structure>` child has a `crushdepth` value v: if Lc > 0, first K := K / (1 + p/100 × Lc)
with p = v's percentage (removes the levels already baked into the walls); then K := the
upgrade formula applied to K for level Lp (`upgrades.md` §5). Example: a pending sub whose
walls carry no crush depth, vanilla module value `+15%`, two levels bought (Lp = 2, Lc = 0)
→ K = 3500 × (1 + 0.15 × 2) = 4550 m (`upgrades.md` §16.3).

## 7. Location info panel

### 7.1 Filling (location L, connection c)

Runs when the destination changes and when the panel is refreshed:

1. Clear the mission tick-box and reward-text lists and the panel's children. If the map tab
   is selected: select the map tab again (index S1 step 3: rewards refresh, pending-sub cache
   reset) and panel visible = L exists. Remember the previous location and the mission
   list's scroll.
2. L none → stop (panel stays hidden/empty).
3. Content: vertical layout group of (panel size − 2 × trunc(20 g)) px, centred, child
   anchor `TopRight`, stretch, relative spacing 0.02:
   1. name: text block 1 × 0 (height from text), `LargeFont`, horizontal auto-scale;
   2. displayed type name, `SubHeadingFont`;
   3. **portrait**: custom component 1 × 0.3, clips children; draws the type's portrait for
      the location's portrait id (`campaign-map.md` §7) centred, colour gray, scaled to
      **cover** the component (max of the two ratios). Inside: a vertical layout group 0.95 ×
      0.9, centred, relative spacing 0.05, holding — only when c has level data —:
      - faction row (if the location has a faction): label `Faction` (`SubHeadingFont`,
        `CenterLeft`) with a child text block 1 × 1 `CenterRight` = the faction name in its
        icon colour;
      - biome row: label `Biome` (falls back to `location`) with value = c's biome name;
      - difficulty row: label `LevelDifficulty` with value `percentageformat`,
        `[value]` = trunc(c's level difficulty);
      - insufficient population (L below the threshold): `location.insufficientpopulation`,
        `gui.Orange`, wrapping, centred;
      - beacon row (c's level has a beacon): horizontal layout group of the biome label's
        size, child anchor `CenterLeft`: icon square trunc(row height × 1.2), style
        `BeaconStationActive`/`Inactive` (fitted), colour `IndicatorColor`, hover colour
        halfway to white, rich tooltip `BeaconStationActiveTooltip`/`…Inactive…`; text
        `submarinetype.beaconstation` (fallback `beaconstationsonarlabel`),
        `SubHeadingFont`, no padding, same tooltip;
      - hunting grounds row: icon trunc(row height × 1.5), style `HuntingGrounds`, same
        colours, tooltip `HuntingGroundsTooltip`; text `missionname.huntinggrounds`.
   4. **mission list** (§7.2), 1 × 0.4, item spacing trunc(5 × y scale);
   5. **button row**: horizontal layout group 1 × 0.05; min height = the Start button's min
      height:
      - mission count text 0.6 × 1, `SubHeadingFont`, re-read every frame: `Missions` + ":"
        (language punctuation rule, `texts.md`) + " n/m" with n = the current location's
        selected missions involving L that are not in the current round's missions, not
        side objectives, shown in menus; m = the total max mission count (`missions.md`
        §5.1);
      - **Start** button 0.4 × 1, `StartCampaignButton`, style `GUIButtonLarge`, visible when
        the player may manage the map (always in single player); click → `round-flow.md`
        §7.6 "Map Start button". Enabled each update while the controlled character exists
        and is not incapacitated.
4. Selected level := c's level data.
5. If c joins D: build the entries (§7.2). If L is the same location as before, restore the
   list's scroll.
6. If c exists: the max-missions flag (§7.4) for the destination = c's other end from D.
7. If a level is loaded, c's level data is the loaded level and D is the current location:
   Start hidden, the mission list disabled.

### 7.2 Mission list entries

Entries, order and per-entry texts: `missions.md` §9.1 (the "no mission" entry, side
objectives sorted last, the destination's own missions under the `outpostmissions` header and
a `HorizontalLine` frame 1 × 0.01, not focusable). Layout per entry:

- Entry frame 1 × 0.1 of the list content, no style; user data = the mission.
- Text column: vertical layout group 0.95 × 0.9, centred, stretch, focusable, absolute
  spacing trunc(5 g).
- Name: text block 1 × 0, rich text, `SubHeadingFont`, wrapping, min height trunc(15 g);
  "no mission" entry: name and column min height trunc(35 g), column child anchor
  `CenterLeft`.
- Tick box (missions of §5.1 eligible for ticking): child of the name block, 0.9 × 0.9 square
  by the smallest side, `CenterLeft`, offset (name's left padding, 0), empty label, min width
  = its height, fixed size; ticked = the current location's selection contains the mission;
  enabled = may manage the map.
- Difficulty group (missions with a difficulty): child of the name block, 0.5 × 0.9,
  `CenterRight`, offset (name's right padding, 0), horizontal, child anchor `CenterRight`,
  spacing 1, drawn before the name text (first child); `difficulty` icons of style
  `DifficultyIndicator`, 0.9 square by the smallest side, fixed, fitted, colour = the
  mission's difficulty colour in all states, tooltip = the difficulty tooltip
  (`missions.md` §9.1).
- Name padding: left += tick box width × 1.2; right += difficulty × (icon width + 1); then the
  name's height is recomputed from its text.
- Package line (non-vanilla mission prefab): `[<package name>]` in the package accent colour,
  `SubHeadingFont`, wrapping, left padding = the name's left padding, right padding kept,
  no vertical padding.
- Spacer: style-less frame, min height trunc(10 g).
- Reward text (rich, wrapping; registered for refresh), reputation text if not empty (rich,
  wrapping), description (rich, wrapping).
- Entry min height = (Σ column children (height + spacing)) / 0.9.
- Every text block in the column: background colours transparent in all states; hover and
  selected text colours = its text colour. When the entry is added to the update list, every
  column child and the difficulty group take the entry's state (hover highlight of the whole
  row).
- `HorizontalLine` (1 × 0.01, not focusable) after every entry except the last.

### 7.3 Clicking

- A row click (list selection) toggles the row's tick box if the mouse is not on the tick
  box itself, the player may manage the map and the box is enabled.
- Tick box change: if allowed: ticked → the current location selects the mission, unticked →
  deselects (`missions.md` §5.1); then every registered reward text is recomputed (cargo
  rewards depend on the selection) and the max-missions flag recomputed for the destination.
- Sound: the tick box's own `TickBox` sound (`gui-layout.md` §12); the list's selection
  sound is off (list default).
- External selection changes (network form, not in single player) re-tick the boxes.

### 7.4 Mission limit display

Max-missions flag = the number of selectable missions at the destination (`missions.md`
§5.1) ≥ the total max mission count. Each update, for every tick box: disabled := flag and
not ticked; enabled := may manage the map and not disabled; the box's disabled colour :=
box colour × 0.5 when disabled-by-limit, else × 0.8; every text block among the entry
column's children gets alpha 0.5 when disabled-by-limit, else alpha 1 (text, hover and
selected colours).

## 8. News ticker

Items: (rich text, `SubHeadingFont`, size measured on the upper-cased sanitised text when the
font forces upper case, times shown, offset, related location, currently visible). A new
item's offset = max over existing items of (offset + width + trunc(60 g)), or 0 when the list
is empty.

- **Update** (map update): if fewer than 5 items: K = the smallest k ≥ 1 such that
  `randomnews<k>` does not exist (vanilla 35); pick r = random integer in [0, K) (unsynced);
  if `randomnews<r>` exists, add it (vanilla: r = 0 adds nothing that update). Then for each
  item from last to first: offset −= 75 Δt; if offset < −width − R.w: offset := max(max over
  items of (offset + width) + trunc(60 g), 0); times shown += 1; then remove it if there are
  more than 5 items, else if more than 3 and times shown > 2.
- **Type-change news**: a location type change (`campaign-map.md` §9.4) picks one of the
  change's messages for the location's faction at random (unsynced), replaces `[previousname]`
  and `[name]` by the names in `gui.yellow` colour tags, stores it as the location's last
  type change message and adds it as an item related to that location (no count limit).
- **Draw**: anchor = (ticker right, ticker centre y); each item at anchor + (offset,
  −height/2), white with its rich colours. Currently visible = x < ticker right − ticker
  width/5 and x + width > ticker left + ticker width/5.
- Clearing the location history clears all items.

## 9. Map animations

Animation record: start location (or none = current view), end location, optional start and
end messages, start/end zoom in [0, 1] (none = the current normalised zoom when first
stepped), movement noise flag (default on), start delay (the timer starts at −delay),
duration, timer, finished.

**Step** (only while no message box other than hints is open):
1. A start message is shown as a plain box (empty header) once, and the step ends.
2. Normalised zooms filled in from the current zoom / GUI scale; start position = the start
   location's position or −draw offset (re-read every step).
3. timer := min(timer + Δt, duration); f = 1 if duration ≤ 0 else max(timer / duration, 0);
   draw offset := −smoothstep(start, end location position, f) (component-wise smoothstep).
4. With movement noise: draw offset += (perlin(t·0.3 mod 255, t·0.4 mod 255, 0) − 0.5,
   perlin(t·0.4 mod 255, t·0.3 mod 255, 0.5) − 0.5) × 50 × sin(f π).
5. z := lerp(`MinZoom`, `MaxZoom`, smoothstep(start zoom, end zoom, f)) × GUI scale (T is
   unchanged, so z eases back to T afterwards).
6. At timer ≥ duration: an end message is shown once (step ends), then finished.

**Queued by a location change** (previous → new, previous exists): (1) to the previous
location, end zoom 1, duration clamp(|−draw offset − previous position| / 1000, 0.1, 0.5);
(2) from the previous to the new location, end zoom 0.5, duration 2 s, start delay 0.5 s.
Then if the new location is visited, clear fog around it. **Pan to location** (plugins,
tutorials): to the location, duration clamp(distance / 1000, 0.1, max (default 0.5)), no
movement noise. Animations run only while the map tab updates, so a location change made
while the map is closed plays when it is next opened.

## 10. Saving

Nothing of this tab is saved: zoom, offset, fog tiles, news, icon records and the selected
destination (`selectedlocation` is written but never read, `campaign-map.md` §13.1) are
session state. Mission selections are saved with the location (`missions.md` §8). A loaded
campaign therefore opens the map with no destination selected (the panel hidden), unless the
save has a `currentlocationconnection` (saved in or before a connection level): loading selects
that connection's other end (`campaign-map.md` §13.5), and the panel is filled for it.

## 11. Sounds

No sounds of their own: clicking locations, hovering, animations and the ticker are silent.
UI sounds come from the components: the Start button and message-box buttons (`Select`
default click), tick boxes (`TickBox`), the scroll bar. Music is unaffected (the game is
paused, `world-audio.md` §14).

## 12. Edge cases and quirks (reproduce)

- The clamp mixes components (§3.2): at 1920 × 1080 with z = 1, x ∈ [−7244.9, −425.9] and
  y ∈ [−755.1, −374.1] (§13.1).
- The first opening animates zoom from 3.0.
- A locked connection is never selected by click; it can still be selected by index
  (console error only).
- Missing `ConnectionSprite` texture → no connection lines; missing `MissionIcon` → no
  bubbles' mission icon, no off-screen indicators at all.
- The hover timer can advance by more than Δt per update (§6.1 step 4).
- The location info panel is rebuilt from scratch on every refresh (mission reward refresh,
  external changes), so focus and hover states reset.
- Sorting: the mission list's final order uses .NET's list sort (stable only for ≤ 16
  entries; `character-info.md` sort rules).

## 13. Worked examples (vanilla parameters, 1920 × 1080, GUI scale 1)

### 13.1 Clamp

R = 1678 × 916, z = 1: V = (1678, 916), E = 83.9; A = (−8000 − 83.9 + 839, −800 − 83.9 +
458) = (−7244.9, −425.9); B = (83.9 − 839, 83.9 − 458) = (−755.1, −374.1). The draw offset
x is limited to [−7244.9, −425.9] and y to [−755.1, −374.1]; a location at map y = 700
(offset −700) can be centred, one at y = 100 (offset −100) cannot (clamped to −374.1).

### 13.2 Icon sizes

Location icon at z = 1: 50 px; the displayed location 60 px; hovered displayed location
72 px; the end location 100 px. Selection ring 85 px across (50 × 1.7); current indicator
40 px. Connection width 6 px; loaded level 9 px; selected/hovered 12 px (18 px when the
selected connection is also the loaded level: trunc(6 × 1.5) × 2).

### 13.3 Mission icon position

A connection drawn from screen (400, 300) to (800, 300) with one beacon (n = 1); a
time-limited mission with u = 0.25 going from the second location to the first: reversed,
p = (800, 300) + (−400, 0) × lerp(0.15, 0.85, 0.25) = (800 − 400 × 0.325, 300) = (670,
300); normal of (−400, 0) = (0, −1) after normalising (−dy, dx) = (0, −400); offset factor
sqrt(1 − 0.5) = 0.7071 → p = (670, 300 − 15 × 0.7071) = (670, 289.39).

### 13.4 Crush depth warning

Level initial depth 280 000 units, height 120 000, start/end y fractions 0 and 0.2: spawn
depth = 280 000 + 120 000 × 0.2 = 304 000 → 3040 m. Sub crush depth 3500 m: 3040 < 3500 (no
high warning); (304 000 + 120 000) × 0.01 = 4240 > 3500 → low warning, tooltip
`[initialdepth]` = 2800.

### 13.5 News

Ticker width 1644 px (0.98 × 1678). First item: offset 0 (just right of the ticker), width
600 → after 30.24 s it is at −2268 > −(600 + 1678) = −2278; at 30.38 s it wraps to max(other
items' ends + 60, 0).

## 14. Test plan

- Unit (fixtures: a hand-written parameters file with two biomes, three tiles, 4 locations,
  4 connections, crack segments given explicitly):
  - tile grid size, biome per column, sprite per column, missing-biome fallback;
  - fog clearing ranges (border tiles, neighbours without recursion) and the in-fog test;
  - clamp quirk values for three window sizes, including a portrait window (inverted range);
  - zoom lerp sequence from 3.0, wheel steps, keyboard pan amounts;
  - connection colour/width matrix (passed, loaded level, selected, hovered);
  - segment alpha and selection sweep (k = 0.5 → which segments are half width);
  - connection icon placement for n = 1…4 and the crush thresholds (§13.4);
  - mission icon position (§13.3) and movement target;
  - bubble icon slots and the tooltip preference rule;
  - hover radius and keep-alive union; overlay pivot transitions;
  - mission count text and the max-missions disable rule (with missions in the current
    round's list excluded from n);
  - news ticker sequence (§13.5) with a fixed random source;
  - animation: offsets and zoom at f = 0, 0.5, 1 without noise.
- Layout: panel and overlay rectangles at 1920 × 1080 and 1280 × 720.
- Screenshot parity (running original, `README.md` cross-part plan): map at the first outpost
  with no selection; with a destination selected (panel, sweep complete); hover overlay of a
  city.

## 15. UNVERIFIED

- **U3** Missing-biome tile fallback order (§4.1). Check: a mod biome without `<MapTile>`;
  note which biome's tiles the original uses.
- **U4** settled from the reference (2026-12-22): loading clears the fog around every visited
  location (§4.2).
- **U5** Pause while on the map with an open conversation: the conversation continues
  (derived from the pause rule). Check: open the map from an outpost NPC conversation that
  offers it.
- **U6** Where the party is when a new campaign's map opens first. The clamp of §3.2 already
  runs while the view zooms out from 3.0 and moves the centred draw offset for good: with vanilla
  sizes at 1920 × 1080 the offset ends at y = −374.1 whatever the current location's y, so a
  start location at map y > 790 lies under the news strip (derived by stepping §3.2 and §3.3;
  reproduced). Check: open the map of a new campaign and compare the marker's position.

## Implementation status (Abyssal, 2026-12-22)

Implemented: §1–§5, §6, §7, §8, §9 (location changes), §10, §11.

- Content: `crates/abyssal-content/src/campaign_map.rs` (drawing parameters, type symbols and
  portraits, submarine tiers, the unlock-path event of a lock).
- World: `crates/abyssal-world/src/map/drawing.rs` (crack lines, type-change messages and news, what
  the screen keeps while the session lives, `GameSession.map_memory`), `map/selection.rs` (mission
  list and limit, `missions.md` §5.1, §9.1), `campaign/leave.rs` (displayed location, choosing a
  destination, fuel and outpost safety checks, "end the round now", `round-flow.md` §7.6).
- Screen: `crates/abyssal-ui/src/screens/campaign_map/`; client: `crates/abyssal/src/view/campaign_map.rs`
  (model), `campaign.rs` (opening, questions, Start).

Abyssal's own choices, where the text rule of `AGENTS.md` §5 asks for it: the hover overlay is kept
inside the window; long names in it wrap; the panel's values shrink instead of running into their
labels, and its portrait rows move together when they do not fit; map tooltips are drawn above the
location panel. A connection segment crossing the map's edge is cut by the clip rectangle, not
shortened (same picture). Escape closes an open question first (index U2).

§6.4 is in `services/shipyard.rs` (`next_crush_depth`).

Since 2026-12-22: §2.1 (chat, reports and objectives above the map); icons of ended missions finish
their way (§5.6; the session remembers icon, place and world steps of a mission, `MissionIconMemory`);
the faction colour and the reward of submarine encounters (`missions.md` §7.9). U6: the clamp and the
view's first zoom were compared with the reference once more, they agree; only the running game can
tell more.

Not done: a
beacon activated during the running round (§5.5); start/end messages and "pan to location" of §9
(plugins, tutorials); debug drawing; plugin hooks.

§3.5 (2026-12-22): `abyssal-world/src/campaign/teleport.rs`. Deviation: the
world step of a move without a level change renews the daily specials too. Tests
`a_double_click_teleports_when_allowed`, `a_teleport_moves_the_party_on_the_map`,
`a_far_outpost_is_loaded_at_once` (install).

Tests: `cargo test -p abyssal-ui --lib campaign_map`, `cargo test -p abyssal-content --lib
campaign_map`, `cargo test -p abyssal-world --lib map::`; install (`#[ignore]`): `cargo test --release
-p abyssal --bin abyssal campaign_map -- --ignored` (New Game, destination, mission, start, save
round trip; layout in English, Russian and German at both sizes). Screenshot parity is open.

## Ledger notes (applied 2026-12-21)

- `ledger/map.toml`: `…/ClientSource/Map/Map/Map.cs`: notes += "Map screen drawing,
  view, hover overlay, selection, news ticker, animations. (spec:
  docs/specs/campaign-ui/01-campaign-map.md)"; `…/ClientSource/Map/Map/Radiation.cs`:
  notes += "Front drawing and tooltip. (spec: campaign-ui/01-campaign-map.md §5.3)";
  `…/SharedSource/Map/Map/MapGenerationParams.cs`: notes += "Client drawing parameters and
  defaults. (spec: campaign-ui/01-campaign-map.md §1)"
- `ledger/screens.toml`: `…/Screens/CampaignUI.cs`: as in the index.
- `ledger/map.toml` (or where `SubmarineInfo.cs` lives): `…/ClientSource/Map/SubmarineInfo.cs`:
  notes += "Crush depth of current/pending sub. (spec: campaign-ui/01-campaign-map.md
  §6.4)"

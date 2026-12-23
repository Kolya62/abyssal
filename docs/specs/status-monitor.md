# Status monitor and other monitor-like interfaces (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the `MiniMap` item
component (the **status monitor** and its handheld variants) completely: which data it
reads from the simulation and when, its power behaviour and the effect of damage, the
frame and code-built layout, the three display modes (hull status, electrical view, item
finder), the submarine map drawing (hull frames scaled into the frame, linked-hull
outlines, the baked "blueprint" image of walls and devices, water and oxygen fills,
breach glows, doors, turrets, crew/order icons, "you are here"), hover tooltips, the
report buttons, zoom and pan, docked subs, texts and sounds. Then the interfaces that
`machine-interfaces.md` left as hooks: the power distributor (§17), the button terminal
(§18) and the in-game property editor (§19).

Not here: the shared frame machinery (frame loading, drag handle, saved offsets, active-HUD
layout, closing; `machine-interfaces.md` (MI) §2), the simulation of hulls, gaps, doors,
power, signals and condition (their specs, referenced where read), the crew manager's
order system (orders/crew spec; only the parts the status monitor touches are given as
hooks), item rendering of the monitor in the world (its sprite and the screen light are
ordinary item drawing), wiring.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing here has been compared with the running game yet
(§23 lists the checks).

Related: MI (§1 conventions, §2 frames), `gui-layout.md` (GL: rect transforms §2, layout
groups §3, drawing §4.5, mouse-on §6, tooltips §7, clipping §8, sprites §9, components §10,
UI sounds §12), `ui-style.md` (US: colours §5), `interaction.md` (INT §14.2: which
interfaces are active, linked side-by-side HUDs), `hull-water.md` (HW), `wall-damage.md`
(WD: breach gaps §6), `doors.md`, `power.md` (PW), `repair.md` (RP), `signals.md`,
`signal-components.md` (SC), `docking-port.md` (DP §11: connected subs and docked
borders), `turrets.md`, `world-rendering.md`, `texts.md`, `key-bindings.md`,
`game-loop.md` (GLP §2: tick order).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `V/` =
`Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `C/Items/Components/Machines/MiniMap.cs` (layout, modes, hull status, electrical view,
  item finder, drawing, blueprint bake, map construction, hull polygons, signals in)
- `S/Items/Components/Machines/MiniMap.cs` (properties, update, power consumption)
- `S/Items/Components/Power/Powered.cs` (has power, generic update and power-on sound —
  which the mini map does not run)
- `C/Items/Item.cs` (linked side-by-side HUDs), `S/Items/Item.cs`
  (`DisplaySideBySideWhenLinked`, repairables, max repair condition multiplier)
- `C/Items/ItemPrefab.cs` (`ShowInStatusMonitor`, `UpgradePreviewSprite`, `MinimapIcon`,
  `InventoryIconColor`)
- `C/Items/Components/Turret.cs` (`WeaponIndicator` sprite, barrel draw position),
  `S/Items/Components/Turret.cs` (actively used, last fired time)
- `S/Map/Submarine.cs` (docked borders, connected subs, entity-on-sub test),
  `S/Map/SubmarineBody.cs` (borders), `S/Map/Hull.cs` (linked hulls, room name, display
  name, wet room, oxygen/water percentages), `S/Map/Gap.cs` (room-to-room, open),
  `S/Map/MapEntity.cs` (symmetric links), `S/Items/Components/Signal/WaterDetector.cs`
  (water percentage rule)
- `C/GameSession/CrewManager.cs` (report buttons, order drag and drop, `CanIssueOrders`),
  `S/Characters/AI/Order.cs` (`IsReport`, `IsVisibleAsReportButton`), `C/GUI/GUI.cs`
  (dragged-order cursor icon, `DrawString` background rule)
- `C/GUI/GUIScissorComponent.cs`, `C/GUI/GUIComponent.cs` (state colours, UV offset,
  outline), `C/GUI/GUIFrame.cs`, `C/GUI/GUIImage.cs` (lazy-load rescale),
  `C/GUI/GUILayoutGroup.cs` (scale-basis children and stretch), `C/GUI/ShapeExtensions.cs`
  (polygon edges), `C/Utils/ToolBox.cs` (rectangle snapping, rectilinear outline,
  polygon scale and centroid, gradient lerp)
- `Barotrauma/BarotraumaClient/Shaders/blueprintshader.fx` (and the OpenGL variant)
- `C/Screens/GameScreen.cs` (blueprint effect loading)
- `C/PlayerInput.cs` (wheel delta), `Libraries/MonoGame.Framework/.../SDL/SDLGamePlatform.cs`
  (120 units per wheel notch; MS-PL — reference only), `Libraries/XNATypes/Color.cs`
  (colour × factor, lerp; MIT)
- Install: `Content/Items/Command/command.xml` (`statusmonitor`, `navterminal` links),
  `Content/Items/Legacy/legacycommand.xml`, `Content/Items/Jobgear/Mechanic/
  mechanic_talent_items.xml` (`handheldstatusmonitor`), `.../Engineer/
  engineer_talent_items.xml` (`handheldelectricalmonitor`), `.../Assistant/
  assistant_talent_items.xml` (`handhelditemfinder`), `Content/Items/Weapons/*.xml`
  (`WeaponIndicator`), `UpgradePreviewSprite` elements (42 in `Content/Items`),
  `Content/Orders.xml` (report orders), `Content/UI/style.xml`, `Content/Texts/*`,
  `Content/Submarines/*.sub` (survey of every `MiniMap` instance: properties, wiring,
  side-by-side flags; Humpback hulls and links)
- Power distributor, button terminal and in-game editor sources: §17–§19 list their own.

---

## 1. Conventions

- As MI §1: rectangles (x, y, w, h) in screen pixels at 1920×1080, `hudscale` 1 (GUI
  scale 1); relative sizes and offsets are f32 products truncated; item frame margin
  (50, 56), item frame offset (0, 3).
- **Colours.** "Colour × f" multiplies **only alpha** (truncated, clamped to 0…255);
  RGB stay (GL §1). Lerp between colours is per channel on 0…255, truncated, with the
  amount clamped to [0, 1]. "Gradient(t; c0, …, cn)" = c0 for t ≤ 0, cn for t ≥ 1, else
  lerp between the two colours around t × n; NaN → purple. `gui.X` = UI colour (US
  §5.1); bare names = framework named colours (US §5.2).
- Named constants of this component (RGBA):

| Name | Value | Use |
|---|---|---|
| base | 15,178,107,255 | hull frames, default element colour |
| neutral | base × 0.8 = 15,178,107,204 | hull frame/border colour (dry room) |
| wet neutral | 11,122,205,255 | wet rooms |
| unpowered | base × 0.1 = 15,178,107,25 | hull frames without power |
| door | `gui.Green` 154,213,163,255 | door frames |
| door unpowered | 154,213,163,25 | |
| electrical | `gui.Orange` 243,162,50,255 | device icons |
| electrical unpowered | 243,162,50,25 | |
| hover | White | |
| blueprint | 23,38,33,255 | blueprint tint |
| water fill | 17,173,179,127 | |
| water line | `LightBlue` × 0.5 = 173,216,230,127 | |

- Time: "HUD update" = MI §2.5 (once per game update while the interface is active,
  GLP §2 step 8, **before** items update in the same tick); "unpaused time" and "total
  time" as in `game-loop.md`. Random numbers in this component use the unsynced
  generator (`random.md`).
- World rectangles are (x, top y, w, h) with y up, as in the sub format; "scaled into"
  a UI rectangle uses §6.1.

---

## 2. Items, properties and connections

### 2.1 Vanilla items with a `MiniMap`

| Item | How it is used | Frame (`<GuiFrame>`) | Other |
|---|---|---|---|
| `statusmonitor` (wall device) | selected (`canbeselected`, message `ItemMsgInteractSelect`, `GrabWhenSelected`) | `relativesize` 0.5,0.5, `Center`, `ItemUI` | `<AlternativeLayout relativesize="0.2725,0.3" anchor="CenterLeft" pivot="BottomLeft" relativeoffset="0.1,-0.001"/>`; `MinVoltage` 0.5, `PowerConsumption` 100, `allowuioverlap`; `<poweronsound>` `PowerOnLight3.ogg` (never plays, §3.2); links allowed to `navterminal` |
| legacy `statusmonitor` (category Legacy) | same | 0.5,0.5 `CenterLeft` | alternative: 0.2725,0.3, pivot `BottomLeft`, offset 0.05,−0.001 (anchor not given → kept) |
| `handheldstatusmonitor` | equipped in a hand (`drawhudwhenequipped`, `characterusable` false) | 0.4,0.4 `CenterLeft`, `relativeoffset` 0.006,−0.01 | `enableitemfinder` false, `enableelectricalview` false → hull status only |
| `handheldelectricalmonitor` | equipped | 0.4,0.4 `CenterRight`, 0.006,−0.01 | `enableitemfinder` false, `enablehullstatus` false → electrical view only |
| `handhelditemfinder` | equipped | 0.4,0.4 `CenterLeft`, 0.006,−0.01 | hull status and electrical view off → item finder only |

The handhelds have no power connection and no `PowerConsumption` (0), so they always
have power (PW §5.2: min voltage reads 0). The attributes `displaybordersize` and
`enablehullcondition` on the handhelds name no property and are ignored (the style
`StatusMonitorButton.HullCondition` exists but no mode uses it).

### 2.2 Properties

| Property | Default | Saved | Editable | Meaning |
|---|---|---|---|---|
| `RequireWaterDetectors` | false | yes | sub editor | true: water levels come only from `water_data_in` signals (§3.3); false: read from the hulls (§9.1) |
| `RequireOxygenDetectors` | **true** | yes | sub editor | same for oxygen via `oxygen_data_in` |
| `ShowHullIntegrity` | true | yes | sub editor | breach sums, red borders, breach glows, "Hull breach" line |
| `EnableHullStatus` | true | yes | sub editor | mode available |
| `EnableElectricalView` | true | yes | sub editor | mode available |
| `EnableItemFinder` | true | yes | sub editor | mode available |
| `IsUsableOutsidePlayerSub` | false | no | — | portable rule (§4.1) |

Plus the powered fields (PW §2.2: `MinVoltage`, `PowerConsumption`, `IsActive` (set true
on construction), `VulnerableToEMP`) and the item-component HUD fields (MI §2.3). None of
these properties is editable in game (§19): they are sub-editor properties.

### 2.3 Connections (connection panel of `statusmonitor`)

`power_in` (power), `water_data_in`, `oxygen_data_in` (signal inputs, §3.3),
`condition_out` (sent by the item's `Repairable`, RP §3 step 3 — not by the mini map).

### 2.4 Vanilla subs (survey of the 20 `MiniMap` instances)

- Every vanilla status monitor saves `RequireWaterDetectors` false and all three modes
  enabled. `RequireOxygenDetectors` is **true** on Barsuk, Berilia (2), Camel, Dugong,
  Humpback, Mule, Orca2, Typhon, Wallaby, Winterhalter (2) and false on Azimuth, Herja,
  Kastrull, Orca, R-29, Remora (2), Typhon2.
- `water_data_in` is wired on none; `oxygen_data_in` only on Typhon (one wire). So on
  the subs with `RequireOxygenDetectors` true (except possibly Typhon's one wired source),
  every hull shows "Air quality data not available" and no oxygen tint (§9.1, §9.6).
- Humpback: monitor `statusmonitor` ID 255 is linked to `navterminal` ID 254 and both
  have `DisplaySideBySideWhenLinked` true, so selecting either shows the nav terminal's
  interfaces together with the status monitor, which then uses its alternative layout
  (§5.1). Humpback has 18 hulls; linked groups {559, 560, 561, 562} (docking port and
  neighbours) and {564, 565}.

---

## 3. Simulation side

### 3.1 Power

- Consumption asked for `power_in` while active: `PowerConsumption` × lerp(1.5, 1,
  condition ÷ max condition) — the 1.5× factor applies at any condition (not only below
  the repair threshold); 0 for any other connection or when inactive (PW §5.1).
- **Has power** = voltage ≥ min voltage (PW §5.2). A broken monitor (condition 0) has no
  grid and its voltage decays (PW §4.9), so it soon shows the no-power state (§13).
- Deterioration: as a plain powered device, in use while it has power (RP §4.1); vanilla
  `statusmonitor` deteriorates at 0.15/s after a 120–480 s delay, minimum condition 0.

### 3.2 Update (server and client, every item update while active)

1. Cache "has power" (used by the drawing code as the *cached* flag; the drawing also
   asks the live value — both are the same rule, read at different moments).
2. If it has power, apply `OnActive` status effects (none in vanilla).

The mini map replaces the generic powered update, so the generic **power-on sound is
never played** for it (PW §5.2's client rule lives in that generic update). Vanilla's
`<poweronsound>` on `statusmonitor` is therefore silent (quirk, §21).

No network messages of its own: modes, zoom, search and received data are client-local.

### 3.3 Received hull data (client; signal inputs)

Per hull the component keeps a **hull data** record, created on first need:
oxygen shown, water shown (optional numbers), received oxygen, received water (optional
numbers), last oxygen/water data time (total time), the set of ID cards in the hull
(§9.5.2), a distortion flag and timer (§3.5), and the hull's **linked hulls** list.
The linked-hulls list is filled only when the record is created by the hull status
update (§9.1): all hulls reachable through hull-to-hull links, recursively, skipping
hidden hulls — which, because links are symmetric (`MapEntity` resolves links both
ways), **includes the hull itself** whenever it has at least one link; empty for an
unlinked hull. A record created by a signal (below) keeps an empty list forever
(quirk, §21).

A signal arriving on the monitor (from any source item; the source's current hull H;
ignored when the source or H is missing; ignored when H's record is distorted):

- `water_data_in`: H's received water := (the source item has a water detector) ?
  water percentage of H (`WaterDetector` rule: 0 when water volume ÷ hull width ≤ 1,
  else clamp(ceil(water %), 0, 100)) : none; H's last water time := now. For each hull
  directly linked to H (one level): its record (created if missing) gets received water
  := (detector) ? its own water percentage : none — its data time is **not** touched.
  The signal value itself is not read.
- `oxygen_data_in`: v := the signal value parsed as an invariant float; unparsable →
  v := a random number in [0, 100). H's received oxygen := v, last oxygen time := now;
  each directly linked hull's record gets received oxygen := v (time not touched).

### 3.4 Stale data reset (HUD update)

Once per wall-clock second (the next due time is set 1 s after each reset): for every
record that is not distorted, received oxygen := none if total time > last oxygen time +
1 s; same for water. Because linked hulls never get their data time updated, their
received values are cleared at every reset and restored by the next signal (one frame
later at most, since signals arrive in the item update after the HUD update; §23
UNVERIFIED 3).

### 3.5 Distortion (HUD update)

d := (any `Repairable` of the item is below its repair threshold) ? 1 − condition ÷ max
condition : 0. For every existing record: timer −= Δt; when ≤ 0: distorted := (random in
[0, 1) < d²); when distorted, received oxygen and received water := random in [0, 100);
timer := random in [1, 10). Handhelds have no `Repairable` → never distorted.

---

## 4. Which submarine is shown

### 4.1 Portable rule

"Allowed" := `IsUsableOutsidePlayerSub`, or else: the item is inside a sub, and either it
has no `Pickable` (fixed device) or its picker's team equals that sub's team (a held
monitor works only in a sub of the holder's team). Not allowed, or not inside a sub →
the map is cleared (§13.3).

### 4.2 Displayed subs and refresh

- Displayed subs := the item's sub, plus each sub docked to it **directly** that has the
  same team and the same sub type ("player", "outpost", …).
- The map uses the item sub's **docked borders** restricted to the same team (outposts
  excluded) (DP §11), moved to world space by the item sub's world position.
- Points of interest, hulls and blueprint entities are those found on the item's sub
  "including connected subs": the entity's sub is the item's sub, or a sub connected to
  it (recursively through docking) with the same team and the same type; hidden entities
  are skipped.
- **Refresh** (clear and rebuild the map, §6–§7) in the HUD update when any holds:
  the item is not in a sub but subs are displayed; the item's sub is not displayed; a
  same-team same-type sub docked to it with a **locked** docking connection is not
  displayed; a displayed sub (other than the item's) is no longer docked to it; the
  portable rule fails; the screen resolution changed since the last refresh; the map
  container has no children (first view, after a frame rebuild §5.4).

---

## 5. Frame and code-built layout

### 5.1 Frame and when it shows

- Frame per §2.1 (MI §2.1). The frame is focusable. With more than one active HUD on the
  item (MI §2.4 "alternative layouts"; e.g. Humpback's linked nav terminal, INT §14.2:
  linked items with `DisplaySideBySideWhenLinked` add their components), the
  `<AlternativeLayout>` applies.
- `allowuioverlap` (vanilla): the frame is only clamped to the screen, never pushed by
  overlap prevention (MI §2.4 step 1).
- Handhelds: shown while held in a hand slot (MI §2.5 equipped HUDs).

### 5.2 Element tree (children in order; F = frame, M = item frame margin, O = item frame offset)

1. Drag handle, drag icon, settings button (MI §2.2) — first child.
2. **Back layer**: custom component, absolute size F − M, `Center`, absolute offset O;
   draws §7 and the back parts of §9.4 / §11.3. Later capped (step 6).
3. **Padded container**: frame, no style, size F − M, `Center` (no offset).
   1. **Map container**: frame, no style, relative 1 × 1, `Center`; capped (step 6). Its
      children are created by the refresh (§6): first the **scissor** (§12; clipping
      component of relative 1 × 1, `Center`, whose content holds the **zoom container**:
      frame, no style, 1 × 1, `Center`, not focusable; that holds the electrical map),
      then the **hull status map** (hull container of §6.2) directly in the map
      container — so hull status is never zoomed or panned.
   2. **Mode buttons row**: horizontal layout group, relative (0.5, 0.15), `TopLeft`,
      max height int(40 × GUI scale), focusable (so it blocks clicks to the map), no
      stretch, no spacing. Three buttons, each relative (0.25, 1), no text, styles
      `StatusMonitorButton.HullStatus`, `.ElectricalView`, `.ItemFinder`; tooltips
      `StatusMonitorButton.HullStatus.Tooltip`, `.ElectricalView.Tooltip`,
      `.ItemFinder.Tooltip`; enabled = the mode's `Enable…` property (refreshed every HUD
      update); selected = current mode.
   3. **Bottom frame**: frame, no style, not focusable, relative (0.5, 0.15),
      `BottomCenter`, max height int(40 × GUI scale). Children:
      - **Report row**: horizontal layout group 1 × 1, stretch, absolute spacing
        int(5 × GUI scale); the report buttons of §9.7 (relative 1 × 1 with scale basis
        `BothHeight`, so square; the stretch leaves non-`Normal` children at their size,
        GL §3, so they stay square and left-aligned).
      - **Search row**: horizontal layout group (1.5, 1), `Center`, child anchor
        `Center`, hidden; one text box 1 × 1 with clear button and pen icon (GL §10.9),
        empty text (§11).
4. **Front layer**: custom component like the back layer, not focusable; draws §9.5 and
   §13.1.
5. Outside the frame (canvas children, not part of the frame tree; created with the
   frame, each re-created on rebuild):
   - **Hull tooltip**: frame style `GUIToolTip`, relative (0.13, 0.13) of the canvas,
     min size (250, 150), not focusable, hidden. Content: vertical layout group (0.9,
     0.9) `Center`, stretch, relative spacing 0.05, holding four text blocks (header 1 ×
     0.4, lines 1 × 0.3 each; default font, wrapping, not focusable).
   - **Search suggestions**: frame style `GUIToolTip`, not focusable, hidden; a list box
     1 × 1 (plays the selection sound) with one entry per item prefab (§11.2).
6. After building: the back layer, front layer and map container get max height = padded
   height − bottom frame height − buttons row height (so the map sits between the two
   rows, vertically centred).

The hull tooltip and (in item-finder mode, while the search box has focus) the
suggestions are added to the GUI update list right after the frame, one order higher, so
they draw above every frame of the item.

### 5.3 Rectangles (1920×1080, frame not moved)

Default layout (status monitor alone; legacy uses the same size anchored left):

| Element | Rectangle |
|---|---|
| frame | (480, 270, 960, 540) |
| drag icon / settings | (480, 277, 960, 14) / (485, 275, 22, 22) |
| padded container | (505, 298, 910, 484) |
| mode buttons row | (505, 298, 455, 40); buttons (505/618/731, 298, 113, 40); sprite 102×48 drawn aspect-fit (scale 0.8333 → 85×40) centred |
| bottom frame | (733, 742, 455, 40) |
| report buttons (5) | (733/778/823/868/913, 742, 40, 40) |
| search row / text box | (619, 742, 682, 40) |
| map container | (505, 338, 910, 404) |
| back / front layers | (505, 341, 910, 404) |
| suggestions (on show) | (619, 472, 682, 270) |
| hull tooltip | size (250, 150); content (12, 7, 225, 135) relative to its top-left; text blocks ±1: header (12, 7, 225, 38), lines at y 50, 83, 116, height 28 |

Alternative layout (Humpback, with the nav terminal):

| Element | Rectangle |
|---|---|
| frame | (192, 215, 523, 324) |
| drag icon / settings | (192, 222, 523, 14) / (197, 220, 22, 22) |
| padded container | (217, 243, 473, 268) |
| mode buttons | (217/276/335, 243, 59, 40); sprite scale 0.5784 (59×28) |
| bottom frame | (335, 471, 236, 40); report buttons (335/380/425/470/515, 471, 40, 40) |
| search row | (276, 471, 354, 40); suggestions (276, 309, 354, 162) |
| map container | (217, 283, 473, 188); back/front (217, 286, 473, 188) |

Handhelds (0.4 × 0.4): `CenterLeft` frame (11, 314, 768, 432); `CenterRight` (electrical
monitor; x offset mirrored) (1141, 314, 768, 432). Contents follow the same rules.

Arithmetic examples: alternative frame w = trunc(1920 × 0.2725f) = 523, h = trunc(1080 ×
0.3f) = 324; offset (trunc(1920 × 0.1f), trunc(1080 × −0.001f)) = (192, −1); top-left =
(0, 540) + pivot (0, −324) + (192, −1) = (192, 215). Mode row height min(trunc(484 ×
0.15f) = 72, 40) = 40. Map height 484 − 40 − 40 = 404.

### 5.4 Rebuild

- In the HUD update, when the frame's size differs from the size recorded at the last
  refresh (resolution change, switch between default and alternative layout), the
  contents are rebuilt (§5.2) and the next HUD update refreshes the map (§4.2). The
  current mode, zoom and pan offset survive; the search text does not. (The mini map is
  therefore neither in MI §2.7's "rebuild" nor "keep" column: it rebuilds itself.)
- After a rebuild in a zoomed mode the new zoom container is unscaled until the next zoom
  or pan step, while the blueprint is still drawn at the zoom (quirk, §21).

---

## 6. Map geometry

### 6.1 Scaling

- B = the docked borders in world space (§4.2): x, top y, width W, height H (from
  `Borders`, the sub body's extents: corners of every wall that has a collider (not a
  platform, not stairs), every hull rectangle, and static-body items; physics/sub body
  rules).
- An entity world rectangle r (x, top y, w, h) gives the **relative rectangle**:
  position ((r.x − B.x) ÷ W, (B.y − r.y) ÷ H), size (r.w ÷ W, r.h ÷ H) (f32).
- "Scaled into" a UI rectangle P: position × P size (+ P's top-left unless "without
  offset"), size × P size, as floats.

### 6.2 Hull container (one per map)

- Inside a parent P (the map container for hull status, the zoom container for the
  electrical map): sub aspect a = W ÷ H, parent aspect p = P.w ÷ P.h; scale = (a ÷ p, 1)
  if p > a, else (1, p ÷ a); the container is a frame without style, relative size scale ×
  0.9, `Center` (focusable).
- Default layout, Humpback (W × H = 4662 × 1236 from its saved `dimensions`; see §23
  UNVERIFIED 1): a = 3.7718, p = 910 ÷ 404 = 2.2525 → scale (1, 0.59718) → relative
  (0.9, 0.53746) → (551, 432, 819, 217). Alternative layout: (241, 321, 425, 112).
- Hull frames (hull status map only, §6.3–§6.4) come first (standalone hulls in hull-list
  order, then each linked group: its frames, then its outline component), then the
  points of interest (§6.5) in unspecified order (they do not overlap meaningfully).

### 6.3 Standalone hulls

For every hull on the sub (§4.2) that is not in a linked group: a frame with style
`ScanLines` (`UIAtlasDevices.png` 521,105,128,128, tiled), colour base, outline colour
base, outline thickness 2 (drawn inside the rectangle, GL §1), relative size and relative
offset = the hull's relative rectangle (`TopLeft`), user data = the hull (this is what a
dragged report finds, §9.7). The frame is its own **border component**.

### 6.4 Linked hull groups

- Groups: walking the hull list in order, a hull not yet in a group starts one with all
  hulls linked to it (recursive, hidden excluded, itself removed) — if that set is
  non-empty. Members are the starting hull and its linked hulls in discovery order.
- **Rectangles in container pixels**: each member's relative rectangle × container size
  (floats, y down). The list (starting hull first) is snapped: every corner coordinate
  that lies within 1 px of another corner coordinate on the same axis (of any member) is
  raised to the larger value, processing the corners from the last to the first and
  comparing each with the not-yet-processed and already-processed corners (the result
  depends on this order; reproduce it). The snapped rectangles come back in **reverse**
  member order, which the original matches by reversing the hull list too, so each hull
  still gets its own snapped rectangle.
- **Frames**: per member a frame with style `ScanLinesSeamless` (522,105,126,128, tiled),
  colour base, no outline, relative size and offset = snapped rectangle ÷ container size,
  user data = the hull. The scan-line pattern of all frames in the group is anchored at a
  common point — the largest left x and the largest top y among the group's snapped
  rectangles — via the UV offset (GL §9.3): pattern shift = ((ax − x) mod 126, (ay − y)
  mod 128) applied negatively, so the lines continue across neighbouring frames.
- **Gap closing**: then, for each ordered pair of frames (f1, f2) of the group, using
  their integer rectangles: if 0 < f2.top − f1.bottom ≤ 2, f1's height grows by that
  difference; if 0 < f2.left − f1.right ≤ 2, f1's width grows by it (f1's own rectangle is
  read once before the inner loop; its size accumulates).
- **Outline**: a custom component (not focusable) with the group's union bounding box as
  relative rectangle, outline colour base; it is the **border component** of every
  member. It draws the group outline polygon(s) as 2 px lines in its outline colour,
  offset by the container's top-left; each segment is a quad centred on the edge line,
  extended by the thickness (so corners are filled). When the container's size changes,
  the polygon is recomputed.
- **Outline polygon**: from the snapped rectangles take all corners; keep the points that
  occur an odd number of times (exact equality); sort once by y then x descending and pair
  consecutive points into horizontal edges, sort by x then y descending and pair into
  vertical edges; starting from any remaining horizontal-edge point, walk alternately
  vertical and horizontal edges until back at the start; repeat until no edges remain
  (one loop per outline, holes included). Each loop is then scaled about its area
  centroid by ((w − 1) ÷ w, (h − 1) ÷ h), w × h = the loop's bounding box, i.e. shrunk by
  about 1 px.

### 6.5 Points of interest

Each is an unstyled, not focusable frame with the entity's relative rectangle; its border
component is itself.

- **Hull status map** — items on the sub, not hidden, interactable, prefab
  `ShowInStatusMonitor` (default true; false for `ductblock`, search lights, hardpoints,
  …), with a `Door` or a `Turret` component:
  - **Door**: child frame style `ScanLines`, colour door, outline door, size = max(POI
    size, 8 px) per axis, `Center`; outline thickness min(2, min(w, h) ÷ 8). Focusable
    (hover, §9.3).
  - **Turret**: child custom component, square of side trunc(map container width ÷ 16)
    (56 default, 29 alternative), `Center`, not focusable; draws the turret's
    `WeaponIndicator` sprite (§9.3). Turrets without that sprite draw nothing.
- **Electrical map** (built without hull frames) — items on the sub, not hidden,
  interactable, with a `Repairable`. Those whose prefab has an `UpgradePreviewSprite` get
  a child image 1 × 1 `Center` with that sprite, colour and outline colour electrical,
  hover cursor hand, flipped vertically when **the monitor's own** rotation is in (90°,
  270°) (quirk). The sprite is lazily loaded, which makes the image rescale to fit its
  rectangle (smallest extent) on first draw and on every resize — so icons fit the
  device's scaled rectangle and grow with zoom.

---

## 7. Blueprint (baked image of the sub)

### 7.1 Bake (at each refresh)

- Render target: size = hull status container + 128 px on every side (default Humpback:
  1075 × 473), cleared to transparent; sprites drawn back to front in the order below with
  the GUI sampler, no lighting.
- Entities: every map entity on the sub (same team and type, including connected subs),
  not hidden, ordered by sprite depth **descending** (stable): walls (not platforms) and
  items (not pickable, not inside an inventory). Positions: the entity's rectangle scaled
  into the hull status container without offset, + 128.
- **Wall**: its main sprite tiled over the scaled rectangle as the world renderer tiles
  structures (texture scale × structure scale, texture offset (wrapped into one source
  tile) and the flips/rotation of the wall), with every length scaled by scaled size ÷
  world size, colour = the wall's sprite colour; no damage, decals or background.
- **Item**: its current sprite, scaled by scaled size ÷ sprite size, drawn at the scaled
  rectangle's top-left + origin × scale with the sprite origin, the item's rotation,
  sprite colour and flips. If the prefab is **not** shown in the status monitor and the
  item has a turret (hardpoints), the turret's barrel sprite is drawn first at the
  barrel's world draw position (`turrets.md`), size = barrel sprite size × item scale
  scaled likewise, rotation = barrel rotation + 90°.
- The bake is not refreshed while viewing: walls destroyed or items moved later appear
  only after the next refresh.

### 7.2 Draw (back layer, every frame, also without power)

- Clipped to the map container; non-premultiplied blending with the **blueprint
  shader**; drawn centred on the zoom container's centre (which includes the pan offset),
  origin = texture centre, scale 1 in hull status, the zoom otherwise; tint = blueprint ×
  0.1 (alpha 25) in hull status and electrical view, × 0.5 (alpha 127) in item finder
  (and with no mode).
- **Blueprint shader** (per pixel, texture coordinate u, texel size (1 ÷ tw, 1 ÷ th)):
  e = Sobel edge magnitude of the texture's **red channel** over the 3 × 3 neighbourhood
  (horizontal kernel −1 0 1 / −2 0 2 / −1 0 1, vertical the transpose, magnitude =
  √(gx² + gy²)); output = (tint.rgb + e, e, e added to each channel; saturated by the
  render target), alpha = texel alpha × tint alpha. So walls and devices appear as faint
  dark-green silhouettes with bright outlines. (The original computes its sums into
  scalars from four-component samples, which keeps the first component; both D3D and
  OpenGL variants are identical apart from the shader model.)

---

## 8. Modes

- Modes: hull status, electrical view, item finder, none. Default (at construction and
  whenever the current mode's `Enable…` is false in a HUD update): the first enabled of
  hull status, electrical view, item finder; none if all are off.
- Clicking a mode button (enabled ones only): mode := its mode, zoom := 1, pan := 0,
  re-apply zoom (§12), the clicked button selected and the others deselected. UI sound
  `Select` (GL §12, as for every button click; disabled buttons do nothing).
- Per HUD update, before mode work, all mode-specific parts are hidden (hull tooltip,
  report row, search row, electrical map, hull status map); then:
  - not in a sub / portable rule fails → clear the map (§13.3), stop;
  - hull status → §9.1, show hull status map and report row;
  - electrical view → §10, show electrical map;
  - item finder → show the search row.

---

## 9. Hull status mode

### 9.1 Per HUD update: doors first, then hulls

Doors (every door child): if not in a sub or without (cached) power → door colour and
outline := door unpowered; if no (live) power → next. Else colour/outline := door; if the
mouse-on component is the door frame: show the tooltip at the POI's centre with the door
item's name as header and three empty lines (§9.6), colour/outline := hover, and **hull
hover is disabled** for this update.

Hulls (every hull-status component; the loop also visits doors and turrets, which only
get the unpowered colour step):

1. If not in a sub or without (cached) power: fill colour := unpowered and border outline
   colour := unpowered.
2. Skip hidden components and non-hull entries. A hull frame lying outside the map
   container's rectangle whose sub is not of player type is hidden (with its border) and
   skipped.
3. Without (live) power → next hull.
4. Get or create the hull's record (creation fills the linked-hulls list, §3.3).
5. neutral := wet neutral if the hull is a wet room (`IsWetRoom`, forced for room names
   containing ballast/bilge/airlock/dockingport), else neutral; border := neutral.
6. **Distorted** record: border outline := neutral × 0.5; fill := lerp(Black, DarkGray ×
   0.5 = 169,169,169,127, random in [0, 1)) — new random every update (flicker); next
   hull (no tooltip, no hover).
7. **Oxygen shown** := `RequireOxygenDetectors` ? received oxygen (may be none) : linked
   list non-empty ? mean of `OxygenPercentage` over the linked list (which includes the
   hull itself) : the hull's `OxygenPercentage` (100 when volume ≤ 0).
8. **Water shown** := `RequireWaterDetectors` ? received water : linked list non-empty ?
   (Σ water volume of linked hulls whose detector percentage > 0) ÷ (Σ their volumes),
   as clamp(ceil(× 100), 0, 100) when that water sum > 1, else 0 : the hull's detector
   percentage (§3.3 rule).
9. **Breach sum** g (only with `ShowHullIntegrity`, else 0): Σ open amount (0…1) of the
   gaps connected to the hull **plus** those connected to each hull of the linked list
   (so the hull's own gaps count twice when it is linked), counting only gaps linked to
   exactly one hull (to the outside; this includes outer doors and hatches when open)
   and not hidden, ÷ (1 + linked list length). border := lerp(neutral, `gui.Red`
   245,105,105,255, min(g, 1)).
10. Hovered := hull hover allowed and the mouse-on component is this hull's frame. If
    hovered: tooltip (§9.6) at the border component's centre (for a linked group: the
    group bounding box centre).
11. Also hovered (for colouring only) when the mouse-on component is the frame of any
    hull in the linked list, or — while a report is being dragged (§9.7) — when the mouse
    is inside this frame's or a linked frame's mouse rectangle.
12. Hovered: border := lerp(border, White, 0.5), fill := hover. Else fill := neutral × 0.8
    (dry 15,178,107,163; wet 11,122,205,204).
13. The border component's outline colour := border; the frame's colour := fill.

A linked group shares one border component, so its outline colour is whatever the last
member processed in this update set; the original iterates a hash-ordered dictionary
(arbitrary but fixed order). Abyssal processes members in hull-list order (one of the
original's possible outcomes; §21).

### 9.2 How the colours look

Frames draw their tiled scan-line sprite in "state colour × (A/255)" (GL §4.5, §9.5): a
dry hull's fill 15,178,107,163 draws at alpha trunc(163 × 163 ÷ 255) = 104. A hovered
(or pressed) frame is in a non-`None` state whose style colour is opaque white, so it draws
white at full alpha regardless of the fill. Unpowered frames draw at alpha 2 (almost
invisible) with outlines at alpha 25. Outlines are drawn after the sprite with the outline
colour as is (standalone hulls: thickness 2; groups: the polygon of §6.4).

### 9.3 Doors and turrets

- Doors are always drawn in the door colour (open or closed are not distinguished); white
  while hovered. Their tooltip header is the item's display name (§9.6).
- Turret indicator (custom component, every draw): rotation := the turret's barrel
  rotation, remembered while the monitor has (cached) power and frozen otherwise; colour
  := unpowered without power, else `gui.Green` if the turret is actively used
  (`turrets.md`: has a user who used it within 1 s), else `DimGray`; with power and less
  than 0.1 s of unpaused time since it last fired: lerp(XNA `Orange` 255,165,0,255, that
  colour, elapsed ÷ 0.1). Sprite drawn at the component centre with its origin, that
  rotation, scale = side ÷ max(sprite w, sprite h).

### 9.4 Back layer (powered, hull status)

After the blueprint (§7.2), clipped to the map container, for each hull frame with a
record that is not distorted:

- **Water**: if water shown is not none: w := (`RequireWaterDetectors` ? water shown :
  the hull's **own** detector percentage — not the linked average) ÷ 100. If frame height
  × w > 1: fill the float rectangle (frame x, frame y + h × (1 − w), frame w, h × w) with
  water fill; unless w is (nearly) 1, draw a 1 px line in the water-line colour from
  (x, top + 1) to (right, top + 1) of that rectangle.
- **Oxygen**: if oxygen shown is not none: fill the whole frame rectangle with
  lerp(`gui.Red` × 0.5 = 245,105,105,127, `gui.Green` × 0.3 = 154,213,163,76, oxygen ÷
  100) (opaque fill colour as computed; drawn over the water).
- The hull frames (§9.2) are drawn later, over both.
- In electrical view these fills are skipped (the loop runs but draws nothing).

### 9.5 Front layer (powered, hull status, item in a sub, portable rule passes)

Clipped to the map container; in this order:

#### 9.5.1 Breach glows (with `ShowHullIntegrity`)

a := (sin(2π × blip phase) + 1.5) × 0.5, blip phase = §14 (cycles 0…1 s). For every gap
in the world: skip room-to-room gaps, unlinked gaps, gaps of another sub than the
**item's own** sub (docked subs' breaches are not shown), door gaps and hidden gaps. The
gap's rectangle scaled into the hull status container (without offset); the sprite
`UIGlowSolidCircular` (`UIAtlasGeneral.png` 508,898,121,120, origin centre) is drawn at
container top-left + rectangle centre, scaled to **twice** the rectangle size per axis,
colour = gradient(open; `HealthBarColorMedium` 255,165,0, `HealthBarColorLow` 255,0,0)
× a (alpha trunc(255 × a) clamped: pulses between 63 and 255, saturating for a > 1).

#### 9.5.2 Crew and order icons ("cards") per hull frame

- Every 3 s of HUD-update time (the timer runs only while the interface is updated and
  starts at 0, so the first refresh comes after 3 s of viewing): every record's card set
  is cleared; for each item of the item's sub and its connected subs that has an `IdCard`
  component whose team equals the sub's team and a current hull with a record: add the
  card to that hull's set.
- Drawn for every hull frame with a record (including distorted ones): the icon set =
  first the symbol and colour of every active crew order (crew manager, orders spec)
  whose target entity is this hull and that has a symbol sprite, then for each card whose
  owner job has an icon: the job's small icon and UI colour; duplicates (same sprite and
  colour) are kept once, in insertion order.
- Icon width s = map container width ÷ 24 (37.9 default, 19.7 alternative); each icon
  takes s + 8. n := how many icons fit: add (s + 8) while the running total + (s + 8) ≤
  frame width. Total := n × (s + 8) − 8 (if n > 0). Icons are drawn left to right
  starting at frame centre x − total ÷ 2, each centred vertically on the frame centre,
  scale s ÷ sprite width, colour × 0.8 (alpha only). Before drawing an icon other than
  the first, if its left edge + s + 8 exceeds the frame's right: draw the **overflow
  mark** and stop: text "+k" (k = icons not drawn; not localized) in `SubHeadingFont`,
  `TextColorNormal`, at (frame right − text width, frame top − text height ÷ 2), over the
  `IconOverflowIndicator` sprite (`CommandUIAtlas.png` 384,384,128,128) drawn white in the
  square (text position − 4, side max(text w, text h) + 8).

#### 9.5.3 "You are here"

For the hull frame(s) of the hull containing **the monitor item** (for a handheld: the
holder's position): the `YouAreHereCircle` sprite (`UIAtlasGeneral.png` 214,11,11,11)
scaled to a diameter of map container width ÷ 64 (14.2 default, 7.4 alternative), centred
on the item's world position mapped into that frame ((item − hull top-left) ÷ hull size ×
frame size, y flipped), colour `gui.Red` × 0.8.

### 9.6 Hull tooltip

- Set by a hover in §9.1 or §10: the tooltip frame's screen-space offset := the point;
  then, if its left edge is right of the map container's right edge, left := container
  right; if its top is below the container's bottom, top := container bottom; if its right
  edge exceeds the screen width it moves left by its width; if its bottom exceeds the
  screen height it moves up by its height. It is shown (and hidden again by the next HUD
  update unless something is still hovered).
- Hull lines:
  - header: the hull's display name (room name as a text key, falling back to the raw
    name; empty for unnamed hulls), default text colour;
  - line 1: `MiniMapHullBreach` in `gui.Red` when the breach sum > 0.1, else empty;
  - line 2: oxygen none → `MiniMapAirQualityUnavailable` in `gui.Red`; else
    "`MiniMapAirQuality`: N%" (punctuation rule, MI §1; N = round half to even of the
    value) in lerp(`gui.Red`, `LightGreen` 144,238,144, value ÷ 100);
  - line 3: water none → `MiniMapWaterLevelUnavailable` in `gui.Red`; else
    "`MiniMapWaterLevel`: N%" in lerp(`LightGreen`, `gui.Red`, value ÷ 100).
  The values are the **shown** values of §9.1 (linked averages), while the water fill uses
  the hull's own percentage.
- Lines without a colour use `TextColorNormal`.

### 9.7 Report buttons

- One button per order prefab that is a report (targets all characters, no required
  target), not hidden, has a symbol sprite and is not traitor-only (unless traitors are
  enabled), sorted by identifier. Vanilla: `reportbreach`, `reportbrokendevices`,
  `reportfire`, `reportintruders`, `requestfirstaid` (+ `reporttraitor` in traitor mode;
  `reportballastflora` is hidden).
- Button (no style, square, mouse rectangle not clamped to the parent): a hidden
  `OuterGlowCircular` child (never shown for these buttons) and an image of the order
  symbol, scaled to fit, flipped horizontally, colour = order colour, hover colour =
  lerp(order colour, White, 0.5). Tooltip (rich text): the order name in the order colour,
  new line, `draganddropreports`.
- Click (when orders can be issued — controlled character with character info and speech
  impediment < 100 — and no report is being dragged; the controlled character's sub must
  exist, be of its team and not a wreck): a report order without target is issued to
  everyone (crew manager; single player also reports the problem to the AI).
- Press starts a **drag** (crew manager): drag threshold = half the larger button side;
  after the mouse moves beyond it the order symbol is drawn at the cursor (32 px on the
  larger side × GUI scale, order colour); while dragging, hull frames under the mouse
  highlight (§9.1 step 11). On release after a drag (two frames later): the target hull =
  user data of the frame under the mouse (or its parent's); if none and the mouse is over
  any other visible focusable UI → nothing; else the hull at the mouse position in the
  world. The order is created for that hull with the highest manual priority. Released
  without a drag → plain click above. The created order then shows as a card on that hull
  (§9.5.2) while it is active (reports fade after their `fadeouttime`, 20 s vanilla).

---

## 10. Electrical view

Per HUD update, for each electrical POI with an icon:

- Removed item → icon hidden.
- Not in a sub or no cached power → colour and outline := electrical unpowered; no live
  power (or the POI frame hidden) → next.
- durability := trunc(condition ÷ (max condition ÷ max repair condition multiplier) ×
  100) (RP); colour := gradient(durability ÷ 100; `gui.Red`, `gui.Orange`, `gui.Green`,
  `gui.Green`).
- Hovered (the icon is the mouse-on component): tooltip (§9.6 placement) at the icon's
  centre: header = the item prefab's name; line 1 = for a power-transfer device (junction
  box, relay, …) `statusmonitor.junctionpower.tooltip` with `[amount]` = trunc(power of
  the grid on its first power connection) (0 without grid; the key
  `statusmonitor.junctioncurrent.tooltip` is the fallback when the first key is missing),
  else empty; line 2 = for a battery `statusmonitor.battery.tooltip` with `[amount]` =
  trunc(charge ÷ capacity × 100) (capacity incl. upgrades, PW), for a power-transfer
  device `statusmonitor.junctionload.tooltip` with `[amount]` and `[load]` = trunc(that
  grid's load), else empty; line 3 = `statusmonitor.durability.tooltip` with `[amount]` =
  durability, in the durability colour. Then colour := hover.
- Icon colour and outline colour := colour (the outline has thickness 0 and draws
  nothing).

Back layer: the blueprint (§7.2, zoomed). No hull frames exist in this map; no
"you are here".

---

## 11. Item finder

### 11.1 Search row and searching

- The search row is shown in this mode (bottom frame). Gaining focus: the set of
  **prefabs present** := the prefabs of all items visible to the finder (below).
- **Visible to the finder**: the item and the monitor are in subs; the portable rule
  passes; the item is on the monitor's sub (connected subs included, same team and type);
  not non-interactable, not hidden; has `Pickable`; not attached (`Holdable` attached);
  not a wire connected at either end; its container is not non-interactable, does not hide
  its inventory and allows access; not tagged as a traitor mission item.
- **Typing** (text changed): blips cleared, chosen prefab cleared; suggestions shown and
  positioned: size (text box width, frame height ÷ 2), top-left (text box x, text box y −
  that height); each entry visible iff its prefab (or one displayed as the same item) is
  in the present set and its name contains the text (both lower-cased); the first visible
  entry is selected (no scrolling); scroll to top.
- Keys while suggestions are visible: Down / Up select the next / previous entry (with
  the selection sound); Enter → choose the selected entry and drop focus.
- Choosing an entry (click or Enter): chosen prefab := it; the text := its name; drop
  focus (which hides the suggestions); search.
- Enter in the text box: search with the text.
- **Search**: without a chosen prefab, the first prefab (prefab order) whose name equals
  the text ignoring case; none → the text box flashes `gui.Red` (GL §4.5) and nothing
  else happens. Found items := items visible to the finder that are displayed as the same
  item as the prefab, skipping items inside a character inventory or inside an inventory
  of a hidden item (any level); an item inside a container chain is replaced by its
  **outermost** container (the first container whose own item is not in an inventory).
  Blip positions := centre of each found item's world rectangle scaled into the hull
  status container without offset (duplicates merged). Suggestions hidden. Blips are
  fixed at search time.
- "Displayed as the same item": same prefab, or same display name and the same preview
  sprite (inventory icon, else sprite: same texture path and source rectangle).

### 11.2 Suggestion entries (built once with the frame)

For every item prefab not hidden in menus, ordered by display name (ordinal string order —
the shipped client runs with invariant globalization), skipping prefabs displayed as the
same item as one already listed, and skipping (but still counting as listed) prefabs
without a preview sprite: an entry frame style `ListBoxElement`, relative (1, 0.25), user
data = prefab; inside a horizontal stretched layout group: the preview sprite image
(square, scale basis `BothHeight`, colour = prefab `InventoryIconColor`) and the name text
(limited to the text block width with "...", MI §2.8, re-limited on resize).

### 11.3 Drawing (back layer, powered)

- Blueprint at the zoom, tint alpha 127 (§7.2).
- **Blips** (clipped to the map container): the `PingCircle` sprite (`pingCircle.png`,
  origin centre) at the electrical map container's top-left + blip × zoom; scale =
  (hull status container width ÷ 4) ÷ sprite size × min(phase, 0.5); colour `gui.Red` ×
  (1 − clamp((phase − 0.25) × 2, 0, 1)) — each blip grows to an eighth of the container
  width in 0.5 s and fades out between 0.25 s and 0.75 s of each 1 s cycle (§14).
- **You are here** (controlled character): position = electrical map container top-left
  + (character position scaled into the hull status container without offset) × zoom;
  `YouAreHereCircle` drawn twice with its origin: Black at scale 0.6 × zoom, then
  `gui.Green` at 0.5 × zoom (sprite scale, not tied to the container size).

---

## 12. Zoom and pan (electrical view and item finder)

- Zoom z in [0.5, 10], default 1; pan offset (px) default (0, 0).
- Wheel: when the mode is not hull status and the mouse is on the scissor component or a
  descendant (GL §6): z' := clamp(z + wheel delta ÷ 1000 × z, 0.5, 10) (wheel delta = the
  framework's wheel value change, 120 per notch → ×1.12 per notch up, ×0.88 down);
  offset × (z' ÷ z); re-apply when z' differs from z (nearly-equal test); z := z'.
- Drag: a primary press while the mouse is on the scissor or a descendant, mode not hull
  status, records the start point; while the start point exists, once the squared distance
  from it exceeds int(64 × GUI scale) (8 px at scale 1; at other scales the threshold is
  √(64 × scale) — quirk) or a drag is already running: offset += this frame's mouse
  movement, re-apply, dragging. Releasing the primary button ends it.
- Re-apply: zoom container local scale := z (its descendants are rescaled, GL §2.2), its
  absolute offset := offset (truncated). Hull status ignores both (its map is outside the
  zoom container), but the blueprint is still centred on the zoom container's centre.
- The scissor clips drawing of its content to the map container rectangle and clamps the
  mouse rectangles of its content's descendants to their parents' (GL §6), so icons
  outside the visible area cannot be hovered.

---

## 13. Unpowered, broken, outside a sub

### 13.1 No power

- Back layer: the blueprint still draws (§7.2); nothing else.
- Hull frames, borders, doors and icons take their unpowered colours (§9.1, §10); turret
  indicators freeze and turn unpowered; no water, oxygen, breaches, cards, tooltips or
  blips. Mode buttons, report buttons and the search box still work.
- Front layer: the text `SteeringNoPowerTip` ("WARNING: Insufficient power") in
  `SubHeadingFont`, colour `gui.Orange` × |sin(total time)| (skipped entirely when that
  alpha is 0), on a background Black × 0.8 the size of the text measured in
  `SubHeadingFont`, placed at the **frame** centre − (text size measured in the default
  `Font`) ÷ 2 — so the text is centred by the wrong font's size (quirk).

### 13.2 Damaged and broken

- Below the repair threshold: hull records randomly distort (§3.5); fully broken (0 %)
  → every record distorted on its next roll (d = 1), and the monitor loses power anyway
  (§3.1).
- The repair and connection-panel interfaces (screwdriver) replace the map while a tool
  is equipped (their `hudpriority` 10, INT §14.2).

### 13.3 Not in a sub / portable rule fails

Every HUD update the map container is emptied and the displayed subs forgotten; the back
layer draws nothing; the front layer draws only the no-power text when unpowered. The
frame with its mode buttons and empty bottom rows stays.

---

## 14. Order, rates and timers

| What | When |
|---|---|
| Has-power cache, `OnActive` effects | item update (server and client), every tick |
| Signal input (§3.3) | when signals arrive (item update), client only |
| Stale reset (§3.4) | HUD update, once per wall-clock second |
| Card scan (§9.5.2) | HUD update, every 3 s of viewing |
| Distortion rolls (§3.5) | HUD update, each record every 1–10 s |
| Refresh check, mode work, colours, tooltips | every HUD update |
| Blip phase | HUD update: if phase > 1 → 0; then phase += Δt |
| Drawing | every frame: frame background → drag handle → back layer → map (scissor + electrical map, hull status map) → mode buttons → bottom rows → front layer; then the hull tooltip and suggestions above |

Only the HUD update and drawing run while the interface is open; nothing of §3.4–§3.5 or
§9 runs otherwise (records keep their last values).

---

## 15. Texts (install keys; all present in English and 12–13 other languages)

`SteeringNoPowerTip`, `StatusMonitorButton.HullStatus.Tooltip` ("General status"),
`StatusMonitorButton.ElectricalView.Tooltip`, `StatusMonitorButton.ItemFinder.Tooltip`,
`MiniMapHullBreach`, `MiniMapAirQuality`, `MiniMapAirQualityUnavailable`,
`MiniMapWaterLevel`, `MiniMapWaterLevelUnavailable`, `statusmonitor.battery.tooltip`
(`[amount]`), `statusmonitor.junctionpower.tooltip`, `statusmonitor.junctioncurrent.tooltip`
(fallback), `statusmonitor.junctionload.tooltip` (`[amount]`, `[load]`),
`statusmonitor.durability.tooltip`, `draganddropreports`, order names (`OrderName.*`
through the order prefabs), room names (`roomname.*`), item names, `ItemMsgInteractSelect`.
The overflow mark "+k" is not localized.

## 16. Sounds

- UI (GL §12): `Select` for mode-button and report-button clicks, for the suggestion list
  (an entry clicked or moved to with Up/Down) and for the search box gaining focus by a
  click; refused frame drop `PickItemFail` (MI §2.2). Nothing else (hover, zoom, pan,
  tooltips, mode changes by the default rule) makes a sound.
- World: none from the mini map. The `statusmonitor`'s `<poweronsound>` never plays
  (§3.2). Repair and rewiring sounds belong to `Repairable`/`ConnectionPanel`
  (`repair.md` §9, wiring spec). No alarm or warning sound accompanies breaches or
  flooding on the monitor.

---

## 17. Power distributor interface (`PowerDistributor`)

Simulation (groups, ratios, input draw, outputs, signals, saving): PW §9. Here: the
interface, its bindings and its network events.

Sources: `S/`, `C/`, `V/Items/Components/Power/PowerDistributor.cs`,
`C/Items/Components/Power/PowerTransfer.cs` (shared junction-box part),
`C/GUI/GUI.cs` (digital display, indicator light), `C/GUI/GUIListBox.cs`,
`C/GUI/GUIScrollBar.cs`, `S/Networking/Primitives/Message/Message.cs` (ranged integers,
strings), `Libraries/Lidgren.Network/NetUtility.cs` (bits for a range; MIT); install
`Content/Items/Electricity/poweritems.xml`, all vanilla `.sub` files.

### 17.1 Vanilla use

- Only `powerdistributor` (tag `junctionbox`, `GrabWhenSelected`, links to `reactor`):
  `<GuiFrame relativesize="0.2,0.5" minsize="450,250" anchor="Center" style="ItemUI"/>`,
  `canbeoverloaded`, `ZapSoundTag="zap_buzz"`, message `ItemMsgInteractSelect`. Components
  in order: `PowerDistributor`, two `LightComponent`s (not in-game editable), connection
  panel and repair (`hudpriority` 10) — five components (component index = 3 bits).
- In subs: Herja (outputs 0–5 wired) and Wallaby (all 8 wired), the `NewIapetus` outpost,
  four Home & Harbor subs. Saved group names are mostly text keys (`label.engine`,
  `powergroup.lifesupport`, `roomname.ballast`, …) or plain strings; all saved ratios 1.
- Default group name: the text `groupx` with `[num]` = 1-based index, **resolved in the
  current language when the group is created** and stored as that plain string. Display
  name = the stored name as a text key, falling back to the raw name.
- Ratio setter: NaN/∞ ignored, clamp to [0, 1], round(value ÷ 0.05) half to even × 0.05
  (f32; k = 9, 13, 18 save as `0.45000002`, `0.65000004`, `0.90000004`). Display ratio =
  round half to even(ratio × 100). Signal-driven ratio changes are not networked (each side
  runs the signal).

### 17.2 Element tree

The whole tree is rebuilt on resolution change (power-transfer family, MI §2.7); group
data survive.

1. **Content**: vertical layout group, size frame − margin, `Center`, offset (0, 3),
   stretch.
   1. **Junction-box part**: unstyled frame, relative (1, 0), min height 125, not
      focusable, holding exactly MI §10.2's lights and power/load displays, bound as MI
      §10.3 for a junction box whose first power connection is `power_in` (input grid power,
      load and voltage).
   2. **Group list**: list box (default style, padding 5), relative (1, 1), **disabled**
      (items never highlight or select; wheel and scroll bar work). Item 0: the
      **no-connections text** (relative (0.8, 0), `Center`, `powerdistributor.noconnections`,
      wrapping, height from the text at creation, hidden). Then per group: group frame and
      divider.
2. Per group (built when the group is created):
   - **group frame**: unstyled, relative (1, 0.25) of the list content, min height 130;
   - **group content**: unstyled, absolute size = group frame − (10, 10) at creation,
     `Center` (keeps that proportion afterwards);
   - **name row**: horizontal stretch group (0.65, 0.33) `TopLeft`, child anchor
     `CenterLeft`; right after the load display exists its width is set to
     int(content w − load display w + load label w − (measured width of the load label text
     in `Font` + 20)) (height kept); children: **pen icon** (button `TextBoxIcon`, 0.75 with
     scale basis `BothHeight`, cursor I-beam, click focuses the name box) and **name box**
     (text box 1 × 1, style `GUITextBoxNoStyle`, `SubHeadingFont`, max 32 characters, clip,
     no forced upper case; text = display name, raw name in the sub editor);
   - **load display**: digital display (MI §2.8) (0.35, 0.33) `TopRight`, offset (5, 0),
     left label `PowerTransferLoadLabel` in `Font`, unit `kilowatt`, tooltip
     `PowerTransferTipLoad`; value = round half to even(group load);
   - **ratio slider**: scroll bar (1, 0.33) `Center`, style `DeviceSlider`, bar size 0.15,
     step 0.05, knob forced square (max size = bar height);
   - **ratio display**: digital display (0.2, 0.33) `BottomLeft`, no left label, unit `%`
     (literal), no tooltip; value = display ratio;
   - **supply display**: digital display (0.35, 0.33) `BottomRight`, offset (5, 0), left
     label `powerdistributor.supplylabel` in `Font`, unit `kilowatt`, tooltip
     `PowerTransferTipPower`; value = `err` (literal) when the group's output is on the input
     grid, else round half to even(the group's output, PW §9);
   - the three unit labels normalized together (MI §2.8);
   - **divider**: frame `HorizontalLine` (2 px), relative (1, 0) of the list content.

### 17.3 Rectangles (1920×1080)

- Frame (735, 270, 450, 540) (0.2 × 1920 = 384 → min 450); drag icon (735, 277, 450, 14);
  settings (740, 275, 22, 22). Content (760, 301, 400, 484): stretch gives the junction-box
  part (760, 301, 400, 125) (its min) and the list (760, 426, 400, 359). Junction-box part
  as MI §10.4 inside (760, 301, 400, 125): lights (760, 301/343/385, 160, 42) ±1, text
  column (928, 301, 232, 125), displays (928, 301, 232, 62) and (928, 364, 232, 62).
- **Creation-time sizes** (the groups are built before the first layout, while the new list
  still shows its scroll bar): list content (365, 474) → group frame (365, 130), group
  content (355, 120) = relative (0.9726027, 0.9230769) of the frame; name row width =
  260 − w, w = the measured width of the localized "Load" in `Font` (from our font module;
  about 31 px in English → 229); load display width trunc(355 × 0.35) = 124.
- Steady state (scroll 0), n visible groups: list length n × 130 + (n − 1) × 2.
  n ≤ 2: no scroll bar, list content (765, 431, 390, 349), group content width
  trunc(390 × 0.9726027) = 379. n ≥ 3 (Herja, Wallaby): scroll bar (1130, 431, 25, 349),
  content (765, 431, 365, 349), group content 355 wide.
  Group j: frame (765, 431 + 132 j, W, 130), divider below it (2 px), content (cx, frame y +
  5, cw, 120) with cx = 770 (cw 355) or 771 (cw 379). Inside: name row (cx, cy, wn, 39)
  (wn = 260 − w, or trunc(379 × wn ÷ 355) when cw = 379), pen icon 29 × 29 at (cx, cy + 5),
  name box the rest of the row; load display (cx + cw − lw − 5, cy, lw, 39), lw = 124 / 132;
  slider (cx, cy + 41, cw, 39), knob 35 × 35 at (cx + 4 + trunc(ratio × (cw − 43)), cy + 43);
  ratio display (cx, cy + 81, 71 / 75, 39); supply display (cx + cw − lw − 5, cy + 81, lw,
  39). Herja group 1: frame (765, 431, 365, 130), content (770, 436, 355, 120), knob at
  ratio 1 (1086, 479, 35, 35), divider (765, 561, 365, 2), group 2 frame (765, 563, 365,
  130); scroll ranges 790 (Herja) and 1054 (Wallaby).
- With no wired output only the no-connections text shows: created (292, h0) (h0 = its
  wrapped height at width 272), later (312, trunc(349 × h0 ÷ 474)) centred in the content
  at x 804 (the text is drawn vertically centred and may overflow).
- When the language changes, the name row is resized again with the then-current sizes
  (different result; reproduce).

### 17.4 Bindings and input

- HUD update, per group in order: visible := its power-out has a wire; divider visible :=
  visible and the group is not the last group whose frame is visible **as known during this
  loop** (later groups' visibility is last frame's — one-frame lag when wiring changes).
  Then the no-connections text := no group visible; on a language change the unit labels
  are re-normalized and the name row re-sized; then the junction-box part (MI §10.3).
- **Name editing**: pen-icon click (`Select`) or a click in the box focuses it; on gaining
  focus the text becomes the **raw** stored name. While focused (always in the sub editor)
  the box tooltip is `StringPropertyTranslate` (`[translation]`) when the text is a key,
  else `StringPropertyCannotTranslate` (`[tag]`). Enter or clicking elsewhere drops focus:
  name := the text (even empty or unchanged), caret to 0, the box shows the display name;
  a multiplayer client always sends a name event. A name change from elsewhere replaces the
  box text immediately (even while someone types).
- **Ratio slider** (GL §10.6; track click moves by one knob length): each move gives a
  stepped value; if within 1e-4 of the ratio nothing happens; else ratio := value, and a
  multiplayer client sends a ratio event and starts the 1 s correction delay (MI §2.8). No
  keyboard control. External ratio changes move the slider.
- Sounds: `Select` on slider press, pen-icon click and name-box focus. World: the
  overvoltage zap (`zap_buzz`, PW §7) and the repair/connection-panel sounds of their
  components.

### 17.5 Network (component state event, both directions)

Item event type 0 (4 bits), component index (ranged over the item's components), then:
event kind 1 bit (0 name, 1 ratio); group index ranged 0…groups − 1 (a range of one value
still takes 1 bit); name: string (variable-length byte count, 7 bits per byte with a
continuation bit, then UTF-8; not byte-aligned), the reader keeps the first 32 UTF-16 code
units; ratio: ranged 0…20 (5 bits) = round half to even(ratio ÷ 0.05).
Server on a client event: if the client's character can access the item, apply (ratio
through the setter; ratio changes are logged as item interaction "<character> changed
supply ratio of power group "<name>" to "<ratio>""; names are not logged); **always** echo
the group's current state to all clients. Client receive: during its correction delay the
message is stored and applied later; else applied (name echoes never start a delay). Group
data of mid-round joiners come with the item's spawn data (networking spec).

---

## 18. Button terminal interface (`ButtonTerminal`)

Signals, activation and the client/server signal flow: SC §25.2, `signals.md` §14. Here:
the interface.

Sources: `S/`, `C/`, `V/Items/Components/Signal/ButtonTerminal.cs`,
`S/AchievementManager.cs` (button-terminal hook), `C/Items/Components/ItemContainer.cs`
(frame-less container drawn into a target), `C/Items/ItemInventory.cs`; install
`Content/Items/Alien/alienitems.xml`, ruin and outpost module `.sub` files.

### 18.1 Vanilla use

- `alienterminal_new` (buttons `alienbuttonblue` and `alienbuttonred`, both `Signal="1"`;
  `activatingitems="smallalienartifact"` = tag → `alientrinket1…3`;
  `<GuiFrame relativesize="0.25,0.2" style="ItemUI" anchor="Center"/>`); `alienterminal2`
  (variant: green and red buttons); legacy `alienterminal` (no signals; in no sub).
  Components in order: `ButtonTerminal`, `ItemContainer` (capacity 1, hides items,
  `allowuioverlap`), `ConnectionPanel` (locked; `signal_out2` breaks the terminal through a
  connection status effect; `shutdown` input), two lights.
- Placed only in alien ruin modules and the PvP ruin outpost (`alienterminal_new` 41 times
  in 18 files, `alienterminal2` 30 in 11), never in player subs; every instance saves
  `Signals="1;1"`.
- Buttons = `TerminalButton` children **with** a `style` attribute (others ignored; none →
  error, no buttons). Exactly one item container is required, else error and the component
  stays inactive (no `state_out`, no indicator updates).

### 18.2 Element tree (built once; not rebuilt on resolution change, where only the
container's inventory target is re-assigned; no item frame margin)

1. **Padded area**: horizontal stretch group (0.9, 0.8) `Center`, child anchor
   `CenterLeft`, relative spacing 0.08. With B buttons: x = 1 ÷ (1 + B), y = min(x × area
   width ÷ area height, 0.5), computed once at creation.
   1. **Container section** (unstyled, (x, 1)) holding the **slot** (unstyled, (1, y),
      `Center`) with the **holder** (unstyled, (1, 1.2), `BottomCenter`) — the target
      rectangle of the item container's inventory (IH §3.1; drawn inside the terminal frame,
      no black background) — and the **indicator** (image (0.5, 0.5 × (1 − y)),
      `BottomCenter`, style `IndicatorLightRed`, scaled to fit).
   2. **Buttons** i = 0…B−1: unstyled button (x, y) holding an image 1 × 1 with the
      button's style (scaled to fit; the button passes its state to the image).

### 18.3 Rectangles (1920×1080, B = 2)

Frame (720, 432, 480, 216); drag icon (720, 439, 480, 14); settings (725, 437, 22, 22).
Padded area (744, 454, 432, 172); x = 1/3, y = 0.5. Stretch: F = 432 ÷ 501.12; sections 124
wide at x offsets 0, 154, 308. Container section (744, 454, 124, 172); slot (744, 497, 124,
86); holder (744, 480, 124, 103); indicator (775, 583, 62, 43) (sprite 95 × 95 drawn 43 × 43
at (784, 583)); button 0 (898, 497, 124, 86), button 1 (1052, 497, 124, 86) (button sprites
86 × 86 at x 917 and 1071). Inventory slot (IH §3.1, one slot, inventory scale 0.8):
(770, 504, 72, 72) after squaring; interact rectangle (747, 490, 116, 98) — ±1.

### 18.4 Per frame, input, sounds

- When added to the GUI update list: buttons (and their images) enabled := activated
  (disabled images draw in the style's disabled colour 128,128,128). With a container:
  contained := it holds an item; if contained, the indicator style := `IndicatorLightGreen`
  when activated else `IndicatorLightRed` (only when different); the indicator's forced
  state := selected if contained else none (lit only with an item; both styles share the
  unlit sprite, so the last style simply stays after removal).
- Click on an enabled button: `Select`; single player → send signal i at once (sender = the
  controlled character); multiplayer client → only a client event (the echo sends).
  Sending through the red button breaks `alienterminal`/`alienterminal_new` (connection
  effect) and, with a sender and not on a multiplayer client, unlocks the achievement
  `ancientnovelty`.
- Slot: ordinary inventory input. Prompt `ItemMsgInteractSelect`. World sound on breaking:
  `HitMetal5.ogg` (status effect).
- Network: item event type 0, component index, button index ranged 0…signals − 1. Server:
  no access or not activated → nothing (no echo); else send the signal (sender = the
  client's character), log "<character> sent a signal "<signal>" from <item>", echo the
  index; clients send the signal on the echo without checks and without sender.

---

## 19. In-game property editor ("editing HUD")

Sources: `C/Items/Item.cs` (editor creation, update, HUD list), `S/Items/Item.cs`
(in-game editable test, property lists, change-property read/write, access),
`V/Items/Item.cs`, `S/Items/ItemEventData.cs`, `C/Map/MapEntity.cs` (shared editor,
positioning), `C/Serialization/SerializableEntityEditor.cs`,
`S/Serialization/Editable/Editable.cs`, `.../ConditionallyEditable.cs`,
`S/Serialization/SerializableProperty/SerializableProperty.cs`,
`S/Items/Components/ItemComponent.cs` (`AllowInGameEditing`, attribute loading),
`S/Items/Components/NameTag.cs`, `S/Items/Components/Machines/Controller.cs`,
`S/Items/Components/Signal/*.cs`, `V/Characters/Character.cs` (`SyncInGameEditables`),
`C/GUI/GUINumberInput.cs`, `C/GUI/GUIDropDown.cs`; install `Content/Items/**`,
`Content/Texts/English/*`, all vanilla `.sub` files.

### 19.1 When it shows

- A property is **in-game editable** when marked so in code (options: max length, decimal
  count (default 1), int/float min and max, force plus/minus buttons, value step, fallback
  text tag, vector component labels, read-only), or conditionally editable with
  "only in editors" off and its condition true: Controller `Output` (the item has a
  connection panel), `FalseOutput` (also toggle mode), Wifi `LinkToChat` (single player, or
  the server allows linking wifi to chat). (`LockGuiFramePosition`/`GuiFrameOffset` are
  conditional on "status effects and network only" — never shown.)
- The item **has in-game editable properties** (computed once, cached) when the item itself
  has one (none in vanilla) or a component with `AllowInGameEditing` has one.
  `AllowInGameEditing` defaults to true and is not saved, but a sub's component attribute
  still sets it on load: older subs (Humpback, Azimuth, Barsuk, Camel, Dugong, Herja,
  Typhon, Wallaby, R-29) saved `False` on their door/hatch button lights, turning editing
  off for those instances. `NameTag` forces it on.
- Shown (client, game screen, HUD update of the controlled character's selected item and
  equipped items) when the item has such properties and it is the selected item (INT §6:
  any selectable component, e.g. a logic component selected with the Select key, or the
  connection panel opened with a screwdriver) or is "editable when equipped" (only
  `NameTag`). It is added to the GUI update list **before** the item's component frames
  (they draw over it).
- One editor exists at a time (shared); it is rebuilt when missing or built for another
  item, and kept (not updated, not drawn) after deselection. Two qualifying items in one
  frame (selected logic item + equipped name tag) rebuild it every frame, alternating.

Vanilla items (property lists and per-sub counts: the scan tables of the research notes;
summary): arithmetic components (`ClampMax`, `ClampMin`, `TimeFrame`), boolean operators
(`TimeFrame`, `Output`, `FalseOutput`), equals/greater (+ `Value1`, `Value2`), concat
(`Separator`), (de)multiplexer (`SelectedConnection`, `WrapAround`,
`SkipEmptyConnections`), memory (`Value`), motion detector (`Target`, `IgnoreDead`,
`RangeX`, `RangeY`, `DetectOffset`, `Output`, `FalseOutput`, `MinimumVelocity`), not
(`ContinuousOutput`), oscillator (`OutputType`, `Frequency`), regex (`Output`,
`UseCaptureGroup`, `OutputEmptyCaptureGroup`, `FalseOutput`, `ContinuousOutput`,
`Expression`), relay (`IsOn`), signal check (`Output`, `FalseOutput`, `TargetSignal`),
smoke and water detectors (`Output`, `FalseOutput`), delay (`Delay`,
`ResetWhenSignalReceived`, `ResetWhenDifferentSignalReceived`), colour (`UseHSV`),
trigonometric (`UseRadians`), power (`Exponent`), modulo (`Modulus`), wifi (`Channel`,
`LinkToChat`), light components, alarm buzzer, emergency siren, lamps and fixed lights,
text displays (`LightColor`), button (`Output`, `FalseOutput`, `LightColor`), lever,
switch, valve (`Output`, `FalseOutput`), doors/hatches with buttons (two `LightColor`),
pet name tag (`WrittenName`, when equipped). Terminals' `WelcomeMessage` is editable in code
but every vanilla terminal turns `AllowInGameEditing` off. Humpback has emergency lights
(19), water detectors (10), motion detectors (8), light components (11), text displays (7),
relays (5), sirens (4) and logic components among them.

### 19.2 Labels and tooltips

- Tag = `<declaring class>.<property>`. Label = the first existing text of `<tag>`,
  `sp.<tag>.name`; else the fallback text tag's text; else `<property>`,
  `sp.<property>.name`; else the property name split before capitals ("Selected
  Connection" — `SelectedConnection` has no key).
- Tooltip = `sp.<tag>.description`, overridden by `<entity class>.<property>.description`
  / `sp.<entity class>.<property>.description` when the entity's class differs and such a
  text exists; if still empty: `<tag>.description`, `<tag>.tooltip`,
  `<property>.description`, `sp.<property>.description`; else the property's built-in
  description.
- Enum dropdown entries show raw enum names (oscillator `Pulse, Sawtooth, Sine, Square,
  Triangle`; motion detector target flags `Human, Monster, Wall, Pet, Submarine,
  Outpost`).

### 19.3 Frame, list and editors

- **Frame**: style `GUIFrame`, relative (0.3, 0.25) of the canvas, `CenterRight`, min
  width 400 → (576, 270) at creation; no drag handle.
- **List**: list box (0.95, 0.8) `Center`, **no style** (no background, no padding), item
  spacing int(25 × GUI scale), does not take keyboard focus.
- **Item editor** first: only its title (text block, fixed size (list content width at
  creation, element height), item display name, `LargeFont`, white; its style background
  is not drawn).
- Per component (component order) that allows in-game editing and has an editable
  property: a divider (`HorizontalLine`, (1, 0.02) → 2 px) and a **component editor**
  (no title). Each editor's layout group (absolute spacing 5) gets colour Black × 0.7,
  which, being unstyled, draws a filled rectangle behind the editor (GL §4.5).
- Element height h = max(int(24 × GUI scale), `GUITickBox` height, `GUITextBox` height,
  `GUINumberInput` height) = 30. Editor height = Σ rows + 5 × (rows − 1). Rows are fixed
  at the list content width at creation: (0.95 × 576 = 547) − 25 (the new list shows its
  scroll bar) = **522**.
- Property order: as enumerated from the component's type (declaration order, derived
  class first), filtered.
- **Placement** (once after building): content = Σ (item height + 25); every list item's
  height is fixed; frame height := clamp(content + 40, 50, M), M = lower inventory area top
  − crew area bottom − 10 (= 969 − 638 − 10 = 321 with the default inventory layout,
  `character-hud.md` §2.2); list height := frame height − 40; frame anchored `TopRight` at
  offset (0, affliction area top − frame height − int(10 × GUI scale)) = bottom at y 849.
  The scroll bar shows only when the height was capped.
- Then it joins the active-HUD layout's move list (MI §2.4) when it belongs to the selected
  item (not for name tags).

### 19.4 Fields

Labels: text block, `SmallFont`, default text-block style, left-aligned, tooltip as §19.2.

- **bool**: tick box (522, h) with the label; toggle → apply; if the property reads back
  different, the box is reset and flashes red.
- **int**: row (522, max(h, 26)); label 0.5; number input 0.5 `TopRight` (integer, min/max
  from the options, plus/minus shown, step = value step if > 0 else 1).
- **float**: as int, decimals = decimal count, plus/minus shown when forced or when both
  limits are finite (vanilla: `Delay` 0…60, `ClampMax`/`ClampMin` ±999999); button step
  without a value step: v = min + 1 % of (max − min) (sic: min added), rounded to
  int(lerp(3, 0, clamp((range − 10) ÷ 990, 0, 1))) decimals, clamped to [0.1, 1000] (Delay
  0.6, ClampMax/Min 0.1); text in fixed-point invariant format.
- **enum**: row (522, h); label 0.5; dropdown 0.5 (`TopRight`), list height h × clamp(value
  count, 2, 10). **Flags enum**: multi-select with the power-of-two values only, at least
  one kept selected; applies the joined names ("Human, Monster").
- **string** / identifier: fixed (522, h) row: label 0.5 + text box 0.5 (default style,
  pen icon) — or 0.4 + a `...` button (0.1, `GUIButtonSmall`) for properties with a
  translation tag (only `WelcomeMessage`, off in vanilla); max length from the options
  (name tag 32); applies on Enter and on losing focus, then re-reads the property and
  flashes green for 1 s.
- **Colour** (`LightColor`): row (522, max(h, 26)); label (0.2, 1) min (80, 26), cut with
  "..." to its width, tooltip = label + newline + tooltip; a black unstyled frame (0.04, 1)
  at offset (label width, 0) holding a preview button (0.8, 0.9, centred, the current
  colour); a horizontal stretch group (relative spacing 0.001, child anchor `CenterRight`,
  width max((row − label − preview) ÷ row, 0.5), `TopRight`) of four channel groups created
  A, B, G, R (so R is leftmost), each (0.18, 1): centred letter label (0.2, min width 15) and
  an integer number input 0…255 (0.7, `CenterRight`). A change replaces that channel of the
  current colour and applies.
- **Vector2** (`DetectOffset`): label 0.5; group 0.5 `TopRight` (spacing 0.05) of two
  elements (0.45, 1) created Y then X: letter label (0.3) and a float number input (0.7).
- **Number input** (supplementing `campaign-setup.md` §5.4): button column of relative width
  clamp(height ÷ width at creation, 0.1, 0.25) on the right with `PlusButton` and
  `MinusButton` styles (top/bottom halves); text box `GUITextBoxNoIcon`, centred, clipped.
  Every keystroke parses (empty or "-" → 0, invalid keeps the previous) and reports a
  change **immediately** (the editor applies and sends per keystroke); clamping and
  reformatting on Enter/unfocus. Plus/minus: sounds `Increase`/`Decrease`, repeat while held
  after 0.5 s, disabled at the range ends. Float fields re-read the property after
  Enter/unfocus/buttons and correct themselves if the setter changed the value.

### 19.5 Applying, refreshing, network

- Apply: refused when editing is locked, the entity removed or the field read-only; else
  set the property (strings parsed by type). Multiplayer client: a **change-property** item
  event for (property, owner = item or component), and the item's refresh timer := 1 s.
- Refresh: the timer counts down in each HUD update unless a text box in the editor has
  focus; at ≤ 0 every field not being edited (focused boxes, open dropdowns excluded; tick
  boxes always) reloads from its property; timer := 1 s. Remote changes therefore appear
  within 1 s.
- Wire format (item event type 3): property list L — client → server: all conditionally
  editable and in-game editable properties (conditions ignored); server → client: all
  editable properties — each = the item's own, then each component's in order. If L has more
  than one entry, the property name (string) is written (the reader always reads one;
  vanilla items always have several). Value by type: string/identifier string; float 32-bit;
  int Int32; bool 1 bit; colour 4 bytes RGBA; Vector2/3/4 floats; point 2 Int32; rectangle
  4 Int32; enum Int32; string array Int32 count + strings.
- The reader takes the **first** entry of L with that name, so on items with two components
  of the same type (doors with two button lights) editing the second light's colour changes
  the **first** light on the server and other clients, while the editing client keeps its
  local change — reproduce (desync quirk).
- Server: refuses components with `AllowInGameEditing` false; access: items in a circuit box
  the client can access → allowed unless the box is locked; else the client's character
  must be able to interact with the item; conditional properties must pass; strings cut to
  the max length; then applied through the setter. A log line "<character> set the value
  "<property>" of the item "<name>" to "<value>"" is written 1 s after the last change
  (wiring log for `logic`-tagged items, else item interaction). The server **always** echoes
  a change-property event with the current value to every client. Clients apply echoes
  without checks. The same event carries frame offsets (MI §2.2), the radio channel from the
  chat box and item tags (their specs).
- Sounds: UI only — `TickBox`, `Increase`/`Decrease`, `Select` (text box focus, dropdown and
  list, `...` button). Keyboard: typing, Enter applies; the wheel scrolls the list.

### 19.6 Rectangles (1920×1080, default inventory layout)

Frame x 1344, width 576; list x 1359, width 547 (scroll bar hidden after the first update
unless capped); title and rows 522 wide.

- **Delay component**: content 55 + 27 + 125 = 207 → frame (1344, 602, 576, 247), list
  (1359, 622, 547, 207); title (1359, 622, 522, 30); divider (1359, 677, 547, 2); component
  editor (1359, 704, 547, 100); Delay row (1359, 704, 522, 30): label (1359, 704, 261, 30),
  number input (1620, 704, 261, 30) → text box (1620, 704, 231, 30), plus (1851, 704, 30,
  15), minus (1851, 719, 30, 15); tick boxes (1359, 739, 522, 30), (1359, 774, 522, 30).
- **Lamp** (screwdriver, one `LightColor`): frame (1344, 672, 576, 177), list (1359, 692,
  547, 137); colour row (1359, 774, 522, 30): label (1359, 774, 104, 30), preview back
  (1463, 774, 20, 30), preview (1465, 775, 16, 27), channel group (1483, 774, 398, 30) with
  channel elements 100 wide at x 1781 (A), 1681 (B), 1581 (G), 1481 (R — overlapping the
  preview back by 2 px); in each: letter 23 wide, number input 79 wide (text 60, buttons 20).
- **Motion detector** (8 rows, capped): frame (1344, 528, 576, 321), list (1359, 548, 547,
  281) with scroll bar (1881, 548, 25, 281); rows at y 630 + 35 k; scroll range 382.
- ±1 from stretch rounding.

---

## 20. Worked examples (Humpback, default layout unless stated, W × H = 4662 × 1236)

Scale: x 819 ÷ 4662 = 0.17567 px per world px, y 217 ÷ 1236 = 0.17557.

### 20.1 A flooding hull

Hull 558 (`roomname.electrical`, world 592 × 208, not linked, not wet), monitor powered,
hull status, water percentage 40 (water volume ÷ width > 1, ceil(40.0) = 40).

- Frame size: trunc(819 × (592 ÷ 4662)) = 104 by trunc(217 × (208 ÷ 1236)) = 36.
- Water: w = 0.4 (own percentage; `RequireWaterDetectors` false); 36 × 0.4 = 14.4 > 1 →
  fill (x, y + 21.6, 104, 14.4) in 17,173,179,127; line from (x, y + 22.6) to (x + 104,
  y + 22.6), 1 px, 173,216,230,127.
- No oxygen tint: Humpback has `RequireOxygenDetectors` true and nothing on
  `oxygen_data_in` → oxygen none.
- Frame: fill 15,178,107,163 (drawn at alpha 104), border 2 px 15,178,107,204.
- Hover: tooltip at the frame centre, header "Electrical", line 1 empty, line 2 "Air
  quality data not available" (245,105,105), line 3 "Water level: 40%" in
  lerp(LightGreen, `gui.Red`, 0.4) = (184, 184, 128, 255); frame white, border
  lerp(neutral, White, 0.5) = (135, 216, 181, 229).

### 20.2 A fire

The monitor has no fire display. On a sub with `RequireOxygenDetectors` false (e.g.
Azimuth), a fire consuming oxygen (`fire.md`) lowers the shown oxygen; at 60 %: tint
lerp((245,105,105,127), (154,213,163,76), 0.6) = (190, 169, 139, 96) over the frame;
tooltip "Air quality: 60%" in (184, 184, 128). If someone drags the **Report Fire**
button onto the hull, the `reportfire` symbol appears as a card in colour 255,120,0 with
alpha trunc(200 × 0.8) = 160, centred on the frame (§9.5.2), for the order's 20 s
lifetime (cards refresh with the crew manager's active orders every draw; the ID-card
part every 3 s). On Humpback nothing changes on the map until water or a breach follows.

### 20.3 A breach

A wall of hull 558 takes damage; a breach gap opens to the outside with open amount 0.6
(WD §6.6), linked to hull 558 only.

- Breach sum g = 0.6 ÷ (1 + 0) = 0.6 → border lerp((15,178,107,204), (245,105,105,255),
  0.6) = (153, 134, 105, 234); tooltip line 1 "Hull breach" (g > 0.1).
- Glow: a vertical gap of world 16 × 96 becomes 2.81 × 16.86 px; the glow sprite is drawn
  centred on it at 5.62 × 33.71 px, colour gradient(0.6) = (255, 66, 0) with alpha
  pulsing between 63 and 255 once per second.
- Inflow raises the water fill as in §20.1 (from the hull's own percentage).

Linked variant (group {564, 565}, records created by the HUD): a breach of 0.5 on 565 only
gives 564: (0 + 0.5 + 0) ÷ 3 = 0.167 and 565: (0.5 + 0 + 0.5) ÷ 3 = 0.333 — both show
"Hull breach"; the shared outline takes the colour of the member processed last.

---

## 21. Edge cases and quirks (reproduce)

1. The `statusmonitor`'s power-on sound never plays (§3.2).
2. Records first created by a signal never get their linked-hull list (§3.3): with a
   detector wired to the monitor, linked hulls show their own values instead of group
   averages, and breach sums use only their own gaps.
3. A hull's own gaps count twice in a linked group's breach sum (§9.1 step 9); open outer
   doors and hatches count as breaches in the sum and tooltip (but get no glow, §9.5.1).
4. The water fill uses the hull's own percentage, the tooltip the group value (§9.4).
5. Breach glows show only the monitor's own sub, not docked subs (§9.5.1).
6. Doors are green whether open or closed (§9.3).
7. Electrical icons flip with the monitor's rotation, not the device's (§6.5).
8. The no-power text is centred using the default font's size but drawn in the
   sub-heading font (§13.1).
9. The first ID-card scan happens after 3 s of viewing (§9.5.2).
10. The 1.5× consumption factor applies at every condition (§3.1).
11. After a rebuild in a zoomed mode, the map is unzoomed but the blueprint zoomed until
    the next zoom/pan (§5.4).
12. The drag threshold is int(64 × GUI scale) on the **squared** distance (§12).
13. Door and turret POI frames that once got the unpowered colour keep it (they are never
    reset): a fill at alpha trunc(25 × 25 ÷ 255) = 2 — invisible in practice.
14. Distorted hulls still show cards (§9.5.2) but no tooltip and no hover colour.
15. Linked hulls' received detector values are cleared every second (§3.4).
16. The linked-group outline colour comes from the last member processed (§9.1); Abyssal
    fixes the order to hull-list order.
17. Power distributor: losing focus always sends a name event, even unchanged; a remote
    name change overwrites the box while someone is typing; the divider visibility lags one
    frame behind wiring changes; groups are sized from the creation-time list (with its
    scroll bar) (§17).
18. Button terminal: the indicator keeps the last style after the artifact is removed
    (unlit anyway); clients send echoed signals without sender (§18.4).
19. In-game editor: numbers apply and send on every keystroke; the first property of a
    duplicated name wins on receive (desync); two qualifying items rebuild the editor every
    frame (§19).

---

## 22. Test plan

### 22.1 Unit tests (hand-written fixtures)

- Layout (§5.3): default and alternative frames, every rectangle in the tables (exact),
  tooltip content ±1; handheld frames.
- Map geometry: a fixture sub (borders 1000 × 500, three hulls: one standalone, two
  linked sharing an edge 0.4 px apart after scaling) → container rectangle, hull frame
  rectangles, snapping, 2-px gap closing, UV anchor, outline polygon (one loop, 6 or 8
  vertices), shrink by 1 px; a U-shaped group (outline with a notch); two separate groups.
- Hull status values (§9.1): oxygen/water with and without detectors, linked averages,
  ceil and clamp, water "> 1" rule, breach sum with double counting, colours for dry/wet,
  hover, distortion, unpowered, tooltip texts and colours (fixture text keys), rounding
  half to even ("Air quality: 42%" from 42.5).
- Signal input (§3.3): water from a detector vs another source, oxygen parse and random
  fallback (seeded), linked hulls one level, data-time only on the source, stale reset.
- Cards (§9.5.2): fit count, overflow mark text and position, duplicate merge, order
  before job icons.
- Electrical tooltip values (battery, junction box with and without grid, durability
  colour gradient).
- Item finder: visibility filter, "displayed as same item", outermost container, blip
  positions, exact-name search with flash on failure, suggestion filter and Up/Down/Enter.
- Zoom/pan arithmetic (wheel ±120 → ×1.12/×0.88, offset scaling, clamps, drag threshold).
- Refresh triggers (§4.2) with a docked same-team sub (locked / unlocked), different type
  and different team.
- Blueprint shader on a small synthetic texture (edge magnitude from the red channel).
- Power distributor: ratio stepping (half to even, f32 save strings), display ratio,
  creation-time group sizes and the name-row formula with a fixture font width, divider
  visibility with the one-frame lag, event bit layouts (kind, ranged index, string / 5-bit
  step) and the always-echo rule.
- Button terminal: x/y factors for 1–3 buttons, rectangles for B = 2, activation and
  indicator states, event layout and the server's silent refusal.
- In-game editor: in-game-editable detection (incl. sub attribute `AllowInGameEditing`
  false), label/tooltip lookup chain with fixture keys, field types, number-input step
  rule (min + 1 %), placement (clamp, cap 321), change-property format and the first-name
  rule.

### 22.2 Screenshot parity (1920×1080, `hudscale` = `inventoryscale` = `textscale` = 1, English)

Setup as MI §19.2 (test-sub mode, reactor running so the grid is powered, character at
the device, mouse parked at (100, 100) after opening, no tools). Compare rectangles
exactly (±1 where marked) and pixels per element with a small tolerance. Masks: the
breach glow and blips (phase-dependent; or capture at a known phase), distortion fill
(random), the no-power text alpha.

| # | Scenario | Expected |
|---|---|---|
| SM-A | Humpback status monitor, powered, dry, hull status | alternative layout (§5.3) next to the nav terminal (MI §6.8); hull container (241, 321, 425, 112) if borders = saved dimensions; blueprint; 18 hull frames, two linked outlines, doors green, turret indicators grey |
| SM-B | Same with the mouse over hull 558 | tooltip (250 × 150) at the hull frame centre, texts of §20.1 without water |
| SM-C | Status monitor alone (test copy of Humpback with the link removed, or a fixture sub) | default layout (§5.3); container (551, 432, 819, 217) for Humpback borders |
| SM-D | SM-C with 40 % water in hull 558 | water fill and line (§20.1) |
| SM-E | SM-C with a breach in hull 558 | red border, glow (masked or phase-locked), "Hull breach" on hover |
| SM-F | Electrical view | orange-to-green icons scaled to device rectangles; tooltip on a junction box |
| SM-G | Item finder, search "Oxygen Tank", Enter | suggestions while typing (rectangle (619, 472, 682, 270)), blips (masked), you-are-here dot |
| SM-H | Reactor off (no power) | unpowered frames (almost invisible), faint blueprint, pulsing text (alpha masked; position checked) |
| SM-I | Handheld status monitor held | frame (11, 314, 768, 432), hull status, no power text never |
| SM-J | Report Fire dragged onto a hull | order card centred on the hull frame |
| PD-A | Herja power distributor (6 groups) | §17.3 case B rectangles, scroll bar |
| PD-B | Distributor in a test sub with one wired output | case A (content 379 wide), no scroll bar |
| BT-A | Alien terminal with an artifact in the slot | §18.3; indicator green; buttons enabled |
| ED-A | Delay component selected | §19.6 frame (1344, 602, 576, 247) |
| ED-B | Lamp with a screwdriver | §19.6, connection panel over the editor |
| ED-C | Motion detector selected | §19.6 capped frame with scroll bar |

Also SM-A and SM-C at 1280×720 and 2560×1440 (computed by the same rules).

### 22.3 Interaction parity (manual or scripted against the original)

Mode switching resets zoom and pan; wheel zoom factor per notch; drag threshold; hover
highlights a whole linked group; report drag highlights hulls and creates the order on
the right hull; suggestion keys; search flash on an unknown name; tooltip clamping near
the map container and screen edges; refresh on docking a drone (Remora/Kastrull) and on
undocking.

---

## 23. UNVERIFIED (needs the running game)

1. **Humpback borders**: the hull container size assumes the loaded borders equal the sub
   file's saved `dimensions` (4662 × 1236; a recomputation from the 1.15.40 prefabs gives
   a slightly different box). Check: SM-A/SM-C, measure the scan-line area's bounding box.
2. **"Air quality data not available" on Humpback** (§2.4): hover any hull in SM-B.
3. **Linked hulls' oxygen flicker** with detectors (§3.4, quirk 15): on Typhon, hover a
   hull linked to the one whose oxygen detector is wired; watch the tooltip and tint for
   one-frame gaps every second.
4. **Power-on sound absent** (§3.2): power the status monitor up from a dead grid and
   listen.
5. **Tooltip text block positions** (±1, §5.3) and text auto-wrapping: SM-B.
6. **Blueprint look** (§7.2): compare SM-A pixels inside the container (edge brightness,
   faintness); confirms the shader reading and blend.
7. **Electrical icon size** (lazy-load rescale, §6.5): SM-F, compare an icon with its
   device rectangle.
8. **No-power text position** (§13.1, quirk 8): SM-H, measure the text box.

9. **Power distributor rectangles** (§17.3): Herja/Wallaby distributor (scroll bar case)
   and an unwired distributor in a test sub (no-connections text placement, name-row width
   from the font, whether the lights overflow the 125-px part by 1 px); hover cursor over
   the disabled group list.
10. **Button terminal** (§18.3): an alien terminal in a ruin with and without an artifact
    (button sprites, indicator lit green/red, slot position); whether a broken terminal can
    still be opened.
11. **In-game editor rectangles** (§19.6): a selected delay component, a lamp with a
    screwdriver, a motion detector (capped, scrolled); the Black × 0.7 band behind each
    editor; row order of the motion detector (declaration order).
12. **Two-light desync** (§19.5): multiplayer, Berilia door with buttons, change the second
    colour with a screwdriver, watch another client.
13. Whether a click inside the in-game editor counts as "on UI" for MI §2.6 closing and how
    Escape interacts with a focused editor text box.

## Implementation status (Abyssal)

Code: `crates/abyssal-sim/src/sim/minimap.rs` (component state, records, signals, stale
reset, distortion, per-hull values, doors, outer gaps, devices), `crates/abyssal-ui/src/
hud/machines/monitor.rs` (frame contents, modes, drawing, tooltips, zoom/pan, item
finder), `crates/abyssal/src/view/machines.rs` (`monitor_model`: names, icons, finder
data). Tests: `crates/abyssal-sim/tests/minimap.rs` (properties, detector rule, oxygen
needs detectors, linked averages, signals with linked hulls, stale reset, water signal
needs a `WaterDetector`, signal-created records keep an empty linked list),
`hud/machines/tests.rs` (§5.3 rectangles, default and alternative layout), unit tests in
`monitor.rs` (alpha-only colour product, door minimum size, outline edges).

Done:
- §2.2 properties (saved values over prefab values), §3.1 consumption (× lerp(1.5, 1,
  condition), active from construction), §3.3 signals (`water_data_in`,
  `oxygen_data_in`, one level of linked hulls, unparsable oxygen → unsynced random),
  §3.4 stale reset (wall clock, total time from the tick count), §3.5 distortion.
- §5.2 tree and §5.3 rectangles; §8 modes with the default-mode rule and the enabled
  state of the buttons; §9.1 values (wet rooms incl. the room-name rule, oxygen and water
  rules, breach sum with linked hulls counted, hover of a linked group); §9.2 colours
  (fill drawn at alpha × alpha/255, hovered white); §9.3 doors (≥ 8 px, hover tooltip with
  the item name); §9.4 water fill and line, oxygen tint; §9.5.1 breach glows;
  §9.5.3 "you are here" (monitor item; handheld holder argument exists); §9.6 hull
  tooltip texts, colours and placement; §10 electrical view (upgrade preview sprites,
  durability gradient, battery and junction tooltips); §11 item finder (suggestions,
  Enter/click search, red flash when not found, blips at the outermost container);
  §12 zoom (wheel) and pan (drag threshold); §13.1 no-power warning (centred by the
  default font's size); §16 sounds: mode buttons and list selection use the framework's
  `Select` sound; no world sound (the power-on sound never plays, as in the original).

- §7 blueprint (2026-12-20, `crates/abyssal/src/view/blueprint.rs`): baked once per monitor
  and container size from the static world scene (walls, background structures and fixed
  items; moving bodies and light sprites skipped; list order stands in for the depth
  sort), bilinear sampling, container + 128 px margin; the §7.2 filter (Sobel of the red
  channel added to the blueprint tint, texel alpha) is applied to the baked pixels and
  the per-mode tint alpha (25 / 127) when drawing; drawn centred on the (zoom)
  container. Deviation: the bake is a one-time CPU pass instead of a render target and
  shader (it is not per-frame work); it is not re-baked on every reopen, only when the
  container size changes or a new scene is loaded. The image texture is a run-time UI
  texture (`abyssal_ui::UiImage`). The first frame after opening has no blueprint (the
  container size comes from the interface's layout).

Not yet (gaps):
- §6.4 linked groups: no corner snapping, gap closing or seamless pattern anchoring; the
  outline is drawn from the odd corners without the 1 px shrink.
- §9.5.2 crew/order cards and §9.7 report buttons: need the crew manager and orders.
- §9.3 turret indicators; §6.5 electrical icon flip for rotated monitors.
- §4.2 docked subs (only the item's own sub is shown, in the hulls and in the bake); §4.1 portable rule beyond "in a
  sub"; handheld monitors (equipped HUDs, §5.1) are not opened yet.
- §5.1 alternative layout and the linked side-by-side HUD with the nav terminal (done
  with the nav terminal step).
- §11.1 the search box's clear button (GL §10.9 gives no geometry for it);
  keyboard Up/Down in the suggestion list; "displayed as the same item" is
  approximated by the display name; suggestion entries have no preview sprite.
- §12 the scissor clamps drawing only; mouse rectangles are not clamped.
- Distortion flicker uses a per-frame seeded random, not the unsynced generator.

## Decisions for the user

None.

## Findings for other specs

- `machine-interfaces.md`: the scope lines ("Not here: status monitor / mini map, power
  distributor, button terminal …", §17 hooks) should point here; §2.7: the mini map
  rebuilds itself when its frame size changes (neither column).
- `power.md` §5.2: components that replace the generic powered update (the mini map) never
  play their `<poweronsound>`.
- `gui-layout.md`: add the scissor component (§12 here: clips its content to its
  rectangle, clamps descendants' mouse rectangles); §10.2: an image whose sprite is
  lazily loaded rescales to fit its rectangle (smallest extent) on first draw and on every
  resize, even with scaling mode `None`; polygon outline drawing (segments centred on the
  edge, extended by the thickness).
- `character-hud.md` §17 / the future crew-orders spec: the report-button widget and the
  order drag and drop are described in §9.7 here (shared with the crew manager's own
  report buttons, which additionally highlight fire/breach/intruders in the controlled
  character's hull).
- `machine-interfaces.md` §17: the in-game property editor, power distributor and button
  terminal are now §17–§19 here; MI §2.4 "the in-game property editor of the item joins the
  move list when it is shown" is detailed in §19.3.
- `power.md` §9 (network): the server always echoes the group state after a client edit
  (also when refused); name strings are cut to 32 UTF-16 units on read; signal-driven ratio
  changes are not networked.
- `campaign-setup.md` §5.4 (number input): per-keystroke change reports, the button column
  width rule, plus/minus repeat and the float step rule of §19.4.
- `submarine-format.md`: component attributes that are not saved (e.g.
  `AllowInGameEditing`) are still applied when present in a sub file (§19.1).
- `interaction.md` §14.2: vanilla example of side-by-side HUDs — Humpback's nav terminal
  and status monitor (`DisplaySideBySideWhenLinked` saved true on both).

## Ledger notes (to apply)

For `ledger/items.toml` (`source = "reference"`):

- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/MiniMap.cs` (todo →
  studying) — "Status monitor: layout, modes, hull status colours/tooltips, linked-hull
  outlines, blueprint bake, breach glows, cards, electrical view, item finder, zoom/pan,
  signal input, distortion. (spec: docs/specs/status-monitor.md §2–§16)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/MiniMap.cs` (todo →
  studying) — "Properties, update (no power-on sound), power consumption. (spec:
  docs/specs/status-monitor.md §2.2, §3)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Power/PowerDistributor.cs`
  (todo → studying) — "Distributor interface: junction-box part, group rows, name editing,
  ratio slider, client events. (spec: docs/specs/status-monitor.md §17)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/Power/PowerDistributor.cs`
  (append) — "Access check, ratio log, always-echo. (spec: docs/specs/status-monitor.md
  §17.5)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Signal/ButtonTerminal.cs`
  (append) — "Interface tree, rectangles, indicator, client event. (spec:
  docs/specs/status-monitor.md §18)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/Signal/ButtonTerminal.cs`
  (append) — "Refusal without echo, log line. (spec: docs/specs/status-monitor.md §18.4)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Item.cs` (append) — "In-game editor
  creation/update/order; linked side-by-side HUDs. (spec: docs/specs/status-monitor.md
  §19, §5.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs` (append) — "In-game editable
  detection, change-property read/write, first-name rule, access. (spec:
  docs/specs/status-monitor.md §19.1, §19.5)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Item.cs` (append) — "Change-property
  server read, delayed log, always-echo. (spec: docs/specs/status-monitor.md §19.5)"

For `ledger/gui.toml`:

- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUIScissorComponent.cs` (todo → studying) —
  "Clips content to its rectangle, clamps descendants' mouse rectangles. (spec:
  docs/specs/status-monitor.md §12)"
- `Barotrauma/BarotraumaClient/ClientSource/GUI/ShapeExtensions.cs` (todo → studying) —
  "Polygon outline segments centred on edges, extended by thickness. (spec:
  docs/specs/status-monitor.md §6.4)"
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUIImage.cs` (append) — "Lazy-loaded
  sprites rescale to fit. (spec: docs/specs/status-monitor.md §6.5)"

For `ledger/utils.toml`:

- `Barotrauma/BarotraumaClient/ClientSource/Utils/ToolBox.cs` (todo → studying) —
  "Rectangle snapping, rectilinear outline of a rectangle union, polygon centroid/scale,
  gradient lerp. (spec: docs/specs/status-monitor.md §1, §6.4)"

For `ledger/other.toml`:

- `Barotrauma/BarotraumaClient/Shaders/blueprintshader.fx` (add entry, studying) — "Sobel
  edges of the red channel added to the tint; alpha = texel × tint. (spec:
  docs/specs/status-monitor.md §7.2)"

For `ledger/gamesession.toml`:

- `Barotrauma/BarotraumaClient/ClientSource/GameSession/CrewManager.cs` (append) — "Report
  buttons and report drag and drop onto status-monitor hulls. (spec:
  docs/specs/status-monitor.md §9.7)"

For `ledger/serialization.toml`:

- `Barotrauma/BarotraumaClient/ClientSource/Serialization/SerializableEntityEditor.cs`
  (todo → studying) — "In-game field builders, labels, apply/refresh. (spec:
  docs/specs/status-monitor.md §19.2–§19.5)"

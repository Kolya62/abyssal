# Machine interfaces (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the in-game
interfaces ("item HUDs") of the machines a test submarine uses: the shared frame
machinery (frame loading from `<GuiFrame>`, drag handle, saved offsets, the active-HUD
layout and overlap prevention, update/draw order), and the code-built contents of the
pump, engine, reactor, navigation terminal (steering + sonar), sonar monitor, batteries
and supercapacitors (and their in-world charge indicator), junction boxes and relays, the
`CustomInterface` and `Terminal` components, the repair interface frame, and the
connection panel as a boundary. For each: element tree with anchors and relative sizes,
styles, what each control reads and writes in the simulation, update rates, texts
(install localization keys), sounds (hooks) and opening/closing.

Not here: the simulation behind each control (`pumps-vents-oxygen.md`, `reactor.md`,
`engine-steering.md`, `sonar.md`, `power.md`, `signal-components.md`, `repair.md`), the
wire formats beyond the field lists those specs already give (networking spec), the
inside of the repair interface (`repair.md` §8), the wiring view (wiring spec, written
in parallel), container windows (`inventory-hud.md` §4), fabricator/deconstructor
interfaces (fabricator spec), status monitor / mini map, power distributor, button
terminal, circuit box, outpost terminals, the in-game property editor of signal items
(hooks only, §17), level-dependent sonar content beyond the hooks in §7.9, tutorials and
hints (hooks).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing here has been compared with the running game yet
(§19 lists the checks). Rectangles are derived for 1920×1080, `hudscale` 1 (§1).

Related: `interaction.md` (INT; §14 is the boundary this spec continues), `gui-layout.md`
(GL: rect transforms §2, layout groups §3, components §10, tooltips §7, UI sounds §12),
`ui-style.md` (US: styles, fonts, scale §3, colours §5), `inventory-hud.md` (IH: HUD
areas §2.11, container windows §4), `texts.md` (text lookup and fallbacks),
`world-audio.md` (WA: item sounds §6), `key-bindings.md` (input names), `game-loop.md`
(tick order), `physics.md` (units).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources

- `C/Items/Components/ItemComponent.cs` (frame loading, alternative layout, drag handle,
  settings context menu, saved offset event, resolution change, HUD update hook)
- `S/Items/Components/ItemComponent.cs` (`GuiFrameOffset`, `LockGuiFramePosition`,
  `DrawHudWhenEquipped`, `CanBeSelected`, correction delay constant, offset application
  on property change)
- `C/Items/Item.cs` (active HUD list, `SetHUDLayout`, `ForceHUDLayoutUpdate`, GUI update
  list, alternative layout switch, item-in-use warning)
- `C/GUI/GUI.cs` (`PreventElementOverlap`, `CreateIndicatorLight`, `CreateDigitalDisplay`,
  `CreateElements`, aspect-ratio helpers), `C/GUI/GUIDragHandle.cs`,
  `C/GUI/HUDLayoutSettings.cs` (areas, `CloseHUD`), `C/GUI/GUIStyle.cs` (item frame
  margin, top bar height, frame offset), `C/GUI/GUITextBlock.cs` (auto-scale and
  normalize), `C/GUI/GUINumberInput.cs` (structure only), `C/Utils/ToolBox.cs`
  (`LimitString`), `S/Text/LocalizedString/AddedPunctuationLString.cs`
- `C/Characters/Character.cs` (closing by clicking outside)
- `C/Items/Components/Machines/Pump.cs`, `S/Items/Components/Machines/Pump.cs`
  (lock timers, auto-controlled flag)
- `C/Items/Components/Machines/Engine.cs`
- `C/Items/Components/Machines/Reactor.cs`, `S/Items/Components/Machines/ReactorBase.cs`
  (UI state refresh on setters, graph/scroll-bar hooks)
- `C/Items/Components/Machines/Steering.cs`, `S/Items/Components/Machines/Steering.cs`
  (network throttle, docking-mode flag, ice-spire flag, autopilot setter)
- `C/Items/Components/Machines/Sonar.cs`, `S/Items/Components/Machines/Sonar.cs`
  (constants, zoom setter, mode setter, mineral scanner flag)
- `C/Items/Components/Power/PowerContainer.cs`, `S/Items/Components/Power/PowerContainer.cs`
- `C/Items/Components/Power/PowerTransfer.cs`, `S/Items/Components/Power/PowerTransfer.cs`,
  `S/Items/Components/Signal/RelayComponent.cs` (display load)
- `C/Items/Components/Signal/CustomInterface.cs`, `S/Items/Components/Signal/CustomInterface.cs`
- `C/Items/Components/Signal/Terminal.cs`
- `C/Items/Components/Repairable.cs` (frame contents, should-draw rule)
- `C/Items/Components/Signal/ConnectionPanel.cs` (frame, should-draw rule, label-overlap
  resize; boundary only)
- `S/Physics/Physics.cs` (display-to-real-world ratio), `S/Map/Submarine.cs` (depth
  without a level)
- Build files `Barotrauma/BarotraumaClient/{Linux,Windows,Mac}Client.csproj`
  (invariant globalization)
- Install: `Content/Items/Pump/pump.xml`, `Content/Items/Engine/engine.xml`,
  `Content/Items/Reactor/reactor.xml`, `Content/Items/Command/command.xml`
  (`navterminal`, `shuttlenavterminal`, `sonarmonitor`),
  `Content/Items/Electricity/poweritems.xml` (`battery`, `shuttlebattery`,
  `supercapacitor`, `junctionbox`), `Content/Items/Electricity/signalitems.xml`
  (`relaycomponent`, `terminal`, `emergencysiren`),
  `Content/Items/OxygenGenerator/oxygengenerator.xml`, `Content/UI/style.xml`, image sizes
  of `Content/Items/Command/sonarBackground.png` etc., `Content/Texts/English/*.xml`
  (presence of every text key named here); survey of every `<GuiFrame>` in
  `Content/Items` (scripted).

---

## 1. Conventions and shared values

- Rectangles are (x, y, width, height) in screen pixels. "Frame" = the component's outer
  GUI frame; "content" = the code-built children.
- All rect-transform arithmetic follows GL §2 with one precision rule made explicit:
  relative sizes and relative offsets are 32-bit floats and the product parent size ×
  relative value is computed in 32-bit float, then truncated. This matters: e.g.
  400 × 0.58 gives 232 in float32 (231 in double). Abyssal must use f32 for these
  products.
- Layout groups (GL §3) are laid out at their first update, after the whole tree exists;
  values marked "±1" below come from stretched layout groups or style-dependent heights
  and are sensitive to float rounding (§19).
- Values at 1920×1080, `hudscale` 1 (US §3): GUI scale 1, x/y scale 1, sliced-sprite
  scale 1, aspect ratio = reference (16:9), so "relative horizontal aspect ratio" = 1 and
  the aspect-ratio difference = 0.
- **Item frame margin** = (int(50 s), int(56 s)), s = sliced-sprite scale, capped by the
  `ItemUI` style sprite's border sums (vanilla borders 26 + 27 and 31 + 28 → (50, 56)).
  **Item frame offset** = (0, int(3 s)) = (0, 3). **Top-bar height** = min(`ItemUI` top
  slice height, int(28 s)) = 28. (Same values as IH §4.2.)
- **Item HUD area** = (0, top button area bottom, W, H − top button area bottom − lower
  inventory area height) (IH §2.11) = (0, 61, 1920, 908) with the default inventory
  layout.
- Number texts use invariant formatting (the shipped clients run with invariant
  globalization): `.` as decimal separator.
- "label: value" texts are joined with the language punctuation rule: separator = the
  symbol + space; in French, a no-break space before `:`, `;`, `!`, `?`.
- Colours named "XNA Green/Red/Orange…" are the framework named colours (US §5.2), not
  the `gui.*` UI colours.

---

## 2. Shared frame machinery

### 2.1 Loading the frame

- A component element's `<GuiFrame>` child (case-insensitive) defines the frame: rect
  transform attributes as in GL §11.4 (`relativesize`, `absolutesize`, `minsize`,
  `maxsize`, `anchor` (default `Center` here), `pivot` (default = anchor),
  `relativeoffset`, `absoluteoffset`), `style` (absent → **no style**, a transparent
  frame; present → that style), `color` (overrides the style's colour), `draggable`
  (default true), `hidedragicons` (default false). A `rect` attribute is an error: logged,
  the frame is not created.
- The frame's parent is the GUI canvas (GL §2.1). Its screen-space offset is set to the
  component's `GuiFrameOffset` (saved property, §2.3).
- `<AlternativeLayout>` (optional) and the `<GuiFrame>` itself are also read as **layout
  settings**: relative size (used if non-zero), absolute size (if both > 0), relative
  offset (if non-zero), absolute offset (if both > −1000), anchor, pivot (each only if
  given and parsable). Applying settings: relative offset if set, else absolute offset if
  set; relative size if set, else absolute size if set; anchor if set; pivot if set, else
  pivot := anchor; then the frame's children are recomputed.
- Each item keeps a flag "use alternative layout"; it only changes for components that
  have an `<AlternativeLayout>` (vanilla: the status monitor only). When it changes, the
  alternative (or default) settings are applied.
- Contents are built by the component after the frame exists. Most components build them
  once at construction; components listed "rebuild" in §2.7 throw away and rebuild frame
  and contents on resolution change.

### 2.2 Drag handle

If the frame exists and `draggable` is true, a drag handle is added as the frame's
**first** child (before the component's contents, so the contents draw over it):

- a handle covering the whole frame (unstyled), enabled unless `LockGuiFramePosition`;
  its drag area is the item HUD area;
- a drag icon: style `GUIDragIndicatorHorizontal`, size (frame width, m) with m = item
  frame margin y div 4 (= 14), anchored `TopCenter`, absolute offset (0, m div 2) (= 7),
  min height m;
- a settings button: style `GUIButtonSettings`, square of side b = int(margin y × 0.4)
  (= 22), anchored `TopLeft`, absolute offset (b div 4, b div 4) (= 5, 5), min size b.
  Click → context menu (GL §10.12) with "reset UI position" (text key
  `item.resetuiposition`; sets every component frame offset of the item to (0, 0), marks
  them for sending, re-runs the HUD layout ignoring locks) and "lock/unlock UI position"
  (`item.lockuiposition` / `item.unlockuiposition`; first stores the frame's current
  screen-space offset as `GuiFrameOffset`, then toggles `LockGuiFramePosition`, enables or
  disables the handle and sends a property-change event for `LockGuiFramePosition` in
  multiplayer);
- `hidedragicons` hides the icon and the settings button (the handle still works).

Dragging (handle enabled, mouse on the handle and not on a button): pressing the primary
button starts a drag. Each update while dragging: the frame's screen-space offset follows
the mouse, pushed back so that the frame stays inside the drag area. Then the position
is validated: it is **invalid** if the drag icon's rectangle intersects the frame of any
other active component of the selected item that has a frame and can be selected,
ignoring frames that cover ≥ 90 % of the screen in both directions; an invalid position
makes the frame flash at once. A valid position re-lays out the slots of active
container components, stores the offset as `GuiFrameOffset` and marks an offset update as
pending. On release with an invalid position the offset reverts to where the drag
started, the frame flashes and the UI sound `PickItemFail` plays.

A pending offset update is sent (multiplayer client: property-change event for
`GuiFrameOffset`) from the component's HUD update once the primary button is no longer
held.

### 2.3 Saved properties

| Property | Default | Saved | Notes |
|---|---|---|---|
| `GuiFrameOffset` | 0,0 | yes | Screen-space offset of the frame; editable only by status effects and the network. Applying a new value moves the frame. |
| `LockGuiFramePosition` | false | yes | Same editability. Applying it enables/disables the drag handle. |
| `AllowUIOverlap` | false | no | §2.4. |
| `CloseByClickingOutsideGUIFrame` | true | no | §2.6. |
| `LinkUIToComponent` | "" | no | Component name (case-insensitive) whose frame offset this frame copies. Not found → error logged each time it is looked up. |
| `HudPriority`, `HudLayer` | 0, 0 | no | INT §14.2. |
| `DrawHudWhenEquipped`, `CanBeSelected` | false, false | no | INT §14.2. |

### 2.4 Active-HUD layout

Which components are active and in which order: INT §14.2. When the active list changes
(or an in-game property editor was just created for the item), the layout runs:

1. Every active component with a frame and no linked component is considered. Frames
   with `AllowUIOverlap`, locked frames (unless the layout ignores locks) and frames
   covering ≥ 90 % of the screen in both directions are only clamped into the screen
   rectangle (moved by the smallest amount); the others get their saved offset as
   screen-space offset and join the "move" list. The in-game property editor of the item
   joins the move list when it is shown.
2. Disallowed areas (game screen with a crew manager): the crew list area and the chat
   box area extended 50 × GUI scale px to the left (keeping its right edge).
3. Overlap prevention, clamp area = item HUD area: sort the move list by width + height
   descending (stable). First push each frame inside the clamp area. Then up to 100
   rounds while anything overlaps (strict rectangle intersection): for each pair (i < j)
   that intersects, d = normalised centre(i) − centre(j) (exact tie: (1, 0) plus a random
   vector of length 0.1 from the unsynced RNG); if |d.x| > 8 |d.y| use (d.x, 0), if
   |d.y| > 8 |d.x| use (0, d.y); move i by 10 d and j by −10 d, each clamped so that a frame
   already outside the clamp area on a side is not moved further out on that side
   (per-axis rule: above the top → no upward move; below the bottom → no downward move;
   same for left/right), moves truncated to whole pixels. Each frame intersecting a
   disallowed area moves 10 px away from its centre the same way (tie: random unit vector).
4. Components with a linked component copy its screen-space offset.

Alternative layouts: when the item's active HUDs are added to the GUI update list, every
selectable active component sets "use alternative layout" := (number of active HUDs > 1);
if any changed, the layout runs again.

Resolution change (for each component with a frame): rebuild if it is a "rebuild"
component (§2.7), then the item's active HUDs reset their screen-space offsets to 0,
re-apply their current (default or alternative) layout settings and the layout runs
**ignoring locks**; the drag area is refreshed.

### 2.5 Update and draw

- HUD update: every game update, for the selected item (and equipped items) the active
  components run their HUD update (INT §14.2); this is where indicator states, slider
  positions and keyboard input are refreshed. Text getters are evaluated when drawn.
- GUI update list: the item's selectable active components add their frames in active
  order (sorted by `HudLayer` descending), so a lower layer is updated and drawn **later**
  (on top). For a controlled character, the item adds its HUDs only when it is that
  character's selected item, the target of a remote controller it selected or holds, or
  contained in a selected circuit box. Equipped items' components with
  `DrawHudWhenEquipped` are added by the character HUD (character HUD spec; only for
  non-`Any` slots, hidden with the rest of the HUD).
- "Item in use" warning: when the merged rectangle of active frames lower than the screen
  is not empty and another character (not attached to a controller) has the item
  selected: a text block of width = merged width (inflated by −W/4 on each side when
  wider than W/2) and height int(50 × GUI scale) under the merged rectangle, text key
  `ItemInUse` with `[character]` = that character's name.
- HUD overlays (`<HudOverlay>` sprites) are not used by these machines.

### 2.6 Opening and closing

Opening: INT §6 and §14.2 (selecting the item makes its selectable components active).
Closing (client, controlled character, when no input-blocking menu is open), in addition
to the deselect input (INT §2.2): the selected item is deselected if **any** active
component with a frame and `CloseByClickingOutsideGUIFrame` reports "close":
- Escape was hit → close;
- else if the mouse is on any UI component, or on an inventory → no;
- else close if (primary button pressed this frame or secondary button clicked) and the
  mouse is outside that component's frame rectangle.
Also Escape closes when the viewed item is "focus on selected" (periscopes).
On closing: multiplayer clients emulate a deselect input; focus is cleared and suppressed
for 0.2 s (INT §14.3). Consequence: frames without a style but focusable (e.g. a
full-screen container frame, IH §4.2) count as "UI under the mouse" only where they are
focusable.

While a machine interface is active: camera offset 0, aim pinned (INT §14.3). Reactor and
steering additionally disable character controls while the mouse is over their main area
(§5.5, §6.6), so the movement keys drive the interface.

### 2.7 Rebuild on resolution change

| Rebuild contents | Keep contents (frame re-derived from relative sizes) |
|---|---|
| Reactor, Steering, Sonar, PowerTransfer (junction box, relay), CustomInterface, ConnectionPanel | Pump, Engine, PowerContainer, Terminal, Repairable (rebuilt when its skill multiplier changes) |

### 2.8 Shared widgets and helpers

- **Indicator light**: a tick box (GL §10.5) with an indicator style (`IndicatorLight*`),
  a label in `SubHeadingFont` with its text colour forced to `TextColorNormal`, usually
  disabled and/or not focusable; "lit" = selected. The styles fade between sprites over
  their `colorfadetime`/`spritefadetime` (0.5–0.75 s).
- **Digital display** (junction box): a horizontal layout group (stretch, absolute
  spacing 5, child anchor `CenterLeft`, focusable for its tooltip, children not focusable)
  with: an optional left label (40 % width, full height, `LargeFont`, `TextColorBright`,
  right-aligned), a background frame `DigitalFrameDark` (55 % width, 80 % height)
  containing the value text (90 % × 95 %, centred, `DigitalFont`, `TextColorDark`,
  right-aligned, placeholder "8888", text scale = max((height − 10) ÷ font line height,
  0.1)), and a unit label (size 0 with min size = its measured text size, `Font`,
  `TextColorNormal`, right-aligned, no padding).
- **Auto-scale and normalize** (a set of text blocks): each block is laid out with the
  requested auto-scaling (default horizontal only); then all get the smallest resulting
  text scale (starting from max(first block's scale, 1)) and auto-scaling is turned off.
- **Limit string** (width w, font): if the string is blank or w ≤ 0 → ""; else measure
  "..." and add character widths one by one; at the first character i whose cumulative
  width exceeds w return the first max(i − 2, 1) characters + "...".
- **Client events**: a client changing a machine's state creates a client event for the
  component and sets the component's correction timer to the correction delay (1 s):
  server state messages arriving during that time are stored and applied when it runs
  out (delayed correction, networking spec). Per-component formats: the machine specs.
- **Tutorial highlight ids** (hook, tutorials spec): power buttons, pump speed slider,
  fission/turbine sliders, auto-temp switch, steering mode switch, maintain-position
  box, sonar mode switch, passive/active indicators, directional frame, recharge slider,
  repair button carry ids so tutorials can flash them.

---

## 3. Pump (`Pump`)

### 3.1 Frame (vanilla `pump`, `smallpump`)

`relativesize` 0.25,0.2, `minsize` 420,220, `anchor` Center, `ItemUI`, draggable.
Contents are built only when the frame exists (weak-point pumps have none).

### 3.2 Element tree

| Element | Parent | Relative size | Anchor/pivot, offsets | Style / font |
|---|---|---|---|---|
| padded | frame | 0.85, 0.65 | Center, rel. offset (0, 0.04) | none |
| power area | padded | 0.3, 1 | CenterLeft | none |
| power frame | power area | 0.9, 0.8 | Center | `PowerButtonFrame` |
| power light area | power area | 0.87, 0.2 | TopRight | none |
| power light | light area | 1, 1 | Center | tick box `IndicatorLightPower`, label `PowerLabel`, `SubHeadingFont`, horizontal auto-scale, not focusable |
| power button | power frame | 0.8, 0.75 | TopCenter, rel. offset (0, 0.1) | `PowerButton` |
| right area | padded | 0.65, 1 | CenterRight | none |
| auto-control light | right area | 1, 0.25 | TopLeft | tick box `IndicatorLightYellow`, label `PumpAutoControl` (fallback `ReactorAutoControl`), disabled, tooltip `AutoControlTip`, horizontal auto-scale |
| slider area | right area | 1, 0.65 | BottomLeft | none |
| speed text | slider area | 1, 0.3 | TopLeft | `SubHeadingFont`, `TextColorNormal`, centre-left, no wrap, horizontal auto-scale |
| speed slider | slider area | 1, 0.35 | Center | scroll bar `DeviceSlider`, bar size 0.1, step 0.05 |
| labels area | slider area | 1, 0.25 | BottomCenter | none |
| "out" label | labels area | 0.5, 1 | CenterLeft | `PumpOut`, `SubHeadingFont`, centre-left |
| "in" label | labels area | 0.5, 1 | CenterRight | `PumpIn`, centre-right; both normalized |

### 3.3 Bindings

- Speed text = "`PumpSpeed`: N %" with N = round(flow %) (punctuation rule §1).
- Slider position = (flow % + 100) ÷ 200. Moving it: unless the speed lock timer runs,
  clear the target level; new value = position × 200 − 100; if it differs from the flow %
  by < 0.1 nothing happens; else flow % := value (setter, `pumps-vents-oxygen.md` §3.2),
  and a client event is created. With step 0.05 the slider has 21 positions (10 % steps).
- Power button click: target level := none; active := not active; client event; the light
  is updated at once.
- HUD update: auto-control light = pump auto-controlled (either lock timer > 0); power
  button enabled while the active lock ≤ 0; slider enabled while the speed lock ≤ 0 and
  the pump is active. Power light: with power and not disabled → lit = active (flicker
  timer reset); else, if active → toggles every 1 s (flicker); else off. When the primary
  button is not held, the slider is snapped to the current flow % if it differs by > 0.01
  (so signal/AI changes show).
- On item load: the slider is set from the loaded flow %.
- Network: `pumps-vents-oxygen.md` §7.1.

### 3.4 Rectangles (1920×1080; frame not moved)

frame (720, 430, 480, 220); padded (756, 477, 408, 143); power area (756, 477, 122, 143);
power frame (763, 491, 109, 114); power light (772, 477, 106, 28); power button
(774, 502, 87, 85); right area (899, 477, 265, 143); auto-control light
(899, 477, 265, 35); slider area (899, 528, 265, 92); speed text (899, 528, 265, 27);
speed slider (899, 558, 265, 32); labels area (899, 597, 265, 23); out
(899, 597, 132, 23); in (1032, 597, 132, 23); drag icon (720, 437, 480, 14); settings
button (725, 435, 22, 22).

---

## 4. Engine (`Engine`)

### 4.1 Frame (vanilla `engine`, `largeengine`, `shuttleengine`)

`relativesize` 0.2,0.18, `minsize` 450,200, Center, `ItemUI`, draggable.

### 4.2 Element tree

| Element | Parent | Relative size | Anchor/pivot, offsets | Style / font |
|---|---|---|---|---|
| padded | frame | 0.85, 0.65 | Center, rel. (0, 0.04) | none |
| lights area | padded | 1, 0.38 | TopLeft | none |
| powered light | lights | 0.45, 0.8 | anchor Center, pivot CenterRight, rel. (−0.05, 0) | `IndicatorLightGreen`, `EnginePowered`, wrapping, not focusable |
| auto-control light | lights | 0.45, 0.8 | anchor Center, pivot CenterLeft, rel. (0.05, 0) | `IndicatorLightYellow`, `PumpAutoControl` (fallback `ReactorAutoControl`), disabled, tooltip `AutoControlTip`, wrapping; both normalized |
| slider area | padded | 1, 0.6 | BottomLeft | none |
| force text | slider area | 1, 0.3 | TopCenter | `SubHeadingFont`, centred, horizontal auto-scale |
| force slider | slider area | 0.95, 0.45 | Center | `DeviceSlider`, bar 0.1, step 0.05, range (min thrust, 100) |
| labels area | slider area | 1, 0.25 | BottomCenter | none |
| backwards label | labels | 0.4, 1 | CenterLeft | `EngineBackwards` if backwards thrust is allowed, else `EngineOff`; centre-left |
| forwards label | labels | 0.4, 1 | CenterRight | `EngineForwards`; normalized with the other |

### 4.3 Bindings

- Force text = "`EngineForce`: " + `percentageformat` with `[value]` = round(target force)
  (as integer).
- Slider value (range min thrust … 100, `engine-steering.md` §2) = target force; the step
  0.05 applies to the normalised position, so there are 21 positions: 10 % steps for
  −100…100, 5 % steps for 0…100 (a multiplayer client's 5 % values are truncated to 10 %
  by the client event). Moving it: last received target force := none; new value = slider value; ignored
  if it differs from the target by < 0.01; else target force := value, user := controlled
  character, client event (format `engine-steering.md` §6, which truncates to 10 %).
- HUD update: powered light = has power and active; auto-control light = control lock
  timer > 0 (`set_force` signal, `engine-steering.md` §5); slider enabled while the lock
  ≤ 0; when the primary button is not held, the slider follows the target force if they
  differ by > 0.01.

### 4.4 Rectangles

frame (735, 440, 450, 200); padded (769, 483, 382, 130); lights (769, 483, 382, 49);
powered light (770, 488, 171, 39); auto-control light (979, 488, 171, 39); slider area
(769, 535, 382, 78); force text (769, 535, 382, 23); force slider (779, 557, 362, 35);
labels (769, 594, 382, 19); backwards (769, 594, 152, 19); forwards (999, 594, 152, 19);
drag icon (735, 447, 450, 14); settings (740, 445, 22, 22).

---

## 5. Reactor (`Reactor`)

### 5.1 Frame (vanilla `reactor1`)

`relativesize` 0.5,0.45, `minsize` 700,350, `maxsize` 2688,1166, Center, `relativeoffset`
0.1,0, `ItemUI`, draggable. The reactor's `ItemContainer` has no `<GuiFrame>`: the reactor
redirects that inventory into its own fuel window (§5.2), sets the container's UI label
to empty and its `AllowUIOverlap` to true (repeated on item load). Rebuilt on resolution
change. Item XML children used: `FissionRateMeter`, `TurbineOutputMeter`, `MeterPointer`,
`SectorSprite`, `TempMeterFrame`, `TempMeterBar`, `TempRangeIndicator`, `GraphLine` (each
holding a `Sprite`), `TemperatureBoostSoundUp/Down` (round sounds).

### 5.2 Element tree

- **padded** (horizontal layout group, focusable, default cursor, stretch, relative
  spacing 0.012): size = frame size − item frame margin, Center, absolute offset = item
  frame offset. Mouse over it (and Deselect neither held nor hit) disables character
  controls.
  - **left column** (0.5, 1; vertical, stretch, spacing 0.012):
    - top-left row (1, 0.2; horizontal, child anchor CenterLeft, stretch): three red
      indicator lights (`IndicatorLightRed`, `SubHeadingFont`, disabled, max height
      int(40 × GUI scale)) with relative widths 0.3, 0.3, 0.4: critical heat
      (`ReactorWarningCriticalTemp`, tooltip `ReactorHeatTip`), critical output
      (`ReactorWarningCriticalOutput`, `ReactorOutputTip`), critical low temperature
      (`ReactorWarningCriticalLowTemp`, `ReactorTempTip`).
    - horizontal line (1, 0.01; `HorizontalLine`, fixed height 2).
    - meter area (1, 0.56) with two halves (0.49, 1): left anchored TopLeft, right
      anchored TopCenter with pivot TopLeft. In each half: title (0.9, 0.15, TopCenter,
      `SubHeadingFont`, centred, horizontal auto-scale; `ReactorFissionRate` /
      `ReactorTurbineOutput`, normalized together); meter (custom drawn, 1 × 0.605,
      TopCenter, rel. offset (0, 0.17); tooltips `ReactorTipFissionRate` /
      `ReactorTipTurbineOutput`); slider (1 × 0.125, TopCenter, rel. offset (0, 0.795);
      `DeviceSlider`, bar 0.15, step 1/255, initially disabled).
    - button area (1, 0.2; vertical, stretch, spacing 0.02) with two rows (1, 0.5;
      horizontal, stretch, spacing 0.01) of four buttons each (`IndicatorButton`,
      `SubHeadingFont`, not focusable): upper `ReactorWarningLowTemp`,
      `ReactorWarningLowOutput`, `ReactorWarningLowFuel`, `ReactorWarningMeltdown`; lower
      `ReactorWarningOverheating`, `ReactorWarningHighOutput`, `ReactorWarningFuelOut`,
      `ReactorWarningSCRAM`. A label wraps only if it contains a space and its width
      exceeds 1.5 × the label area; all eight normalized.
  - **right column** (0.4, 1; vertical, focusable, stretch, spacing 0.012):
    - top-right row (1, 0.25; horizontal, CenterLeft, stretch, spacing 0.02) with min and
      max height = the top-left row's height at creation: vertical line (0.01, 1;
      `VerticalLine`, fixed width 2); auto-temp switch (0.15, 0.9; `SwitchVertical`,
      click sound `UISwitch`, max width int(height × 0.4), initially disabled); auto-temp
      light (0.4, 1; `IndicatorLightYellow`, `ReactorAutoTemp` with spaces replaced by
      line breaks, tooltip `ReactorTipAutoTemp`, not focusable, max height = critical-heat
      light height, horizontal auto-scale); vertical line; power area (0.4, 1) containing
      a power frame (0.9, 0.9, scale basis both-height, Center, `PowerButtonFrame`) with
      the power light (0.87, 0.3, anchor TopCenter pivot Center, `IndicatorLightPower`,
      `PowerLabel`, left padding 5) and the power button (0.8, 0.75, BottomCenter, rel.
      (0, 0.1), `PowerButton`). The three red lights and the auto-temp light are
      normalized together.
    - horizontal line (0.95, 0.01).
    - bottom-right row (1, 1; horizontal, focusable, stretch, spacing 0.02): vertical line;
      temperature column (0.1, 1; vertical, stretch, spacing 0.01) with boost-up button
      (1, 1, scale basis both-width, `GUIPlusButton`, tooltip `reactor.temperatureboostup`),
      temperature meter (custom, 1 × 1), boost-down button (`GUIMinusButton`,
      `reactor.temperatureboostdown`); graph column (0.9, 1; vertical, stretch, spacing
      0.02): load text (1, 0.15; `SubHeadingFont`, colour XNA LightSteelBlue, centre-left,
      tooltip `ReactorTipLoad`), graph frame (1, 0.9; `InnerFrameRed`) with the graph
      (custom, 0.9 × 0.98, Center), output text (1, 0.15; XNA Goldenrod, tooltip
      `ReactorTipPower`).
- **fuel window** (child of the frame, created after padded): relative size (0.1, 0.75) of
  the frame, min size (85, 220), anchor TopLeft, pivot TopRight, rel. offset (−0.02, 0)
  (left of the frame), `ItemUI`; inside: a vertical group (frame size − margin, Center,
  offset = item frame offset, child anchor TopCenter, stretch) with the inventory area
  (1, 0.9). The container's slots are laid out in that area (IH §3.1 with a target
  rectangle).
- **help button**: square b = int(margin y × 0.4), anchor TopRight, absolute offset
  (b div 4, b div 4), min size b, style `HelpIcon`; opens the infographic (§5.6).

### 5.3 Bindings and drawing

State changes and keyboard control: `reactor.md` §6–§7.1. Additionally:
- Sliders: position = target ÷ 100; moving sets last user := controlled character, unsent
  changes := true, target := position × 100. On item load both positions are set from
  the targets. When a server message arrives (and no correction delay runs), a slider is
  snapped to its target if it differs by > 0.01. Keyboard changes move the slider by the
  same amount unless that slider is being dragged.
- UI state refresh (whenever `PowerOn` or `AutoTemp` is set): power light = power on;
  auto-temp switch selected = auto temp, enabled = power on; auto-temp light = auto temp
  and power on; both sliders enabled = power on and not auto temp.
- Reactor update hook (every reactor update, also broken): graph timer += dt × 1000 ms;
  above 500 → shift the output graph (value −current consumption, i.e. output) and the
  load graph (value load) by one sample (25 samples, newest at index 0) and reset the
  timer. With auto temp on, both sliders show the **actual** fission rate and turbine
  output. Broken update: both sliders show the actual values.
- HUD update: sets the reactor **active** every HUD update. Blink phase "on" = (time mod
  0.5 < 0.25) and power on. Lights (lit when the condition holds and the phase is on):
  critical heat: temperature > allowed max; critical low temperature: temperature <
  allowed min; critical output: output > 1.5 × load. Buttons "selected": Overheating:
  temperature > optimal max; HighOutput: output > 1.1 × load; LowTemp: temperature <
  optimal min; LowOutput: output < 0.9 × load; FuelOut: previous available fuel < fission
  rate × 0.01; LowFuel: previous available fuel < fission rate; Meltdown: meltdown timer >
  0.5 × meltdown delay (steady, no blink, regardless of power) **or** (condition = 0 and
  phase on) — reproduce this precedence; SCRAM: temperature > 0.1 and power off (steady).
  Ranges: `reactor.md` §5. While power is off both sliders show the actual values.
- Load text = `ReactorLoad` with `[kw]` = int(load), + " " + `kilowatt`; output text =
  `ReactorOutput` with `[kw]` = int(output) + " " + `kilowatt`.
- **Meter** (fission rate and turbine output, drawn clipped to the meter rectangle for
  fission; turbine not clipped): scale k = min(rect w ÷ sprite w, rect h ÷ sprite h);
  sprite position = (rect centre x, rect y + origin y × k); pointer pivot = position −
  (0, 30 k). Sector angles −1.35…+1.35 rad map 0…100. Normalised optimal and allowed
  ranges: lower bounds clamped to [0, 0.95], upper to [0, 1]. If the optimal range is
  empty (min = max) one sector sprite in `gui.Red` at angle π/2, scale 0.95 k; else, with
  a scissor up to (pointer y + (sprite h − origin y) × k − 3), five sector sprites, scale
  0.95 k: green (74,238,104) centred on the allowed range's middle (angle π/2 + mean of
  the allowed sector angles), then XNA Orange at the optimal lower angle, XNA Red at the
  allowed lower angle, XNA Orange at π + optimal upper angle, XNA Red at π + allowed upper
  angle. Then the meter sprite, then the pointer at angle lerp(−1.35, 1.35, value ÷ 100).
  Fission value jitter: when fission rate > allowed max − 5, add (Perlin(t × 0.5, t × 0.1)
  − 0.5) × min(target fission − allowed max, 10), t = graph timer ÷ 500. Turbine: if the
  optimal min > 100, use optimal (92, 110) and allowed (85, 110) for drawing.
- **Temperature meter**: frame sprite stretched to the rectangle; bars (bar sprite scaled
  to the rectangle width) stacked from the bottom (first bar bottom = rect bottom −
  int(5 × y scale)) upward with 2 px spacing while the bar position is above rect bottom
  + int(5 y) − rect h × temperature ÷ 100; bar colour = gradient (XNA Blue, LightBlue,
  Orange, Red) by the bar's height ratio. Above the optimal max: a filled rectangle from
  the top down to the optimal-max line in XNA Red × sin(5 t) × 0.7; below the optimal min:
  from the optimal-min line to the bottom, same colour. Range indicator sprite at the
  optimal min and max heights (scaled to the width).
- **Graph**: drawn into (rect x, y, w, h − int(5 y)) with a scissor; max = max(10000,
  max of the load graph); horizontal step = w ÷ 23; x offset = graph timer ÷ 500 gives a
  smooth scroll; each graph is drawn from the right edge leftwards as line segments with
  the `GraphLine` sprite (width 5), output graph first (Goldenrod), then load graph
  (LightSteelBlue).
- Boost buttons: `reactor.md` §6 (unsent changes, send timer := 0, boost := ±25; the
  boost sound plays from the item's position when |boost| ≤ 22.5 and the new |boost| >
  22.5 — on clicks and on server messages).

### 5.4 Rectangles (1920×1080; frame not moved — the full-screen container frame only
clamps, §2.4)

frame (672, 297, 960, 486); padded (697, 328, 910, 430); left column (697, 328, 499, 430);
right column (1208, 328, 399, 430); fuel window (557, 297, 96, 364); fuel inventory area
(582, 328, 46, 308); help button (1605, 302, 22, 22); drag icon (672, 304, 960, 14);
settings (677, 302, 22, 22). Derived ±1 (layout groups):

| Element | Rectangle |
|---|---|
| top-left row | 697, 328, 499, 86 |
| critical heat / critical output / critical low temp | 697, 351, 150, 40 / 847, 351, 150, 40 / 997, 351, 200, 40 |
| horizontal line (left) | 697, 419, 499, 2 |
| meter area | 697, 426, 499, 241 |
| fission title / meter / slider | 710, 426, 219, 36 / 697, 466, 244, 145 / 697, 617, 244, 30 |
| turbine title / meter / slider | 959, 426, 219, 36 / 946, 466, 244, 145 / 946, 617, 244, 30 |
| button rows | 697, 671, 499, 42 and 697, 715, 499, 42 |
| buttons (x, width 124) | 697, 822, 947, 1073 |
| top-right row | 1208, 328, 399, 86 |
| auto-temp switch / light | 1218, 333, 30, 77 / 1257, 351, 166, 40 |
| power area / power frame | 1440, 328, 166, 86 / 1485, 333, 77, 77 |
| power light / power button | 1490, 322, 66, 23 / 1493, 346, 61, 57 |
| horizontal line (right) | 1208, 418, 379, 2 |
| bottom-right row | 1208, 424, 399, 334 |
| boost up / temperature meter / boost down | 1218, 424, 38, 38 / 1218, 465, 38, 251 / 1218, 718, 38, 38 |
| load text / graph frame / output text | 1262, 424, 344, 40 / 1262, 469, 344, 243 / 1262, 717, 344, 40 |
| graph | 1280, 471, 309, 238 |

### 5.5 Inputs summary

Mouse on sliders, switch, buttons; arrow keys (Left/Right fission, Up/Down turbine) with
run/crouch rates while the mouse is over the padded area, the reactor is on and not
automatic, and no text box has keyboard focus (`reactor.md` §7.1).

### 5.6 Infographic (help)

Created once per opening (no-op if already shown): a full-size child of the frame filled
with black at alpha 0.75 (not focusable), a matching dim rectangle over the fuel window,
arrows (size int(70 × GUI scale), styles `InfographicArrow` / `InfographicArrowCurved`)
pointing at the fuel window, the boost-down button, the auto-temp switch, the power
button, both sliders and the graph (two), tooltips (GL §7 drawing) with text keys
`infographic.reactor.fuelslots`, `.fissionrate` (at the button area), `.temperature`,
`.automaticcontrol`, `.power`, `.load`, and a close button (size (200, 50) × GUI scale,
anchor TopRight pivot BottomRight, absolute offset (0, −50 × GUI scale), text
`closeinfographic`). Closed by the button or when the controlled character deselects the
item. A tutorial flag can trigger it from the HUD update while the frame is visible.

---

## 6. Navigation terminal (`Steering` + `Sonar` + `CustomInterface`)

### 6.1 Components and frames (vanilla `navterminal`; `shuttlenavterminal` differs only
in the custom interface frame)

| Component | Frame | Flags |
|---|---|---|
| `Steering` | `relativesize` 0.55,0.59, Center, `relativeoffset` 0.14,−0.05, style `OuterGlow`, `color` 0,0,0,0.8, `draggable` false | `linkuitocomponent` Sonar, `allowuioverlap`, `hudlayer` −1 |
| `Sonar` | same rectangle, **no style** (transparent, not focusable), `draggable` false | `allowuioverlap`, `hudlayer` −2 |
| `CustomInterface` | `relativesize` 0.15,0.18, anchor CenterLeft, pivot TopLeft, `relativeoffset` 0.214,0.001, `ItemUI` (shuttle: 0.15,0.1, offset 0.1125,0.001) | `allowuioverlap`; three buttons "Signal out #1…#3" on `signal_out1…3` |
| `ConnectionPanel`, `Repairable` | §15, §14 | `hudpriority` 10 |

All three are only clamped to the screen (overlap allowed). Active order (layer
descending): custom interface, steering, sonar — the sonar frame is updated and drawn
last. To keep the steering display above the sonar picture, the steering component (on
item load) hides its own steering area and draws it, and that area's children, from the
sonar view's draw callback (§6.6).

### 6.2 Sonar control box (sonar with steering)

The sonar builds a control box of relative size (0.33, 0.32) of its frame, style `ItemUI`,
then moves it to anchor/pivot TopRight with relative offset (0.025, 0) (mirrored: 2.5 % of
the frame width left of the right edge). Inside (padded = box size − margin, Center,
offset (0, 3)):

| Element | Parent | Rel. size | Anchor, offsets | Style / text |
|---|---|---|---|---|
| mode area | padded | 1, 0.4694 | TopCenter | none |
| mode switch | mode area | 0.2, 1 | TopLeft | `SwitchVertical`, click sound `UISwitch` |
| mode right side | mode area | 0.7, 0.8 | CenterLeft, rel. (0.2, 0) | none |
| passive light | right side | 1, 0.45 | TopLeft | `IndicatorLightRedSmall`, `SonarPassive`, tooltip `SonarTipPassive`, disabled, initially lit |
| active light | right side | 1, 0.45 | BottomLeft | `SonarActive`, tooltip `SonarTipActive` |
| lower area | padded | 1, 0.4694 | BottomCenter | none |
| zoom row | lower area | 1, 0.45 | TopCenter | none |
| zoom label | zoom row | 0.3, 0.6 | CenterLeft | `SonarZoom`, `SubHeadingFont`, right-aligned |
| zoom slider | zoom row | 0.5, 0.8 | CenterLeft, rel. (0.35, 0) | `DeviceSlider`, bar 0.15, horizontal, no step |
| divider | padded | 0.8, 0.01 | Center | `HorizontalLine` (height 2) |
| directional row | lower area | 1, 0.45 | BottomCenter | none |
| directional switch | dir. row | 0.3, 0.8 | CenterLeft | `SwitchHorizontal` |
| directional label | dir. row | 0.7, 1 | CenterRight | `SonarDirectionalPing`, `SubHeadingFont`, centre-left |

Labels (passive, active, zoom, directional, scanner) are normalized together.

**Mineral scanner** (sonar `HasMineralScanner`, e.g. from an upgrade; set at load or later):
the box height × 1.25, mode area height × 0.8, divider relative offset (0, −0.1), lower area
height × 1.2, zoom row height × 2/3, directional row height = zoom row height and
re-anchored Center, plus a scanner row (1 × zoom row height, BottomCenter) with a
`SwitchHorizontal` switch (0.3, 0.8, CenterLeft; selected = use mineral scanner) and the
label `SonarMineralScanner` (0.7, 1, CenterRight). With steering, the box is then raised
by whole pixels (absolute offset (0, −k)) until its bottom is not below the steering
control box's top.

### 6.3 Steering control box

Relative size (0.33, 1 − 2 × 0.32) of the steering frame, anchor CenterRight, `ItemUI`.
Padded = size − margin, Center, offset (0, 3):

| Element | Parent | Rel. size | Anchor, offsets | Style / text |
|---|---|---|---|---|
| mode area | padded | 1, 0.4 | TopLeft | none |
| mode switch | mode area | 0.2, 1 | TopLeft | `SwitchVertical`, `UISwitch`, selected = autopilot |
| right side | mode area | 0.8, 0.8 | CenterLeft, rel. (0.2, 0) | none |
| manual light | right side | 1, 0.45 | TopLeft | `IndicatorLightRedSmall`, `SteeringManual`, disabled |
| autopilot light | right side | 1, 0.45 | BottomLeft | `SteeringAutoPilot`; both normalized |
| autopilot box | padded | 0.75, 0.62 | BottomCenter | `OutlineFrame` |
| autopilot padded | box | 0.92, 0.88 | Center | none |
| maintain position | autopilot padded | 1, 0.333 | TopCenter | radio `GUIRadioButton`, `SmallFont`, text `SteeringMaintainPos` limited (§2.8) to int(0.75 × padded width) px |
| level start | autopilot padded | 1, 0.333 | Center | text = start location name (limited), "" without one |
| level end | autopilot padded | 1, 0.333 | BottomCenter | end location name (limited), "" without one or in an outpost level; visible only when the session has an end location |

The three radio boxes: not fixed size, max size (∞, padded height div 3), min size 0;
texts auto-scaled vertically (not horizontally) and normalized; one radio group
(maintain, start, end) initially selecting maintain if set, else start if set, else end.
On the first HUD update, if the item's sub is flipped horizontally, the start box is moved
to the end of its parent's child list (no visible change: the parent is not a layout
group; only draw order — reproduce).

### 6.4 Status box and docking box

- **Status box**: relative size (0.33, 0.32) of the steering frame, anchor BottomRight,
  rel. offset (0.025, 0), `ItemUI`; padded = size − margin, Center, offset (0, 3). Three
  rows (1, 0.333, TopCenter) with relative y offsets 0, 0.343, 0.686. Each row: a
  horizontal group (CenterLeft, stretch, spacing 0.01) of left cell (0.45, 1), centre cell
  (0.15, 1), right cell (0.4, 0.8). Left: label (`SubHeadingFont`, right-aligned, wraps if
  it contains a space); centre: unit (`Font`, centred, no padding); right:
  `DigitalFrameDark` frame filling the cell with the value text (0.85 × 0.85, Center,
  `DigitalFont`, `TextColorDark`, right-aligned). Each column's texts are normalized.
  Rows: `DescentVelocity`/`KilometersPerHour`/value −(sub velocity y) × 3.6 (m/s → km/h;
  velocity in display units ÷ 100 = m/s) formatted "0.0"; `Velocity`/`KilometersPerHour`/
  velocity x × 3.6 ("0.0", negated when the sub is flipped); `Depth`/`Meter`/int(real
  depth) (no level: −world y ÷ 100; end biome: every 5 s for 0.5 s a random integer in
  −9000…8999 (unsynced), else the text "ERROR"). No controlled sub → velocity 0, depth
  −1000.
- **Docking box**: relative size (0.33, 0.32) with scale basis smallest (both sides from
  min(frame w, h)), anchor BottomRight, rel. offset (0.075, −0.05) (mirrored: left and
  **down**), no style. Docking button: (0.6, 0.6), Center, `PowerButton`, text
  `label.navterminaldock` (fallback `captain.dock`) / `label.navterminalundock` (fallback
  `captain.undock`), `SubHeadingFont`, label max width int(0.7 × button width), horizontal
  auto-scale. Four nudge buttons, size from the `DockingButtonUp` sprite (149 × 52, default
  if missing) × (0.6 × GUI scale × 1.1), truncated: up (`DockingButtonUp`, TopCenter),
  down (`DockingButtonDown`, BottomCenter) horizontal size; left (`DockingButtonLeft`,
  CenterLeft), right (`DockingButtonRight`, CenterRight) with the size transposed.
- Visibility each HUD update: docking box shown iff docking mode (`engine-steering.md`
  §11), status box iff not; if not in docking mode but a port reachable from
  `toggle_docking` is docked: undock text, docking box shown, status hidden, orange
  circular flash + pulsate (1 → 1.2) whenever the previous flash has ended. In docking
  mode with ports within the source port's distance tolerance: dock text, blue circular
  flash (0.5 s) + pulsate. Otherwise dock text. Status effects that disable the controls
  (`DisableControls`) also force docking mode off.

### 6.5 Docking button and nudges (hooks)

- Docking button (no controlled character → nothing): if any mission forbids undocking →
  message box `undockingdisabledbymission`. In a campaign: undocking from the outpost of
  an outpost level → (unfinished objectives → yes/no prompt
  `CampaignExitTutorialOutpostPrompt`) → subs-left-behind check (main sub would be left →
  message `leavesubbehind.cantleavemainsub` under title `exitlocation`; others → yes/no
  `LeaveSubBehind`/`LeaveSubsBehind`) → for the main sub an undock prompt
  `campaignundockprompt` with "leave location" (opens the campaign map; disabled when
  leaving is disallowed) and "undock"; the prompt closes itself if the port gets undocked.
  Docking to the level's start/end outpost when allowed → optional leave-subs-behind
  prompt (`enterlocation`). All other cases: send the docking signal. Campaign flows are
  hooks for the campaign spec.
- Sending the docking signal: single player → `1` on `toggle_docking` with the controlled
  character as sender; multiplayer client → client event with "docking pressed"
  (`engine-steering.md` §14).
- Nudge button: if not (autopilot and maintain position): autopilot on, position to
  maintain := sub world position; maintain position := true; position += direction ×
  500 ÷ zoom (up = +y); unsent changes.

### 6.6 Steering view (drawn inside the sonar view)

- Steering area: custom component of relative size (1.09 × min(relative horizontal aspect
  ratio, 1)) on both axes with scale basis smallest, anchor CenterLeft of the steering
  frame; the sonar view has the same rectangle (§7.1). Steer radius = area width ÷ 2,
  overwritten by the sonar each HUD update (§7.4).
- Children of the steering area (drawn after the steering graphics): ice-spire warning
  (0.5, 0.25, anchor Center pivot TopCenter, `NavTerminalIceSpireWarning`, `gui.Red`,
  `SubHeadingFont`, centred, black × 0.8 background, wrapping), pressure warning (same
  rectangle, no wrap), tip (0.5, 0.1, anchor BottomCenter pivot TopCenter, style
  `GUIToolTip`, `Font`, centred, wrapping, horizontal auto-scale).
- Drawing (only with power): origin = area centre. Manual mode: input point = the
  steering input ÷ 100 mapped from the square to the disc (FG-squircular mapping: for
  (x, y) with length L > 0, multiply each component by √(x² + y² − x²y²) ÷ L) × 100 px,
  y flipped; the `SteeringIndicator` sprite (NavUI 0,135,362,16, origin 0,0.5) is drawn
  from the origin towards it, white, x scale = length ÷ 362, y scale 1 (fallback: grey
  line + 10 px white square). If the mouse is inside the area inset by 20 px: an 8 × 8 red
  (`gui.Red`) outline square (thickness 2) at the input point. Autopilot with a position
  to maintain (and no start/end destination): offset = (position − sub position) ×
  sonar display scale, y flipped, length clamped to (inset width ÷ 2); the
  `MaintainPosIndicator` sprite (NavUI 50,0,60,61) at that point in `gui.Orange` ×
  (0.5 + (sin(5 t) + 1) ÷ 4), scale 0.5 × zoom; the `MaintainPosOriginIndicator` (NavUI
  0,0,50,54) at the origin in `gui.Orange`, scale 0.5 × zoom. Always: target velocity ÷ 100
  mapped to the disc × 90 px, drawn with the same indicator sprite in XNA Gray, y scale
  0.7 (fallback: CadetBlue 2 px line). The 100/90 px lengths are not scaled by GUI scale.
- Mouse: inside the area (and Deselect not held/hit) → character controls disabled.
  Within the steer radius of the centre, not disabled by status effects, primary button
  held, no command interface, tab menu, campaign UI or default message box open: offset
  = mouse − centre (y up); autopilot without a start/end destination → position to
  maintain := sub world position + offset ÷ sonar display radius × sonar range ÷ zoom (no
  sub: the item's sub or item position); else steering input := offset (setter clamps,
  `engine-steering.md` §14); unsent changes, user := controlled character.
- Keyboard (manual, controls disabled by the mouse rule, no text focus):
  `engine-steering.md` §14 (adjust speed from `helm`; run key: input += dir × 200 dt;
  else accumulating nudge rate 5/s up to 0.2, decaying by (1 − 5 dt)).
- Tips and warnings (HUD update): without power the tip shows `SteeringNoPowerTip` and
  nothing else updates (return). Else tip visible iff autopilot, text
  `SteeringAutoPilotMaintainPosTip` / `SteeringAutoPilotLocationTip` with
  `[locationname]` = start or end location name (fallback literal "Start"/"End").
  Autopilot in docking mode: the position to maintain follows the target sub's velocity.
  Pressure warning: needs a loaded level; visible during 0.8 s of every second when the
  sub's depth > level crush depth − 500 and > sub crush depth − 500; text
  `SteeringDepthWarning` when at damage depth, else `SteeringDepthWarningLow` with
  `[crushdepth]`. Ice-spire warning: no pressure warning, the autopilot's ice-spire flag
  (set while avoiding a damaging cell it moves towards), blinking the same way.

### 6.7 Steering network and rates

State changes mark unsent changes; the steering update sends at most every 0.1 s
(`engine-steering.md` §14). Docking ports reachable from `toggle_docking` are re-collected
every 1 s on the client (ignoring inactive relays, not traversing backwards); docking
mode is recomputed every HUD update (`engine-steering.md` §11; approaching the end
outpost within 2000 px triggers a hint, hook).

### 6.8 Rectangles (1920×1080)

| Element | Rectangle |
|---|---|
| steering frame = sonar frame | 700, 168, 1056, 637 |
| sonar view = steering area | 700, 139, 694, 694 |
| sonar control box / padded | 1382, 168, 348, 203 / 1407, 199, 298, 147 |
| mode area / switch / right side | 1407, 199, 298, 69 / 1407, 199, 59, 69 / 1466, 206, 208, 55 |
| passive / active light | 1466, 206, 208, 24 / 1466, 237, 208, 24 |
| lower area / zoom row | 1407, 277, 298, 69 / 1407, 277, 298, 31 |
| zoom label / zoom slider | 1407, 283, 89, 18 / 1511, 280, 149, 24 |
| divider | 1437, 271, 238, 2 |
| directional row / switch / label | 1407, 315, 298, 31 / 1407, 318, 89, 24 / 1497, 315, 208, 31 |
| steering control box / padded | 1408, 372, 348, 229 / 1433, 403, 298, 173 |
| mode area / switch / right side | 1433, 403, 298, 69 / 1433, 403, 59, 69 / 1492, 410, 238, 55 |
| manual / autopilot light | 1492, 410, 238, 24 / 1492, 441, 238, 24 |
| autopilot box / padded | 1471, 469, 223, 107 / 1480, 475, 205, 94 |
| maintain / start / end radio (±1) | 1480, 475, 205, 30 / 1480, 507, 205, 30 / 1480, 539, 205, 30 |
| status box / padded | 1382, 602, 348, 203 / 1407, 633, 298, 147 |
| status rows | 1407, 633 / 683 / 733, 298, 48 |
| row cells (±1, y relative to row) | left x 1407 w 132 h 48; centre x 1542 w 44; right x 1588 w 117 h 38 at +5 |
| docking box / button | 1467, 633, 210, 203 / 1509, 674, 126, 121 |
| nudge left / right / up / down | 1467, 685, 34, 98 / 1643, 685, 34, 98 / 1523, 633, 98, 34 / 1523, 802, 98, 34 |
| warnings (ice, pressure) / tip | 874, 486, 347, 173 / 874, 833, 347, 69 |
| sonar signal warning | 700, 313, 694, 173 |
| custom interface frame | 410, 541, 288, 194 (§12.4) |

---

## 7. Sonar display (`Sonar`, shared by the nav terminal and the sonar monitor)

Simulation side and network: `sonar.md`. This section covers the client view.

### 7.1 Geometry

- Sonar view: a custom component (draw callback). Standalone sonar: relative size 0.7 on
  both axes with scale basis both-height, anchor BottomRight (§8). With steering (or
  `RightLayout`): scale basis smallest, anchor CenterLeft, relative size (1.09 × min(rel.
  horizontal aspect ratio, 1)) on both axes.
- The sonar frame itself is not focusable; the view is focusable only while the mouse is
  inside its inscribed circle (re-evaluated each HUD update).
- Display: centre = view centre; **display radius** R = view width ÷ 2 × (1 − 0.2) — the
  border fraction is the constant 0.2 (the XML `displaybordersize` is never read);
  **display scale** = R ÷ range × zoom (`sonar.md` §9). Nav terminal at 1920×1080:
  R = 277.6.
- Transducer centre: without transducers (or none connected) → the sub's world position
  if the item is static inside a sub, else the item's; with transducers: the first
  transducer's sub position unless "centre on transducers", else their mean. A display
  offset (eased by 10 % per HUD update) shifts the view to the midpoint of the docking
  source and target ports in docking mode, back to 0 otherwise.

### 7.2 Controls

- Mode switch: toggles selected; mode := active if selected else passive; multiplayer:
  unsent changes + correction delay. Setting the mode refreshes: switch selected, passive
  light = passive, active light = active, directional switch = directional flag, scanner
  switch = use scanner; a mode change also resets the passive-ping radius.
- Zoom slider: zoom := lerp(1, 4, position); also the mouse wheel adds wheel delta ÷
  1000 to the position (and runs the move handler) when the mouse is inside the view
  rectangle and nothing is under the mouse, or the view, the steering frame or one of its
  descendants is. Zoom setter clamps to [1, 4]
  and moves the slider. On item load the slider is set from zoom.
- Directional switch: toggles the directional flag. Directional ring (only when
  directional): inner radius = view width ÷ 2 − (button sprite width × view width ÷
  background sprite width) (= 347 − 91 × 694 ÷ 1024 ≈ 285.3 for the nav terminal), outer =
  view width ÷ 2; pressing the primary button inside the ring **on the button** (within
  ±15° of the ping direction) starts a drag; while held, ping direction := unit vector of
  (mouse − centre), wrapped to 0…2π (marks unsent changes); release ends.
- Mineral scanner switch: toggles "use mineral scanner".
- Client sends (multiplayer): from the HUD update when unsent changes and the network
  timer ≤ 0 (then timer := 0.1 s); format `sonar.md` §8.

### 7.3 Steer radius coupling

Each HUD update, with a steering component and directional button sprites: steer radius
:= −1 (disables steering clicks) while directional and dragging the ring; else the ring's
inner radius when the primary button was pressed this frame or is not held; else full
view half-width (so a drag that started inside keeps steering out to the edge).

### 7.4 Draw order (each frame)

1. `ScreenBackground` sprite centred, scaled to the view width (÷ sprite width).
2. Directional: `DirectionalPingBackground` scaled likewise and the directional button
   sprite (index 2 while dragging, 1 when hovering the button, else 0) rotated to the ping
   direction.
3. Current ping (if any): directional → `DirectionalPingCircle` rotated to the ping
   direction, scale R ÷ sprite width × state, colour white × (1 − state); else
   `PingCircle` scale (2R ÷ sprite width) × state, white × (1 − state).
4. Signal strength s = 1 without transducers, else the maximum transducer signal strength.
5. Blips (§7.6), additive blending.
6. If the item is in a sub and the sonar does not detect sub walls: docking ports and the
   docking indicator (§7.7), then the connected subs' hull outlines: each hull-vertex edge
   (sim units × display scale × 100, y flipped) clipped to the display circle, XNA
   LightBlue × s × 0.5, width 4. Otherwise the display offset is reset.
7. Directional sector lines (two lines from the centre at ±15° of the ping direction,
   length R, XNA LightCyan × 0.2 × v, width 3), v = 1 when directional and active, else a
   fade timer.
8. `ScreenOverlay` sprite.
9. If s ≤ 0.5: signal warning text (`SonarNoSignal` in XNA Red when s ≤ 0, else
   `SonarSignalWeak` in XNA Orange), visible; **stop** (no markers). Else hide it.
10. Markers (§7.8).

Line sprites: a `LineSprite` child sprite if given (vanilla none) else plain lines.

### 7.5 Pings and passive pings (HUD update)

- Blips age: fade timer −= dt × lerp(0.5, 2, distortion), distortion = clamp(1 −
  condition ÷ max condition, 0, 1); position += velocity × dt; removed at fade ≤ 0.
- Every active ping: radius on display = R × state ÷ zoom; disruptions refreshed every
  0.2 s (level hook); generate blips between the previous and current radius (§7.6) with
  range ÷ zoom, strength 2.
- Long-range blips every 10 s for distant creatures (character `DistantSonarRange`; hook,
  `sonar.md` §9).
- Passive pings unless an active ping is running in active mode: radius fraction p =
  time mod 1 s; for each AI target with a positive finite sound range (characters hidden
  in sonar and conscious skipped): with r = sound range × on-sonar multiplier, if the
  distance from the transducer centre is within √2 r and lies between the previous and
  current p × range and the random draw passes (`sonar.md` §9), ping from the target
  (radius r × display scale, passive, strength 0.5, sector-limited by the target) and, if
  the transducer centre is in the target's sector, add a blip at the target (fade 1,
  scale clamp(r ÷ 2000, 1, 5)).
- This runs whether or not the sonar has power (derived; §19).

### 7.6 Blip generation and drawing (no-level parts)

- Lines (hull edges of other subs; own and connected subs are skipped unless the sonar
  detects sub walls; inside a hull with wall detection: the four hull edges only, line
  step 50, z step 5, strength 2): walk the segment with steps (line step ÷ zoom) × U(0.8,
  1.2); skip points outside the display or outside the ping annulus or in a disrupted
  direction; then emit up to a column of blips outward from the point (z step growing by
  0.5 ÷ zoom per blip, alpha starting at strength × U(1.5, 2), first step −0.5 (max 1.5),
  then −0.1 per blip), each jittered by U-vector(150 ÷ zoom), fade = alpha × (1 − distance
  ÷ range), scale 1 + (distance + z) ÷ R; active pings drop blips outside the display or
  outside the directional sector; closer weaker blips within 200 ÷ zoom are replaced.
  Other subs' edges: step 200, z step 2, strength 1, own-sub vertices jittered by 500
  (vanilla: own sub is normally skipped). Pinging from inside another sub's docked borders
  (or an outpost that always shows structures): that sub's walls and closed doors (door
  blip colours) instead.
- Sonar-visible items (prefab sonar size > 0, outside hulls, not hidden in a container),
  characters outside hulls (whole body when simplified physics, else per limb) produce
  single blips with fade and scale from size/mass (clamped), subject to the same
  visibility rules; spotting a character fires a hint (hook).
- Level walls, level bottom/top edges, triggers, flows, spores, disruptions, minerals:
  level spec hooks (constants in the reference; not needed for a test sub).
- Drawing a blip: strength = clamp(fade ÷ 2 × s, 0, 1); with distortion d, each axis is
  mirrored when U(0.5, 2) < d; blips outside the display are killed; scale = (strength +
  3) × blip scale × 0.08 × √zoom × (view width ÷ 700); colour = gradient by strength over
  the blip type's colour list (below), × blip alpha; drawn twice: once with the blip's
  size × scale × 0.5 rotated to its rotation (or the direction from the centre), once at a
  jittered position (U(0, 1) along, U(−scale, scale) across) with colour × 0.5 and uniform
  scale. All random draws use the unsynced client RNG.

| Blip type | Colour gradient (RGBA) |
|---|---|
| Default | transparent, (0,50,160), (0,133,166), (2,159,30), white |
| Disruption | transparent, (254,68,19), (255,220,62), white |
| Destructible | transparent, (94,114,73)×0.8, (255,236,151)×0.8, (242,243,194)×0.8 |
| Door | transparent, (73,78,86), (66,94,100), (47,115,58), white |
| LongRange | transparent, transparent, (254,68,19)×0.8, transparent |

### 7.7 Docking ports and indicator

- Docking mode with an active source: indicator first. Focus = midpoint of source and
  target ports with x := target x. With display positions of both ports, d = source −
  target (display), sector = lerp(10°, 45°, clamp(distance ÷ assist threshold, 0, 1)),
  ready = |Δx|, |Δy| within the target port's tolerance. Lines (clipped to the display):
  centre line from the target along d of length cos(sector) × R (XNA Green when ready,
  else white × 0.2, width 2); two sector edges at ±sector, length R (white × 0.2); tick
  marks every 0.1 × zoom along the centre line (±3 px across, width 3). Ready: a pulsing
  cross at the ports' midpoint (half-length sin(5 t) × 0.75 R, XNA Green × 0.8, width 3).
  Not ready: two lines at ±0.75 sector, length centre length ÷ cos(0.75 sector), XNA Green
  × 0.8 if inside the tolerance or the approach angle is within that sector, else XNA Red
  × 0.8.
- Every docking port (not above the level, not hidden, in a sub, not a wreck; shown if
  its sub shows sonar markers, or is the sonar's sub, an outpost or a beacon; enemy-team
  ports hidden unless friendly NPC, respawn shuttle, outpost or beacon; outpost-internal
  docked pairs hidden) within R: a line through the port along its axis (half length =
  port size × display scale, extended by zoom px): black × s × 0.5 width int(5 zoom), then
  XNA Green × s width int(2.5 zoom).

### 7.8 Markers

Drawn only with signal strength > 0.5, in this order: AI targets with a sonar label
(detectable, sound range > 0, transducer within sound range × on-sonar multiplier; radius
0.975 R); level start/end locations, caves, PvP enemy, mission labels (level/session
hooks); mineral clusters (active mode, scanner on, powered; text only on mouse-over); other
loaded subs that show sonar markers (not connected, not above the level, opposing team
hidden; icon `shuttle` or `submarine`; radius 0.95 R).

A marker: distance = straight-line distance; beyond the sonar range the label uses a
path-finding distance over waypoints, cached and refreshed after a random 1–5 s (4–7 s
when unreachable) (level hook). Position = offset × display scale (y flipped), clamped to
the given radius along its direction, truncated to whole pixels. Alpha: inside the radius
= max(normalised distance − 0.4, 0) + (150 − mouse distance) ÷ 150 when the mouse is
within 150 px; outside = 1; "text only on mouse-over" → 0 unless the mouse is within 5
px. Icon: the matching `<icon identifier>` sprite of the sonar element with its colour,
else a 6 × 6 red outline square (thickness 2). Label (alpha > 0): name wrapped to 150 px
(`SmallFont`) + line break + `meterformat` with `[meters]` = int(distance ÷ 100); text
alpha = clamp(1.5 − distance ÷ 50000, 0.5, 1); drawn at (x + 10, y) in XNA LightBlue ×
text alpha × alpha on a black × text alpha × 0.8 × alpha background with 2 px padding,
`SmallFont`. The label moves to the left of the marker (x − text width − 10) when the
marker points left **or** its right end passes the frame's **left** edge — always true
inside the display — provided that keeps it on screen (x − text width > 0). Reproduce:
labels are effectively always on the left.

### 7.9 Level-dependent hooks

Disruption directions, level objects (every 1 s within range × zoom), water-flow and spore
blips, outside-level flow blips, mineral clusters (cached per level, `ore` tag), cave and
location markers, path-finding marker distances, docking zoom steps (zoom slider forced
to ≥ 0.25 / 0.5 / 0.25 of its range when the docking distance crosses 1, 0.75, 0.5 ×
threshold; `sonar.md` §8) — follow-up level/sonar-display spec.

---

## 8. Sonar monitor (`sonarmonitor`, standalone sonar)

### 8.1 Frame

`relativesize` 0.6,0.60, Center, `relativeoffset` 0.12,−0.05, `OuterGlow`, `color`
0,0,0,0.8, draggable, `allowuioverlap`, `hudlayer` −1. The drag handle is moved into the
control box (parent := control box, resized to it, first child), so only the box drags
the frame.

### 8.2 Layout

- Control box: relative size (0.46, 0.4) of the frame, anchor BottomLeft, `ItemUI`; when the
  screen is not narrower than 16:9 (aspect-ratio difference ≤ 0): max size
  (int(380 × x scale), int(300 × y scale)). Inside: as §6.2 (same element tree).
- View: relative 0.7 × 0.7 with scale basis both-height, anchor BottomRight; when the
  relative horizontal aspect ratio > 0.75: relative offset (0.13 × that ratio, 0)
  (mirrored: left of the right edge).
- Signal warning (both layouts): (1, 0.25) of the view, anchor Center, pivot BottomCenter,
  `LargeFont`, XNA Orange, centred.

### 8.3 Rectangles (1920×1080)

frame (614, 162, 1152, 648); control box (614, 551, 380, 259); padded (639, 582, 330,
203); mode area (639, 582, 330, 95); mode switch (639, 582, 66, 95); right side (705, 591,
231, 76); passive (705, 591, 231, 34); active (705, 633, 231, 34); lower area (639, 690,
330, 95); zoom row (639, 690, 330, 42); zoom label (639, 699, 99, 25); zoom slider (754,
695, 165, 33); divider (672, 682, 264, 2); directional row (639, 743, 330, 42); switch
(639, 748, 99, 33); label (738, 743, 231, 42); view (1164, 357, 453, 453); signal warning
(1164, 470, 453, 113); drag icon (614, 558, 380, 14); settings (619, 556, 22, 22).
R = 181.2.

---

## 9. Batteries and supercapacitors (`PowerContainer`)

### 9.1 Frames

`battery`, `shuttlebattery`, `supercapacitor`: `relativesize` 0.25,0.23, `minsize` 350,200,
Center, `ItemUI`. The `battery` also has a selectable `ItemContainer` window
(`relativesize` 0.2,0.2, Center, `relativeoffset` 0,0.2, `ItemUI`; IH §4) — both are active
together and the layout moves them apart (§9.4). (`ethanolpowergenerator` has no frame.)

### 9.2 Element tree

| Element | Parent | Rel. size | Anchor, offsets | Style / text |
|---|---|---|---|---|
| padded | frame | 0.75, 0.75 | Center | none |
| upper area | padded | 1, 0.4 | TopCenter | none |
| lower area | padded | 1, 0.6 | BottomCenter | none |
| rate row | upper | 1, 0.4 | TopLeft | none |
| rate label | rate row | 0.4, 0 (height = text) | CenterLeft | `rechargerate`, `SubHeadingFont`, centre-left |
| rate value | rate row | 0.6, 1 | CenterRight | `Font` (→ `SmallFont` if the initial text is too wide), right-aligned |
| slider holder | upper | 0.9, 0.4 | BottomCenter | **default `GUIFrame` style** |
| warning fill | holder | 0.95, 0.9 | Center | custom; only if a recharge warning level > 0 |
| recharge slider | holder | 1, 1 | Center | `DeviceSliderSeeThrough`, bar 0.15, step 0.1, bar max size = its height (square knob) |
| charge row | lower | 1, 0.4 | TopLeft | none |
| charge label | charge row | 0.4, 0 | CenterLeft | `charge`, tooltip `PowerTransferTipPower` |
| charge value | charge row | 0.6, 1 | CenterRight | `Font`/`SmallFont` as above |
| charge bar | lower | 1.1, 0.5 | BottomCenter, rel. (0, 0.1) (moves up) | progress bar `DeviceProgressBar`, bar size 0 |

### 9.3 Bindings

- Rate value = "int(round(current consumption)) `kilowatt` (int(round(recharge ratio ×
  100)) %)", ratio = recharge speed ÷ max recharge speed.
- Charge value = "int(round(charge))/int(effective capacity) `kilowattminute` (round
  percentage %)".
- Warning fill (supercapacitor: low 0.5, high 0.75): `gui.Orange` from low × width to the
  right end, then `gui.Red` from high × width to the right end.
- Slider position = recharge speed ÷ max (set on item load and on server messages);
  moving it: new speed = max × position; ignored if within 0.1 of the current; else
  recharge speed := value (setter rounds, `power.md` §6.1), client event + correction
  delay. Step 0.1 → 11 positions.
- Charge bar: progress = charge ÷ effective capacity (1 when capacity ≤ 0); colour each
  HUD update = gradient (XNA Red, Orange, Green) by that ratio.
- Network: `power.md` §13.2.

### 9.4 Rectangles

Battery (with its container window; overlap prevention moves the battery frame up 10 px
and the container down 10 px in one round, §2.4): frame (720, 406, 480, 248) (before:
416); container window (768, 658, 384, 216) (before: 648); padded (780, 437, 360, 186);
upper (780, 437, 360, 74); lower (780, 512, 360, 111); rate row (780, 437, 360, 29); rate
value (924, 437, 216, 29); slider holder (798, 482, 324, 29); charge row (780, 512, 360,
44); charge value (924, 512, 216, 44); charge bar (762, 557, 396, 55); drag icon
(720, 413, 480, 14); settings (725, 411, 22, 22). Supercapacitor (no container): all +10
in y (frame (720, 416, 480, 248)); warning fill (807, 493, 307, 26).

### 9.5 In-world charge indicator (drawn with the item)

Not part of the HUD: drawn every frame on the item sprite (depth just in front of the
item). Indicator rectangle = (indicator position, indicator size) × item scale, relative
to the sprite's top-left, flipped with the item (if the prefab can flip on that axis) and
rotated with it; skipped when either scaled size ≤ 2. If charge > 0 and capacity > 0: a
filled bar of length (size − 2) × clamp(charge ÷ capacity, 0, 1) along the long axis
(`ishorizontal`), from the left (or right when `flipindicator`) / from the bottom (or top
when flipped), colour = gradient (XNA Red, Orange, Green). Then a 1 px black outline inside
the rectangle. Vanilla: battery (65,33)/(34,46) vertical; shuttle battery (21,12)/(54,35)
horizontal; supercapacitor (53,11)/(47,10) horizontal.

---

## 10. Junction boxes and relays (`PowerTransfer`, `RelayComponent`)

### 10.1 Frames

`junctionbox`, `junctionbox_tutorial`, selectable `relaycomponent`: `relativesize` 0.2,0.14,
`minsize` 450,160, Center, `ItemUI`. Docking ports/hatches have no frame. Rebuilt on
resolution change.

### 10.2 Contents

Content frame (frame size − margin, Center, offset (0, 3), not focusable):
- lights column (vertical group, 0.4 × 1, CenterLeft, stretch): three indicator lights
  (1 × 0.33): powered (`IndicatorLightGreen`, `PowerTransferPowered`), high voltage
  (`IndicatorLightRed`, `PowerTransferHighVoltage`, tooltip `PowerTransferTipOvervoltage`),
  low voltage (`IndicatorLightRed`, `PowerTransferLowVoltage`, tooltip
  `PowerTransferTipLowvoltage`); labels normalized.
- text column (0.58 × 1, CenterRight): power display (digital display §2.8, 1 × 0.5,
  TopLeft, left label `PowerTransferPowerLabel`, unit `kilowatt`, tooltip
  `PowerTransferTipPower`) and load display (BottomLeft, `PowerTransferLoadLabel`,
  `kilowatt`, `PowerTransferTipLoad`). Left labels normalized; value texts normalized
  (horizontal and vertical); unit labels normalized.

### 10.3 Bindings (HUD update and draw)

- Voltage v = the first power connection's grid voltage (0 without a grid).
- Powered light = active and v > 0; high voltage = blink phase (time mod 0.5 < 0.25) and
  powered and v > 1.2; low voltage = blink phase and powered and v < 0.8.
- Power value = round to integer of: junction box → the first power connection's grid
  power (if it has a grid), else −(transfer load) when negative, else 0; relay → −(own
  transfer load) when negative, else 0 (the relay's output).
- Load value = round: relay → the load of the grid on its `power_out` (0 if unwired);
  others → the transfer load property (grid load when it has a grid), floored at 0.
- When the language changes, the label normalizations are redone.

### 10.4 Rectangles

frame (735, 460, 450, 160); content (760, 491, 400, 104); lights column
(760, 491, 160, 104); lights (±1) (760, 491, 160, 35), (760, 526, 160, 35),
(760, 561, 160, 35); text column (928, 491, 232, 104); power display
(928, 491, 232, 52); load display (928, 543, 232, 52) (inner cell widths depend on the
unit text width, §2.8); drag icon (735, 467, 450, 14); settings (740, 465, 22, 22).

---

## 11. Oxygen generator and vents

No interface of their own: `OxygenGenerator` and `Vent` define no frame. Selecting an
oxygen generator opens only its `ItemContainer` window (oxygen tank refill; `relativesize`
0.25,0.2, Center, `ItemUI`; IH §4) — frame (720, 432, 480, 216). Repair and wiring as §14,
§15.

---

## 12. Custom interface (`CustomInterface`)

Signal side and element attributes: `signal-components.md` §25.3.

### 12.1 Contents

- Container: vertical layout group of size frame − margin, Center, offset (0, 3); child
  anchor TopCenter when there is more than one element, else Center; relative spacing
  0.05; stretch when more than two elements are shown.
- Elements with a non-empty label (all, since labels default to "Signal out N"), in
  order, each of relative height h = min(1 ÷ count, 1):
  - **text box** / **number input**: a horizontal row (1 × h, spacing 0.02) with a label
    text block (0.5 × 1, text = localized text for the label as key, falling back to the
    label itself) and the input (0.5 × 1): text box style `GUITextBoxNoIcon`, overflow
    clip, max length; number input (GL hook: text box + plus/minus buttons) as float
    (min/max/step parsed invariantly, decimals shown) or integer; style size limits
    removed (min 0, max ∞).
  - **tick box**: (1 × h), label as above, default `GUITickBox` style; created with max
    size (container width, int(65 × y scale)) but then min size 0 and max size ∞, so
    tick boxes are **not** capped at 65 px (buttons are).
  - **button**: (1 × h), style `DeviceButton`, min size 0, max size (container width,
    int(65 × y scale)); label as above, with a key binding: `custominterface.labelwithkeybind`
    (`[label]`, `[key]` = the binding's display text).
- With `ShowInsufficientPowerWarning`: a text block (1 × 0.1, anchor BottomCenter, pivot
  TopCenter (below the frame), min height int(30 × GUI scale), `GUIToolTip`,
  `SteeringNoPowerTip`, centred, wrapping, horizontal auto-scale), visible while any
  powered component of the item with consumption > 0 has voltage < min voltage.

### 12.2 Labels and signals

When labels are applied (load, `Labels` property, network): buttons/tick boxes/row labels
get the label text (blank label → `connection.signaloutx` with `[num]` = index + 1);
the text wraps iff it contains a space; a button whose text is taller than its height
(minus vertical padding) gets its relative height × 1.5; all label texts normalized. When
signals are applied: text box text = the signal (in game: localized if it is a text key);
integer number input = the integer (or rounded float); tick box selected iff the signal
is "true" (case-insensitive). Network events are suppressed while applying.

### 12.3 HUD update and bindings

- Interactable = component enabled and not (disabled-when-operated-by-other and another
  character operates a controller of the item). Every element's enabled := interactable.
- Element **visible** iff in the sub editor, or it has status effects, or a property name,
  or its connection has at least one wire. Visible elements with a get-value interval
  refresh their signal from the property when their timer runs out (not during a
  correction delay) and update the widget. When visibility changes: hidden elements are
  ignored by the layout, stretch := more than two visible, child anchor := TopCenter if
  more than one visible else Center, every element's relative height := min(1 ÷ visible
  count, 1), the **frame is hidden when no element is visible**, re-layout.
- Key bindings: a visible, enabled button whose binding was hit this frame (controlled
  character, no text focus) flashes green for 0.2 s and is pressed.
- Button press: single player → button-clicked handler with the controlled character;
  multiplayer client → client event carrying that button and the user (no correction
  delay). Tick box toggle / number change → handler, then (client, not suppressed) client
  event with correction delay. Text box: on deselect (Enter deselects) → single player:
  text-changed handler; client: client event with correction delay.
- Client event write: for each element in list order: number → its value as text (float:
  default float text; integer: integer text); text → text; tick box → bool; button → bool
  "this button was pressed". (The widget list is indexed by element index; vanilla has
  no unlabeled elements, so the indexes match.)
- Server echo read: per element number/text strings, tick box bools, button (user id u16
  + bool); during a correction delay stored; else applied through the handlers (tick boxes
  also set the widget), then signals re-applied to the widgets.

### 12.4 Vanilla frames and rectangles

Nav terminal (§6.1): frame (410, 541, 288, 194); container (435, 572, 238, 138); with only
`signal_out1` wired: one button (435, 609, 238, 65) (centred, max height 65); with none
wired the frame is hidden. Other vanilla custom interfaces (`emergencysiren` 0.2,0.15
CenterLeft/BottomLeft; detonators, beacons, jammers, exosuit — equipped-item HUDs) follow
the same rules.

---

## 13. Terminal (`Terminal`)

Signal side and history: `signal-components.md` §25.1.

### 13.1 Frames

`terminal`, `handheldterminal` (`drawhudwhenequipped`): `relativesize` 0.35,0.35, Center,
`ItemUI`. Lore items (notes, books) use the same component with other styles and
`hidedragicons` — same rules.

### 13.2 Contents

- Layout group: size frame − margin × m, Center, absolute offset = item frame offset × m,
  m = component attribute `marginmultiplier` (default 1); child anchor TopCenter,
  relative spacing 0.02, stretch.
- History list box (1 × 0.9, no style, auto-hide scroll bar per `AutoHideScrollbar`).
  Its content first holds a **filler** text block (1 × 1, empty, not focusable) so that new
  lines appear at the bottom.
- Divider (0.9 × 0.01, `HorizontalLine`) and input text box (1 × 0.1, default
  `GUITextBox` style, text colour = `TextColor`, max length 200, overflow clip).
- Read-only: the filler, divider and input are hidden and ignored by the layout (the
  filler is in that list too — reproduce: a read-only terminal's first lines appear at the
  top).
- Showing a line: append a text block (1 × 0 → height from text, anchor TopCenter, rich
  text `LineStartSymbol` + the text (localized if it is a text key), colour, wrapping,
  `MonospacedFont` if `UseMonospaceFont` else `Font`, not focusable); history capped at
  60 (oldest entries and list children removed); the filler shrinks by the new block's
  relative height and is removed when it would reach ≤ 0; recalculate; scroll to the
  bottom when `AutoScrollToBottom`.
- Enter in the input: single player → output (cut to 200, output value, show, send on
  `signal_out`); multiplayer → client event with the text; the box is cleared. The server
  echo shows/sends it on clients (`signal-components.md` §25.1).
- Selecting the terminal requests keyboard focus for the input; the focus is taken when
  the frame is next added to the GUI update list (also on the very first selection),
  unless read-only.

### 13.3 Rectangles (writable `terminal`, ±1)

frame (624, 351, 672, 378); layout group (649, 382, 622, 322); history
(649, 382, 622, 278); divider (681, 666, 559, 2); input (649, 674, 622, 30); drag icon
(624, 358, 672, 14); settings (629, 356, 22, 22). Read-only: history (649, 382, 622, 322).

---

## 14. Repair interface (`Repairable`) — frame and opening only

- Frames (vanilla machines): `relativesize` 0.2,0.16, `minsize` 400,180 (engines 400,200),
  `maxsize` 480,280, Center, `relativeoffset` 0,0.27 (pumps −0.1,0.27; supercapacitor
  0.1,0.27), `ItemUI`, `hudpriority` 10. Contents, bindings, network: `repair.md` §8, §10.
- Active only when (besides INT §14.2): the item is not hidden, the character has the
  required items (repair tool equipped) and has **selected** the item, and: the character
  is a traitor and the condition % > minimum sabotage condition; or the condition %
  relative to the default max condition < repair threshold; or the character is the
  current fixer and condition < max; or the item is tinkerable by the character.
- Rectangles: pumps (568, 741, 400, 180); engines (760, 731, 400, 200); reactor, nav
  terminal, sonar monitor, junction box, battery, oxygen generator (760, 741, 400, 180);
  supercapacitor (952, 741, 400, 180) — before overlap prevention (with priority 10, only
  the repair and connection panel frames can be active together).

## 15. Connection panel (boundary)

The wiring view is specified by the wiring spec. Shared with this spec: frame from
`<GuiFrame>` (vanilla `ConnectionPanel` style; most machines `relativesize` 0.2,0.32,
`minsize` 400,350, `maxsize` 480,420; nav terminal 0.25,0.4 / 400,450 / 480,500; reactor
0.3,0.32; relay 0.4,0.62 / 400,350 / 960,840), `hudpriority` 10, drag handle (§2.2),
layout (§2.4), rebuild on resolution change (a label-overlap check may enlarge the frame,
capped by the crew/chat/message/inventory areas — wiring spec). Active only for the
controlled character who is the panel's user with the item as selected (or secondary
selected) item. Rectangles before layout: standard (760, 365, 400, 350); nav terminal
(720, 315, 480, 450); reactor (720, 365, 480, 350); relay (576, 206, 768, 669).

---

## 16. Sounds (hooks)

- UI sounds (GL §12): button clicks (`Click` default), switches with `UISwitch` (mode
  switches, auto-temp switch), tick boxes/radio buttons (tick sound), slider drag start
  (`Select`), refused frame drop (`PickItemFail`).
- Item sounds through `world-audio.md` §6: reactor temperature boost up/down (§5.3), sonar
  ping sounds on use, steering `poweronsound`, pump/engine running sounds, repair and
  rewire sounds (`repair.md` §9; connection panel: wiring spec).

## 17. Hooks to other systems

- In-game property editor (signal items with in-game editable properties): joins the move
  list of §2.4; UI spec of the editor (follow-up).
- Tutorials/hints: highlight ids (§2.8), reactor infographic trigger, sonar spotted
  character, approaching checkpoint.
- Campaign: docking/undocking prompts (§6.5).
- Level: sonar content (§7.9), pressure warning (§6.6).

---

## 18. Edge cases and quirks (reproduce)

1. Sonar display border is the constant 0.2; `displaybordersize` in XML has no effect.
2. Sonar marker labels are drawn left of the marker almost always (§7.8).
3. Steering destination order swap for flipped subs changes only draw order (§6.3).
4. Steering indicator lengths 100/90 px and the 20 px inset do not scale with resolution.
5. A read-only terminal hides its filler block too (§13.2).
6. Reactor "meltdown" button lights steadily (no blink, regardless of power) once the
   meltdown timer passes half the delay.
7. The nav terminal's custom interface frame is hidden when none of `signal_out1…3` is
   wired.
8. The docking box's relative offset moves it 5 % of the frame height **below** the
   frame's bottom-right corner (mirrored negative offset).
9. The battery window and its container window overlap by 16 px before layout and are
   separated by one 10 px round each (§9.4).
10. Passive sonar pings and blips are generated in the HUD update independent of power
    (§7.5; check §19).
11. Engine slider steps are 5 % of the slider range (10 % for −100…100).
12. Reactor sliders keep showing actual values while the reactor is off or automatic;
    keyboard control only when on and manual.

---

## 19. Test plan

### 19.1 Unit tests (hand-written fixtures, no install data)

- Frame loading: a fixture item with `<GuiFrame relativesize="0.25,0.2" minsize="420,220"
  anchor="Center" style="ItemUI"/>` → rectangle (720, 430, 480, 220) at 1920×1080; `rect`
  attribute → error, no frame; missing `style` → transparent; `color` overrides; layout
  settings parsing (sentinel values −1000, zero relative size ignored).
- f32 arithmetic: content of a 400-wide parent at relative 0.58 → 232.
- Overlap prevention: the battery case (§9.4), the screwdriver-on-nav-terminal case
  (connection panel (720, 315, 480, 450) + repair (760, 741, 400, 180) → (720, 295) and
  (760, 761) after two rounds), clamp-only for `allowuioverlap`/locked/near-full-screen.
- Drag handle: clamping to the drag area, invalid drop reverts and plays `PickItemFail`,
  offset sent on release.
- Close rule (§2.6) with each condition.
- Per-machine binding tables: slider ↔ value mappings and thresholds (pump 0.1, engine
  0.01, battery 0.1), indicator conditions (reactor lights and buttons with blink phases,
  junction box lights, pump flicker), texts produced from fixture values (using our own
  fixture text keys).
- Custom interface visibility/re-layout with 0, 1, 2, 3 visible elements.
- Terminal filler logic and the 60-line cap.
- Sonar geometry: R, display scale, ring radii, steer radius selection, marker
  positioning/clamping/alpha, marker label side.

### 19.2 Screenshot parity (1920×1080, `hudscale` = `inventoryscale` = `textscale` = 1,
English)

Setup: test-sub mode on a hand-made or vanilla sub with the machines powered (reactor off
unless stated), character standing at the machine, mouse parked over the world at
(100, 100) after opening (no hover states), no tools equipped (unless stated), crew list
default. Compare rectangles (element bounds from our UI tree vs. the original's debug
draw / pixel edges) exactly, "±1" items with 1 px tolerance, and pixels per element with
a small tolerance (antialiasing, font rasterisation). Masks: the sonar view interior
(radius R) — blips use the unsynced RNG; blinking elements are captured in a known phase
or masked.

| # | Scenario | Expected rectangles |
|---|---|---|
| A | Pump selected, active, 0 % | §3.4 |
| B | Engine selected, 0 % | §4.4 |
| C | Reactor selected, off, cold | §5.4 (fuel window and slots), SCRAM dark |
| C2 | Reactor on, manual, 50/50 | same rectangles; lights per §5.3 |
| D | Nav terminal, manual, sub idle, no ports in range | §6.8 (status box shown, docking hidden, custom frame hidden) |
| D2 | Nav terminal, autopilot maintain position | maintain radio selected; maintain indicators at the view centre |
| D3 | Docked sub at the nav terminal | docking box shown with the undock text |
| E | Sonar monitor | §8.3 |
| F | Battery | §9.4 incl. the container window |
| G | Supercapacitor | §9.4 (+10), warning fill |
| H | Junction box (powered, normal voltage) | §10.4 |
| I | Terminal with a welcome message | §13.3 |
| J | Nav terminal with `signal_out1` wired | §12.4 |
| K | Pump below its repair threshold, wrench equipped | repair frame only (568, 741, 400, 180) |
| L | Nav terminal below threshold, screwdriver equipped | connection panel (720, 295, 480, 450), repair (760, 761, 400, 180) |
| M | Pump frame dragged to the right by 300 px and reopened | frame at x 1020; offset saved |

Also once each at 1280×720 and 2560×1440 for A, C, D (values derived by the same rules;
the test computes them from our implementation and compares to the original's screenshot).

### 19.3 Interaction parity (manual or scripted against the original)

Slider steps (pump 21, engine, battery 11, reactor 1/255), keyboard reactor/steering
control rates, nudge buttons (500 ÷ zoom), maintain-position click mapping, sonar wheel
zoom, directional ring drag, docking button flows in single player, custom interface
button press → signal on the wired output.

---

## 20. UNVERIFIED (needs the running game)

1. Every "±1" rectangle (stretched layout groups, style heights; e.g. the steering radio
   boxes 30 vs 31 px): screenshot scenarios C, D, H, I and compare edges.
2. Passive sonar blips on an **unpowered** nav terminal (§7.5, quirk 10): cut power to a
   nav terminal in a sub with an AI target nearby and watch the display.
3. Marker labels always left of the marker (§7.8): show a sub marker on the right half of
   the display.
4. Flipped-sub destination order (§6.3): open the nav terminal of a flipped sub in a
   campaign level.
5. Text auto-scale results that depend on font rasterisation (normalized label groups):
   compare scenario A–I label sizes.

## Decisions for the user

None.

## Findings for other specs

- `sonar.md` §9: "display radius = half view width × (1 − display border size) (vanilla
  border −0.1)" — the client hard-codes the border as 0.2 every draw; the XML value is
  never read. Fix the formula there.
- `interaction.md` §14.1: the relay interface shows as load the load of the grid on its
  `power_out` (0 when unwired), and as power its own output; "the load shown is the
  relay's own" should be corrected.
- `power.md` §7.1 "displayed load … (relays: own transfer load)": same correction for the
  relay UI.
- `gui-layout.md`: add the f32 truncation rule for relative products (§1 here), the
  number-input component (text box + plus/minus buttons; used by custom interfaces), the
  "auto-scale and normalize" helper and the "limit string" helper (§2.8 here), and the
  drag handle component (§2.2).
- `inventory-hud.md` §4.3: the full placement rules are now §2.2–§2.4 here (validation runs
  on every drag update, not only on drop; invalid drops play `PickItemFail`).

## Ledger notes (to apply)

For `ledger/items.toml` (`source = "reference"`):

- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/ItemComponent.cs` (todo →
  studying) — "GuiFrame/AlternativeLayout loading, drag handle and settings menu, saved
  frame offset/lock events, resolution-change rebuild. (spec:
  docs/specs/machine-interfaces.md §2)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Item.cs` (append) — "Active-HUD layout,
  overlap prevention call, alternative layout switch, GUI update order, item-in-use
  warning. (spec: docs/specs/machine-interfaces.md §2.4–§2.5)"
- `.../Items/Components/Machines/Pump.cs` (append) — "Pump interface layout and bindings.
  (spec: docs/specs/machine-interfaces.md §3)"
- `.../Items/Components/Machines/Engine.cs` (todo → studying) — "Engine interface. (spec:
  docs/specs/machine-interfaces.md §4)"
- `.../Items/Components/Machines/Reactor.cs` (todo → studying) — "Reactor interface: layout,
  lights/buttons, meters, temperature meter, graph, fuel window, infographic. (spec:
  docs/specs/machine-interfaces.md §5)"
- `.../Items/Components/Machines/Steering.cs` (todo → studying) — "Nav terminal steering
  interface: control/status/docking boxes, steering view, input, tips, docking flows
  (hooks). (spec: docs/specs/machine-interfaces.md §6)"
- `.../Items/Components/Machines/Sonar.cs` (append) — "Sonar view geometry, controls,
  draw order, blips (no-level parts), docking indicator, markers; standalone layout.
  (spec: docs/specs/machine-interfaces.md §6.2, §7, §8)"
- `.../Items/Components/Power/PowerContainer.cs` (append) — "Battery interface and
  in-world charge indicator. (spec: docs/specs/machine-interfaces.md §9)"
- `.../Items/Components/Power/PowerTransfer.cs` (append) — "Junction box/relay interface.
  (spec: docs/specs/machine-interfaces.md §10)"
- `.../Items/Components/Signal/CustomInterface.cs` (append) — "Custom interface layout,
  visibility, labels, client event fields. (spec: docs/specs/machine-interfaces.md §12)"
- `.../Items/Components/Signal/Terminal.cs` (append) — "Terminal interface: history, filler,
  input, focus. (spec: docs/specs/machine-interfaces.md §13)"
- `.../Items/Components/Repairable.cs` (append) — "Repair interface frame and should-draw
  rule. (spec: docs/specs/machine-interfaces.md §14)"
- `.../Items/Components/Signal/ConnectionPanel.cs` (append) — "Frame/should-draw boundary.
  (spec: docs/specs/machine-interfaces.md §15)"

For `ledger/gui.toml`:

- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUIDragHandle.cs` (todo → studying) —
  "Drag, clamp to drag area, validation, revert with flash and sound. (spec:
  docs/specs/machine-interfaces.md §2.2)"
- `Barotrauma/BarotraumaClient/ClientSource/GUI/HUDLayoutSettings.cs` (todo → studying) —
  "CloseHUD rule. (spec: docs/specs/machine-interfaces.md §2.6)" (item HUD area: IH §2.11)
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUI.cs` (append) — "PreventElementOverlap,
  indicator light and digital display helpers, CreateElements offsets. (spec:
  docs/specs/machine-interfaces.md §2.4, §2.8, §6.4)"
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUITextBlock.cs` (append) — "Auto-scale and
  normalize. (spec: docs/specs/machine-interfaces.md §2.8)"

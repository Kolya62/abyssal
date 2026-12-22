# Machine interfaces (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the in-game
interfaces ("item HUDs") of the machines a test submarine uses: the shared frame
machinery (frame loading from `<GuiFrame>`, drag handle, saved offsets, the active-HUD
layout and overlap prevention, update/draw order), and the code-built contents of the
pump, engine, reactor, navigation terminal (steering + sonar), sonar monitor, batteries
and supercapacitors (and their in-world charge indicator), junction boxes and relays, the
`CustomInterface` and `Terminal` components, the repair interface frame, and the
connection panel as a boundary, and how wired automation overrides manual control
(§2.9). For each: element tree with anchors and relative sizes,
styles, what each control reads and writes in the simulation, update rates, texts
(install localization keys), sounds (hooks) and opening/closing.

Not here: the simulation behind each control (`pumps-vents-oxygen.md`, `reactor.md`,
`engine-steering.md`, `sonar.md`, `power.md`, `signal-components.md`, `repair.md`), the
wire formats beyond the field lists those specs already give (networking spec), the
inside of the repair interface (`repair.md` §8), the wiring view (wiring spec, written
in parallel), container windows (`inventory-hud.md` §4), fabricator/deconstructor
interfaces (fabricator spec), status monitor / mini map, power distributor, button
terminal, circuit box, outpost terminals, the in-game property editor of signal items
(hooks only, §17), level-dependent sonar content (`sonar-level-content.md`), tutorials and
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
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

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
- Sub outline and blip sources (§7.4.1, §7.6): `S/Map/SubmarineBody.cs` (outline vertex
  set, built at body creation and on horizontal flip), `S/Map/Structure.cs` (wall list
  membership, transformed quad), `S/Map/MapEntity.cs` (rect centre), `S/Map/Submarine.cs`
  (`HullVertices`), `S/Items/Item.cs` and `S/Items/ItemPrefab.cs` (`SonarSize`, the
  sonar-visible item list), `S/Characters/Animation/Ragdoll.cs` (character mass = sum of
  limb masses), `S/Utils/Rand.cs` (random vector of exact length), `S/Items/Components/
  Holdable/Holdable.cs` (active while equipped); the gift-wrap and orientation helpers in
  `Libraries/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` (same licence as the game:
  reference only)
- `C/Items/Components/Power/PowerContainer.cs`, `S/Items/Components/Power/PowerContainer.cs`
- `C/Items/Components/Power/PowerTransfer.cs`, `S/Items/Components/Power/PowerTransfer.cs`,
  `S/Items/Components/Signal/RelayComponent.cs` (display load)
- `C/Items/Components/Signal/CustomInterface.cs`, `S/Items/Components/Signal/CustomInterface.cs`
- `C/Items/Components/Signal/Terminal.cs`
- `C/Items/Components/Repairable.cs` (frame contents, should-draw rule)
- `C/Items/Components/Signal/ConnectionPanel.cs` (frame, should-draw rule, label-overlap
  resize; boundary only)
- Signal control (§2.9): `S/Items/Components/Machines/Engine.cs`,
  `S/Items/Components/Machines/Reactor.cs`, `S/Items/Components/Door.cs`,
  `S/Items/Components/ItemComponent.cs` (generic signal handler, `AllowInGameEditing`),
  `S/Items/Item.cs` and `C/Items/Item.cs` (in-game editor gates),
  `V/Items/Components/Machines/Pump.cs`, `Engine.cs`, `Steering.cs`,
  `V/Items/Components/Power/PowerContainer.cs` (client-event reads),
  `C/GUI/GUIScrollBar.cs` (disabled update, relative drag), `C/GUI/GUIComponent.cs`
  (disabled colour), `S/Items/Components/Machines/Fabricator.cs`,
  `C/Items/Components/Machines/Fabricator.cs`, `C/Items/Components/Machines/Deconstructor.cs`
  (active-flag readers); install `Content/Tutorials/TutorialEvents.xml` (`DisableControls`
  use), vanilla connection lists of the machines above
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
- No machine frame shows the name of the hull (room) the item is in; a frame's title, if
  any, is whatever the component builds (usually the item's prefab name). The dim line
  under a container window's title is the container type from the item's container tags,
  not a room name, and exists only in `ItemContainer` windows (`inventory-hud.md` §4.5).
  The only item interface that shows hull names is the status monitor (hover header over
  a room).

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

### 2.9 Signal control versus manual control

Wired automation never stops a character from opening a machine's interface or from
interacting with the item. It acts in one of three ways, chosen per component; the
simulation side of each input belongs to the machine's own spec (referenced in the
table), this section covers what the interface does with it.

#### 2.9.1 The three mechanisms

1. **Lock timer** (pump, engine). An accepted control signal sets a per-component timer
   (f32) to 0.1. The component's normal update subtracts the step (f32 1/60) at its
   start. While the timer is > 0 the HUD disables the bound controls and lights the
   auto-control light (§2.9.3). In f32 the timer is still positive after six
   subtractions (0.1 − 6 × (1/60) = 3.7 × 10⁻⁹) and negative after the seventh. The HUD
   reads it at the start of the next tick (`game-loop.md` §2 step 8, before the items in
   step 13).
   - If the receiver updates **after** the sender in the item list (`game-loop.md`
     §3.3), the first subtraction happens in the signal's own tick. The lock is then seen
     in the 6 HUD updates after that tick, and a circuit must send at least every 6 ticks
     to keep it on without a gap.
   - If the receiver updates **before** the sender, the lock is seen in 7 HUD updates,
     and sending every 7 ticks is enough.

   Only the **normal** update subtracts.
   While the pump or engine is broken (its broken update leaves the timers alone), or
   while the engine is inactive, the timer is frozen. Signals still arrive in that state
   (`signals.md` §7) and restart it.
2. **Time window** (steering `velocity_in`, reactor `set_fissionrate` /
   `set_turbineoutput`). The receive time is stored on the simulation's **total time**
   (double; it keeps advancing while a single-player game is paused, `game-loop.md`
   §1.4). The steering autopilot is suspended while total time − last receive ≤ 1 s:
   it runs only when last < now − 1. The reactor is signal-controlled while
   now − last < 1 s (last > now − 1). Which tick near 60 ticks after the signal sits on
   the boundary depends on the rounding of the accumulated double clock, so use the same
   clock and the same strict and non-strict comparisons. A pause longer than 1 s ends
   both windows; the first signal after the pause opens them again. Neither window
   disables a HUD control.
3. **Last writer wins** (no lock). The signal writes the same state the control writes.
   The control stays enabled, a manual change applies at once, and the next signal
   replaces it. This covers the battery's `set_rate` and `disable_output`, door
   `toggle`/`set_state`, the custom interface's enabled flag, and the generic
   `toggle`/`set_active`/`set_state` inputs of components that keep the default handler
   (`signals.md` §7.1). After the lock or window ends, two pieces of state remain
   **sticky**: the pump's target level and the engine's last received force. Both keep
   steering the machine until a manual change clears them.

#### 2.9.2 Per component

| Component | Inputs that take control | Mechanism | Interface while controlled | Manual input while controlled | After the signals stop |
|---|---|---|---|---|---|
| Pump (`pumps-vents-oxygen.md` §3.4) | `set_speed`, `set_targetlevel` (only if the value parses) → speed lock; `toggle` (any value, "0" too), `set_active` → active lock. A hijacked pump ignores all of them. | Lock timers (two) | Auto-control light lit while either lock > 0. Speed slider disabled while the speed lock > 0 (and, independently, while the pump is off). Power button disabled while the active lock > 0. The speed text and the knob keep following the flow (§3.3). | Disabled controls take no input. Under the speed lock alone the power button still works, and its click also clears the target level; the next `set_targetlevel` restores the target level but not the active state. | `set_speed`: the flow % stays. `set_targetlevel`: the target level stays and keeps setting the flow every pump update, with no indicator. A slider move (the lock is then over) or a power-button click clears it. |
| Engine (`engine-steering.md` §5) | `set_force` (if it parses) → lock, and last received force := clamped value; the signal's sender becomes the user | Lock timer + sticky force | Auto-control light lit and slider disabled while the lock > 0; the force text and the knob follow the target (§4.3) | None possible | The last received force is copied into the target force every engine update until a slider move or a client event (server) clears it: the engine keeps its last commanded thrust. The generic inputs also reach the engine (active flag only, no lock). |
| Steering, nav terminal (`engine-steering.md` §8, §10) | `velocity_in` (any value; one that does not parse gives (0, 0)) | Manual mode: last writer wins. Autopilot: 1 s window | Nothing changes: no light, no text, mode switch and destination boxes keep their usual enabled state (§6.3) | **Manual**: mouse and keyboard write the steering input in the HUD update, which runs before the items in the tick (`game-loop.md` §2 steps 8 and 13). A `velocity_in` in the same tick sets the steering input **and** the target velocity and resets the adjust speed to 0.2 before anything is drawn or a client event is written. With a signal every tick the manual input is never seen, only "user := controlled character" survives. With sparser signals it shows and is sent in the ticks between them. **Autopilot**: clicks, nudges and destination changes are stored and sent, but path-following waits until 1 s after the last signal; until then the target velocity is the signal's. | Manual: the last signal's input stays the steering input until the user changes it. Autopilot: resumes 1 s after the last signal. |
| Reactor (`reactor.md` §7.2) | `set_fissionrate`, `set_turbineoutput` (only while `PowerOn`, if the value parses) → window; `shutdown` → state | 1 s window; `shutdown` last writer wins | Sliders stay enabled. They are disabled only by power off or auto temp (§5.3), so a `shutdown` disables them by switching the power off. While controlled, every reactor update moves each signal-controlled target towards the signal value by at most 5/s (no overshoot) and places that slider at the target. | Accepted: a drag or a key sets the target, which is then pulled back towards the signal at 5 per second. | The targets stay where they are; the signal targets are forgotten. |
| Sonar, sonar monitor (`sonar.md`) | none (`transducer_in` carries transducer data, not control) | — | — | — | — |
| Battery, supercapacitor (`power.md` §6) | `set_rate` (parses and is finite), `disable_output` | Last writer wins | The slider stays enabled. `set_rate` also places the knob at the new ratio (client) without a move event. `disable_output` has no interface element. | A drag writes the recharge speed on each frame the mouse moves; the next `set_rate`, normally the next tick, writes it back. | The last signalled rate stays until the slider moves. |
| Junction box, relay (§10) | — | — | No manual controls, so there is nothing to override. The relay's `toggle`/`set_state` (`power.md`) is not shown. | — | — |
| Oxygen generator, fabricator, deconstructor (`fabricators.md` §8–§9) | Vanilla items have only `power_in` (plus `condition_out`). An input added by a mod gets the generic handler (`signals.md` §7.1), which sets the active flag directly instead of starting or cancelling a job. | Last writer wins | The interfaces read the active flag: the fabricator's activate button caption (`FabricatorCancel` while active), the deconstructor's activate button caption (`DeconstructorCancel` while active) and its input slots (locked while active), the insufficient-power warning. The oxygen generator has no interface (§11). | Accepted | Stays |
| Door, also through buttons (`doors.md` §5.2–§5.4) | `toggle` (not "0"), `set_state` | Last writer wins, plus the toggle cooldown | No interface. A refused toggle shakes the door and plays `OnFailure` (`doors.md` §5.3). | A button press is a `toggle` sent by that character; an integrated-button door is toggled by selecting it. Either works unless the cooldown is running for a **different** last user. A `set_state` held by a circuit reverts it at the next signal, with no failure feedback. | Stays |
| Custom interface (§12, `signal-components.md`) | `toggle` (not "0") flips enabled; `set_active`, `set_state`, `set_enabled` → enabled := value ≠ "0" | Last writer wins | Every element is disabled (§12.3: disabled colours, no clicks, no key bindings) while enabled is false; nothing is hidden | Ignored while disabled | The flag stays until the next such signal |
| Terminal (§13) | `set_text`/`signal_in` (append a line), `clear_text`, `set_text_color` | Last writer wins | Input box unaffected | Typing and sending always work (unless the terminal is read-only, a property) | — |

Signals reach **every** component of the receiving item (`signals.md` §7 step 2). One
wire can therefore drive several of them at once. For example, `set_state` on the
emergency siren switches its light and also the enabled flag of its custom interface
(§2.9.6 example 8).

#### 2.9.3 What the interface shows

- The only "controlled elsewhere" indicator in vanilla is the **auto-control light** of
  the pump and the engine (§3.2, §4.2): an `IndicatorLightYellow` tick box, always
  disabled, labelled `PumpAutoControl` (fallback `ReactorAutoControl`), with the tooltip
  `AutoControlTip`, which says the device is controlled elsewhere. It is lit (selected)
  while the lock runs and fades between its sprites as the style says (0.5 s, ease-in).
  No other machine has a text or light for signal control. The reactor's and the
  battery's knobs visibly move to the signal-driven values; steering shows only the
  indicator lines of §6.6.
- A disabled control is drawn in its style's **disabled colour** (GL §4.3) with the
  style's cross-fade: `DeviceSlider` frame 180,180,180,200 (1 s fade) and knob
  180,180,180,200 (0.75 s); `PowerButton` 120,120,120,255 (0.75 s). It ignores clicks
  and drags but still shows its tooltip (GL §4.6). A disabled scroll bar does no update
  at all (GL §10.6).
- The knob of a disabled slider still follows the value, but only while the primary
  mouse button is **not** held anywhere (§3.3, §4.3).
- A drag that is in progress when the lock starts freezes: the bar stays "the dragged
  bar" but does not update. If the button is released while the bar is disabled, the
  drag ends on the bar's first update after it is enabled again, or earlier when another
  bar is pressed. Nothing else clears the dragged bar, not even closing the frame.
- Signals never hide an element or close a frame. Custom-interface elements are hidden
  by wiring (§12.3), not by signals.

#### 2.9.4 Multiplayer

- Circuits run on every machine (`signals.md` §2), so each client computes locks and
  windows locally from its own copy of the circuit. The disabled controls are a
  client-side gate only.
- The server never checks a lock or window when it reads a client event. It applies the
  change: the pump sets flow and active and clears the target level only if its own
  speed lock ≤ 0; the engine clears the last received force and sets the target; the
  battery, reactor and steering simply accept. The server's next signal then overwrites
  the change, and its next state event corrects the clients (rates and formats: the
  machine specs; delayed correction §2.8).
- An unmodified client cannot send a pump or engine change while its local lock runs.
  It can send steering, reactor and battery changes, which the server then reverts.

#### 2.9.5 What does block interaction (not signals)

- `NonInteractable` / `NonPlayerTeamInteractable` (item, INT §3.2): the item cannot be
  selected, so no interface opens. If the flag is set while the item is selected, the
  selection check fails (INT §14.2, §7.2) and the frames close.
- `AllowInGameEditing` (component, default true, not saved): consulted only by the
  generic in-game property editor (INT §14.1, `circuit-box.md`) and by the server when
  it accepts in-game property changes. No machine interface reads it.
- Custom interface: enabled flag false, or `DisableWhenOperatedByOther` while another
  character uses one of the item's controllers (§12.3).
- Steering `DisableControls` (a client-side component property; only status effects set
  it, e.g. the tutorial events): disables the mode switch and the three destination
  boxes (§6.3), ignores mouse steering and maintain-position clicks (§6.6), and forces
  docking mode off (§6.4). Keyboard steering is **not** gated by it: in manual mode,
  with the mouse over the steering area, the keys still steer (reproduce).
- Reactor: sliders disabled with power off or auto temp on; the keyboard works only when
  the reactor is on and manual (§5.3).
- The pump's `Disabled` property changes only the power light (flicker, §3.3). The pump's
  hijacked flag (`pumps-vents-oxygen.md` §3.4) blocks signals, not the interface.
- The item-in-use warning (§2.5) is informational and blocks nothing.

#### 2.9.6 Worked examples (60 Hz, 1920×1080)

1. **Vanilla sub, nav terminal powered.** The nav terminal sends `velocity_x_out` →
   engine `set_force` and `velocity_y_out` → ballast pump `set_targetlevel` every tick
   (`engine-steering.md` §10), in manual and autopilot alike and with nobody
   at the helm. Engine interface: auto-control light lit, force slider grey, knob and
   text follow the target force. Ballast pump interface: light lit, speed slider grey;
   the speed text changes as the pump regulates towards the target level. The pump's
   power button stays usable. Switching the pump off sticks, because `set_targetlevel`
   does not touch the active state. The click clears the target level, the next tick
   restores it, and the slider is disabled anyway while the pump is off.
2. **The nav terminal loses power at tick T** (steering stops before sending,
   `engine-steering.md` §8 step 4). Say the last `set_force` was "40" at T − 1. The
   engine's lock runs out within 7 ticks; the light goes out and the slider becomes
   enabled at 40 %. The engine **keeps** pushing at 40 % (sticky force). Dragging the
   slider to 0 clears the sticky value and sets the target to 0. The ballast pump keeps
   regulating to the last target level with an enabled slider. Moving the slider clears
   the target level, and the pump then runs at the chosen speed.
3. **Pump on a circuit that sends `set_speed` "−100" periodically** (e.g. a delay or
   oscillator chain):
   - Every 5th tick: the signal comes back before the lock runs out (it lasts 6 or 7
     HUD updates), so the light stays lit and the slider stays grey.
   - Every 10th tick: the HUD sees the lock for 6 or 7 ticks after each signal
     (§2.9.1). For the remaining 4 or 3 ticks of each period the slider is enabled and
     the light is off; the light's 0.5 s sprite fade turns this into a dim flicker.
   - The flow % stays at −100 in both cases.
4. **Steering, manual mode, a circuit sends `velocity_in` "50,0" every tick.**
   - The player drags in the steering view. Each tick the HUD update sets the steering
     input to the mouse offset, and the same tick's signal (items run later) sets steering
     input = target velocity = (50, 0).
   - So the white indicator, the red square (drawn at the input point while the mouse
     is inside) and the grey target line all stay at (50, 0). Client events carry
     (50, 0), and the sub moves right as the signal commands.
   - Switching to autopilot and clicking a maintain-position point stores it, and the
     orange marker is drawn. The sub keeps following (50, 0) until 1 s after the
     circuit stops; then the autopilot steers to the stored point.
5. **Reactor, power on, auto temp off; a circuit sends `set_fissionrate` "30" every
   tick.** The fission target slides to 30 at 5 per second (from 80: 10 s), with the
   knob moving along. The player drags the fission knob up by 50: on each frame the
   mouse moves, the target becomes position × 100. Between moves every update pulls it
   back by 1/12 (5 × 1/60) and re-places the knob. Because the drag works on mouse
   deltas relative to the knob (GL §10.6), a fast drag still lifts the target. After
   release it returns to 30 within 10 s. With auto temp on, the sliders are disabled
   and both controllers move the targets in the same tick (`reactor.md` §7.2).
6. **Battery with `set_rate` "20" every tick.** The knob sits at 0.2. A drag moves it
   only by the mouse movement since the last tick, because each tick's signal re-places it; the move writes the recharge speed, which
   the next tick's signal resets to 20 %. To the player the knob snaps back, and the
   rate stays at 20 %.
7. **Door held open by a circuit (`set_state` "1" every tick), with a wall button wired
   to `toggle`.** A player presses the button. The toggle is accepted (cooldown 1 s,
   last user = the player) and the door's open flag becomes false. The next tick's
   `set_state` makes it true again: the door twitches, with no failure shake. Opposite
   case: a circuit (sender none) pulses `toggle` once, and a **different** player
   presses the button within 1 s. That press fails (the cooldown blocks another user):
   shake and `OnFailure` sound. If the circuit was itself started by that player's
   button, the sender is the same character and the press is accepted.
8. **Emergency siren with `set_state` "0".** The light component turns off and the
   custom interface becomes disabled. The track-selection number input (§12) turns grey
   and takes no clicks until a `set_state` other than "0" or a `toggle` other than "0"
   arrives.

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
- Signal control (§2.9): `set_speed`/`set_targetlevel` start the speed lock, `toggle`/
  `set_active` the active lock (0.1 s, seen by the HUD for 6–7 ticks). The power button
  stays usable under the speed lock alone (worked example §2.9.6 #1). A target level set
  by `set_targetlevel` outlives the lock and has no indicator; the first slider move or
  power-button click clears it.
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
- Signal control (§2.9): the last `set_force` value stays the target after the lock ends
  (the engine keeps the signalled thrust, §2.9.6 #2) until a slider move clears it; on
  the server a client's slider event clears it too (§2.9.4).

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
- Signal control (`reactor.md` §7.2, §2.9 here): signals never disable the sliders.
  While a target is signal-controlled, each reactor update moves it towards the signal
  value by at most 5 per second and places that slider at the target (client), so a
  manual change is pulled back (§2.9.6 #5). `shutdown` switches power and auto temp
  off, and the UI state refresh then disables both sliders.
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

Enabled state (refreshed when the autopilot flag or `DisableControls` changes and on a
resolution change): mode switch selected = autopilot, autopilot light = autopilot,
manual light = not autopilot. With `DisableControls` the mode switch and the three
radio boxes are disabled; otherwise the switch is enabled and the radio boxes are
enabled iff autopilot. `velocity_in` changes none of this: the interface shows no sign
of signal control (§2.9.2, §2.9.6 #4).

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
  message box `undockingdisabledbymission` (never in a campaign: the only class with such a
  rule, the abandoned outpost, asks for it in the mission mode only). In a campaign: undocking from the outpost of
  an outpost level → (unfinished objectives → yes/no prompt
  `CampaignExitTutorialOutpostPrompt`) → subs-left-behind check (main sub would be left →
  message `leavesubbehind.cantleavemainsub` under title `exitlocation`; others → yes/no
  `LeaveSubBehind`/`LeaveSubsBehind`) → for the main sub an undock prompt
  `campaignundockprompt` with "leave location" (opens the campaign map; disabled when
  leaving is disallowed) and "undock"; the prompt closes itself if the port gets undocked.
  Docking to the level's start/end outpost when allowed → optional leave-subs-behind
  prompt (`enterlocation` with the outpost's submarine name as `[locationname]`). All other cases:
  send the docking signal. Details: "undocking from the outpost" = the terminal's ports
  include one docked to an outpost submarine; "unfinished objectives" = an objective of the list
  (`objectives-hud.md`) that can be completed and is not; the subs left behind are those of the
  **terminal's** submarine (`round-flow.md` §7.4); `[locationname]` of `exitlocation` = the
  level's start location, else `unknown`; the undock prompt has no header, its buttons are
  `campaignundockprompt.leavelocation` and `campaignundockprompt.undock`, and undocking another
  submarine than the main one (a shuttle) sends the signal without a prompt. "Docking to the
  outpost when allowed" = not in an outpost level, docking mode, an undocked source port, the
  target port in the level's start or end outpost, and the controlled character in the
  terminal's submarine or one docked to it.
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
- Keyboard steering (client HUD update, after the mouse rule).
  - **Units.** Everything is in **steering-input units**: the same units as S, the steering
    input, which is clamped to ±100 per axis (`engine-steering.md` §14). Mouse steering
    writes the mouse offset in screen pixels 1:1 into S, so one unit equals one pixel of
    mouse offset from the steering view centre. These are not world pixels and not a
    fraction.
  - **State** (client only, not saved, not sent): an accumulation level c in [0, 1] and a
    carried nudge vector k. Both start at 0.
  - **Gate.** The rule runs when the steering is in manual mode, character controls are
    disabled (in practice by the mouse rule above, i.e. the mouse is over the steering
    area) and no text box has focus. Otherwise c := 0 and k := (0, 0), and nothing else
    happens.
  - **Each HUD update** (one per tick, dt = 1/60):
    1. a := lerp(0.2, 1, `helm` ÷ 100) of the using character (no character: the default
       adjust speed).
    2. d := the held direction keys: Left −x, Right +x, Up +y, Down −y. Opposite keys
       cancel, so each component is −1, 0 or 1.
    3. **Run key held:** S += d × 200 × dt (not normalized: diagonals are √2 faster).
       Then c := 0, k := (0, 0) and unsent changes := true. The user is **not** updated
       (quirk).
    4. **Otherwise:**
       - step := 5 × dt.
       - c := clamp(c + step, 0, 1) while d ≠ 0, else clamp(c − step, 0, 1).
       - If d ≠ 0: k += normalize(d) × 0.2 × c.
       - If |k|² > 0.01 (single precision): S += k (the setter clamps each axis to ±100),
         unsent changes := true, user := controlled character, then k ×= clamp(1 − step,
         0, 1).
       - Else k is left untouched: no decay below length 0.1.
  - **Per update, not per second.** k is added once per HUD update without dt, so the
    nudge is tied to the 60 Hz tick.
  - **Worked example** (60 Hz, single precision, S starts at 0; numbers checked by
    simulation):
    - Holding Right:
      - Updates 1–2 apply nothing: k = 0.017, then 0.05.
      - Update 3: k = 0.1 is just over the threshold, S = 0.1, and k decays to 0.092.
      - c reaches 1 on update 12, with S = 4.85.
      - k then approaches 2.2, so S grows by about 2.4 per update (about 144 per second).
      - S reaches 100 (the clamp) on update 59, about 1 s.
    - Releasing after 30 updates (S = 35.7): S coasts on to 57.7, and the last
      application is on update 65.
    - A 1- or 2-update tap applies nothing and leaves k = 0.017 / 0.05 stored. That
      remainder is added at the next press, unless the gate resets it first.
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
  if the item is static inside a sub, else the item's (handheld sonars: `sonar.md` §13.5);
  with transducers: the first
  transducer's sub position unless "centre on transducers", else their mean. A display
  offset (eased by 10 % per HUD update) shifts the view to the midpoint of the docking
  source and target ports in docking mode, back to 0 otherwise.

### 7.2 Controls

No signal overrides any sonar control: `transducer_in` only feeds transducer data, and
vanilla sonars have no control inputs (§2.9.2).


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
   docking indicator (§7.7), then the connected subs' outlines: each edge of the sub's
   outline polygon (§7.4.1; vertex i to vertex i + 1, the last back to the first), each
   vertex placed at (vertex + (sub world position − transducer centre) ÷ 100) × display
   scale × 100, y flipped, clipped to the display circle, XNA LightBlue × s × 0.5, width
   4. A sub without an outline (no hulls) draws nothing. Otherwise the display offset is
   reset.
7. Directional sector lines (two lines from the centre at ±15° of the ping direction,
   length R, XNA LightCyan × 0.2, width 3), only when directional and active. (The original
   also has a fade timer for them, but nothing starts it in this version, so they vanish at
   once.)
8. `ScreenOverlay` sprite.
9. If s ≤ 0.5: signal warning text (`SonarNoSignal` in XNA Red when s ≤ 0, else
   `SonarSignalWeak` in XNA Orange), visible; **stop** (no markers). Else hide it.
10. Markers (§7.8).

Line sprites: the `LineSprite` child sprite if given, else plain lines. Every vanilla sonar
has one (`NavUI.png` source rect 181,141,109,4, origin (0, 0.5)): it is drawn from the
start point, rotated to the line and stretched along it (x scale = length ÷ 109, y scale
1), so the **width argument is ignored** and lines are 4 px thick. This covers the sub
outlines, the docking indicator and the sector lines; docking-port lines (§7.7) always
use plain lines (corrected by `sonar-level-content.md`).

#### 7.4.1 Sub outline polygon ("hull vertices")

The outline is a property of the sub's physics body, not of the sonar. Step 6 draws it,
and §7.6 turns other subs' outlines into blips. It is **the convex hull of the corners of
the sub's walls only**: rooms (hulls), gaps, items and doors contribute nothing.

- **When built.** Built once, when the sub's body is created, and rebuilt when the sub is
  flipped horizontally. It is not rebuilt when walls are damaged, broken or removed later.
  A sub with **no hulls** gets no outline at all: its body is a 1 × 1 placeholder and the
  vertex list is absent. Step 6 and the line blips of §7.6 then skip that sub.
- **Input points.** One entry per structure of the sub in the *wall list*. A structure is
  in the wall list when its prefab declares a body (`body="true"`), even if collision is
  disabled for this instance. Background structures without a body are not in it. The
  input is in wall-list order (creation order). Each wall contributes four corners of its
  `rect`, in sub-local display units (y up, `rect.Y` = top edge), in this order:
  top-left (x, y), top-right (x + w, y), bottom-left (x, y − h), bottom-right (x + w,
  y − h).
- **Rotation.** Each corner is rotated about the rect centre (x + w ÷ 2, y − h ÷ 2) by
  +θ, θ = the wall's rotation in radians, with the standard rotation (x′ = x cos θ − y sin
  θ, y′ = x sin θ + y cos θ, y up). Flipping is ignored. **Quirk (reproduce):** the
  wall's collider and its transformed quad rotate by −θ (by +θ when flipped on exactly one
  axis). So for a rotated, unflipped wall, the outline uses the mirrored rotation of the
  wall you see. Unrotated walls (almost all vanilla walls) are unaffected.
- **No walls.** The point list is the fallback triangle (−1, 1), (1, 1), (0, −1) in display
  units (a speck on the display).
- **Hull (gift wrapping).**
  - **Start:** the first input point with the smallest x. Ties keep the earliest point
    (strict "less than").
  - **Each step from the current point P:**
    1. The candidate Q is the first input point.
    2. Scan the other points in input order. Skip any point within 0.0001 of P on both
       axes.
    3. A scanned point R replaces Q when Q is *exactly* equal to P, or when R lies
       strictly to the left of the directed line P → Q, i.e. (Q − P) × (R − P) =
       (Qx − Px)(Ry − Py) − (Rx − Px)(Qy − Py) > 0, y up. Collinear points (cross product
       0) never replace the candidate.
    4. Append P to the output and continue from Q.
  - **Stop:** when Q is exactly equal to the start point.
  - **Result:** the vertices in **clockwise order (y up), starting at the leftmost
    point**. Collinear points on a hull edge appear as extra vertices or not, depending
    on which came first in the input. This changes only how the §7.6 line blips are split
    into segments, not the drawn shape.
  - **Abyssal guard:** stop after (input count + 1) steps and report an error.
    Degenerate input (all points nearly equal) could otherwise loop forever. Vanilla subs
    never reach the guard.
- **Units.** Each vertex is divided by 100 (sim units) and kept relative to the sub's
  position. The outline moves with the sub and never rotates (subs do not rotate).
- **Worked example.** One wall, rect x −100, y 50, w 200, h 100, rotation 0:
  - Points: A (−100, 50), B (100, 50), C (−100, −50), D (100, −50).
  - Start at A: C ties on x but comes later.
  - From A: Q starts as A (= P), so B replaces it. C and D are to the right of A → B,
    so the next point is B.
  - From B: Q = A. C is left of B → A (cross (−200)(−100) − (−200)(0) = 20000 > 0) and
    replaces A. D is left of B → C and replaces C. The next point is D.
  - From D: C replaces A, B is to the right. The next point is C.
  - From C: nothing replaces A, and A is the start, so the hull is closed.
  - Outline: (−1, 0.5), (1, 0.5), (1, −0.5), (−1, −0.5), clockwise.
  - Add a second wall (x −100, y 150, w 10, h 100) standing on the first; its bottom-left
    corner coincides with A.
    - Listed **after** the first wall: the start stays at A (it is the first point with
      x = −100). The hull is (−100, 50), (−100, 150), (−90, 150), (100, 50), (100, −50),
      (−100, −50), which is 6 vertices.
    - Listed **before** it: the start is (−100, 150). The hull is (−100, 150), (−90, 150),
      (100, 50), (100, −50), (−100, −50), which is 5 vertices. The collinear A is skipped.
    - The drawn shape is identical, but the list (and the §7.6 segments) differ.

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
- A sonar that uses transducers with none connected stops its HUD update right after
  the mineral cluster cache: no ping blips, no level work, no long-range or passive
  blips. The full update order and the level parts: `sonar-level-content.md` §3.

### 7.6 Blip generation and drawing (no-level parts)

- Lines (hull edges of other subs; own and connected subs are skipped unless the sonar
  detects sub walls; inside a hull with wall detection: the four hull edges only, line
  step 50, z step 5, strength 2): walk the segment with steps (line step ÷ zoom) × U(0.8,
  1.2); skip points outside the display or outside the ping annulus or in a disrupted
  direction; then emit up to a column of blips outward from the point (z step growing by
  0.5 ÷ zoom per blip, alpha starting at strength × U(1.5, 2), first step −0.5 (max 1.5),
  then −0.1 per blip), each jittered by U-vector(150 ÷ zoom), fade = alpha × (1 − distance
  ÷ range), scale 1 + (distance + z) ÷ R; active pings drop blips outside the display or
  outside the directional sector; existing blips with a smaller fade within a square of
  half-size int(200 ÷ zoom) are replaced. Before each point a throttle skips it when a
  random integer in [0, blip count) exceeds 500. The annulus bounds of lines are
  inclusive. The exact routine (including how sector- or visibility-rejected column
  blips advance z): `sonar-level-content.md` §4.4; structure mode for docked borders
  and outposts: §5.2 there.
  Other subs' edges (each edge of the §7.4.1 outline, vertices + sub world position): step
  200, z step 2, strength 1; for the sonar's own sub each endpoint gets its own random
  offset of length exactly 500 on every ping (vanilla: own sub is normally skipped). Pinging from inside another sub's docked borders
  (or an outpost that always shows structures): that sub's walls and closed doors (door
  blip colours) instead.
- **Point blips** (after the line and level parts of the same ping).
  - These run for every ping: active pings with strength p = 2, and passive pings from AI
    targets with p = 0.5 (§7.5).
  - They do not run when the early return "inside a hull with wall detection" was taken.
  - Notation:
    - D² = (distance from the **ping source** × display scale)². For passive pings the
      ping source is the target, not the transducer.
    - The **annulus test** is prev radius² < D² < radius² (both strict).
    - **Visible(blip)**: for active pings, the blip must lie within the display circle
      measured from the transducer centre and, while a directional ping is current,
      inside its sector. A failed check also zeroes the blip's fade. With a sector-limited
      passive ping, the blip must also be inside the target's sector.
    - "Random offset of length L" is a uniformly random direction scaled to **exactly** L
      (a point on a circle, not inside a disc), from the unsynced client RNG.
    - Blip arguments are (position, fade timer, scale). The scale is the "blip scale" in
      the drawing rule below. The fade is clamped to ≥ 0 at creation.
  - **Items.** The sonar-visible item list holds every item whose **prefab** `sonarsize`
    attribute is > 0.
    - **Prefab attribute.** `sonarsize` is a float on the `<Item>` element, default 0, and
      is not saved per item. Variants inherit it like other prefab attributes.
    - **Membership** is fixed when the item is created and removed when it is removed.
    - **Per ping**, each listed item outside any hull (its current hull is none)
      qualifies when it is visible:
      - it is in no inventory, or
      - it has a `Holdable` component that is active (equipped), or
      - its container item's first `ItemContainer` has `hideitems` false.
    - If it passes the annulus test (no display-radius test of its own), the blip is:
      position = item world position + random offset of length `sonarsize`; fade =
      clamp(`sonarsize`, 0.1, p); scale = clamp(`sonarsize` × 0.1, 0.1, 10). The blip is
      kept only if Visible.
    - **Vanilla values:** depth charges, decoys and the boarding pod 5; coilgun, chaingun
      and flak bolts 2, flak shrapnel 1; alien artifacts and the piezo crystal 30; some
      creature loot 2–4; minerals (see the mineral-scanner hook). So a depth charge
      under an active ping makes a blip with fade 2, scale 0.5, 5 world px from it.
  - **Characters.** Skip a character when:
    - it is in a hull, or disabled;
    - its params hide it on sonar and it is conscious (unconscious hidden characters still
      show);
    - it is undetectable;
    - the sonar's item is in a hull and the sonar detects sub walls (unreachable after the
      early return; harmless).
  - **m** = the character's mass, i.e. the sum of its limbs' body masses, summed when the
    limbs are added (`ragdoll.md`).
  - **Simplified physics** (one body):
    - Skip if D² > R² (R = display radius), measured from the ping source.
    - On the annulus test: blip at the character's world position (no offset); fade =
      clamp(m, 0.1, p); scale = clamp(m × 0.03, 0.1, 2).
    - If Visible: add the blip and fire the sonar-spotted-character hint (hook). Done with
      this character.
  - **Full ragdoll:** for each limb whose body is enabled and whose sim position is not
    exactly (0, 0), skipping D² > R²:
    - On the annulus test: blip at limb world position + random offset of length (limb
      mass ÷ 10); fade = clamp(limb mass, 0.1, p); scale = clamp(limb mass × 0.1, 0.1, 2).
    - If Visible: add it and fire the hint, once per visible limb.
  - **Worked example:** a 70-mass simplified creature under an active ping gives fade 2
    and scale 2 (70 × 0.03 = 2.1, clamped). The same creature heard by a passive ping
    gives fade 0.5. A 5-mass limb gives fade 2, scale 0.5, offset 0.5 px. A 0.05-mass limb
    gives fade 0.1 and scale 0.1.
- Level walls, level bottom/top edges, triggers, flows, spores, disruptions, minerals
  (now specified in `sonar-level-content.md` §3–§4):
  level spec hooks (constants in the reference; not needed for a test sub).
- Drawing a blip: strength = clamp(fade ÷ 2 × s, 0, 1); with distortion d, each axis is
  mirrored when U(0.5, 2) < d; blips outside the display are killed; scale = (strength +
  3) × blip scale × 0.08 × √zoom × (view width ÷ 700); colour = gradient by strength over
  the blip type's colour list (below), × blip alpha; drawn twice: once with the blip's
  size × scale × 0.5 rotated to its rotation (or the direction from the centre), once at a
  jittered position (U(0, 1) px outward along the centre direction, U(−scale, scale) px
  across it) with colour × 0.5, **rotation 0** and the uniform **full** scale (not × 0.5:
  this soft second copy is what makes blips look large). The mirror draws and the jitter
  are drawn anew **every frame**. All random draws use the unsynced client RNG.
  (Rotation, full scale and per-frame draws confirmed from the reference 2026-12-21 after a
  user screenshot comparison.)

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
  × 0.8. (The original has an XNA Red variant for an approach outside the sector, but the
  sector is always built around the current direction between the ports, so the test can
  never fail and red never shows. Nothing is drawn when the ports' centres coincide.)
- Every docking port (not above the level, not hidden, in a sub, not a wreck; shown if
  its sub shows sonar markers, or is the sonar's sub, an outpost or a beacon; enemy-team
  ports hidden unless friendly NPC, respawn shuttle, outpost or beacon; outpost-internal
  docked pairs hidden) within R: a line through the port **across** its docking direction,
  i.e. along the hatch: upright for a port that docks sideways (`IsHorizontal`; half length =
  the item's height × display scale), flat for one that docks up or down (half length = the
  item's width × display scale). First black × s × 0.5 with both ends extended by zoom px,
  width int(5 zoom), then XNA Green × s, width int(2.5 zoom).

### 7.8 Markers

Drawn only with signal strength > 0.5, in this order (everything after the AI-target
markers needs a game session; `sonar-level-content.md` §8.1): AI targets with a sonar label
(detectable, sound range > 0, transducer within sound range × on-sonar multiplier; radius
0.975 R); level start/end locations, caves, PvP enemy, mission labels (level/session
hooks); mineral clusters (active mode, scanner on, powered; text only on mouse-over); other
loaded subs that show sonar markers (not connected, not above the level, opposing team
hidden; icon `shuttle` or `submarine`; radius 0.95 R).

A marker: distance = straight-line distance; beyond the sonar range the label uses a
path-finding distance over waypoints, cached and refreshed after a random 1–5 s (4–7 s
when unreachable), and only when the sonar or the target moved > 500 px since
(`sonar-level-content.md` §8.8). Position = offset × display scale (y flipped), clamped to
the given radius along its direction, truncated to whole pixels. Alpha: inside the radius
= max(normalised distance − 0.4, 0) + (150 − mouse distance) ÷ 150 when the mouse is
within 150 px; outside = 1; "text only on mouse-over" → 0 unless the mouse is within 5
px. Icon: the matching `<icon identifier>` sprite of the sonar element with its colour,
else a 6 × 6 red outline square (thickness 2); an empty icon identifier matches the
vanilla `<icon identifier="">` (a 4 × 4 dot; `sonar-level-content.md` §8.7). Label (alpha > 0): name wrapped to 150 px
(`SmallFont`) + line break + `meterformat` with `[meters]` = int(distance ÷ 100); text
alpha = clamp(1.5 − distance ÷ 50000, 0.5, 1); drawn at (x + 10, y) in XNA LightBlue ×
text alpha × alpha on a black × text alpha × 0.8 × alpha background with 2 px padding,
`SmallFont`. The label moves to the left of the marker (x − text width − 10) when the
marker points left **or** its right end passes the frame's **left** edge — always true
inside the display — provided that keeps it on screen (x − text width > 0). Reproduce:
labels are effectively always on the left.

### 7.9 Level-dependent content

Specified in `sonar-level-content.md` (level interface §2, HUD update §3, level blips
§4, other subs §5, creatures §6, explosions §7, markers §8, depth and ice-spire warnings
§9). The docking zoom steps below stay here.

Former hook list:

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
- Signal control (§2.9): `set_rate` writes the recharge speed and places the knob
  (client, no move event); the slider is never disabled, and a drag is overwritten by
  the next `set_rate` (§2.9.6 #6). `disable_output` has no interface element.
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

Implementation status (Abyssal, 2026-12-20): drawn per frame with the item
(`crates/abyssal/src/view/items/draw.rs`, `Indicator`, `charge_indicator`): white quads
in front of the item, the charge from `Simulation::item_charge`. The "1 px" is one world
unit scaled with the item (reading of the original's world-space rectangle, UNVERIFIED).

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
- No controls: signals (relay `toggle`/`set_state`, `power.md`) have nothing to lock or
  override in this interface (§2.9.2).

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
Vanilla oxygen generators have no control inputs; a mod-added `toggle`/`set_active`/
`set_state` changes the generator's active flag through the generic handler, with
nothing shown (§2.9.2).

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
  "Component enabled" is the saved enabled flag that the `toggle` (not "0"),
  `set_active`, `set_state` and `set_enabled` inputs write (§2.9.2); these inputs reach
  every component of the item, so they can also switch e.g. a light (§2.9.6 #8). Disabled
  elements stay visible.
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
- Signals (`set_text`, `signal_in`, `clear_text`, `set_text_color`) only add to,
  clear or recolour the history; the input box is never locked by them (§2.9.2).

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
  list of §2.4; its layout and rules are `sub-editor/03-properties.md` §4.8, built by the
  shared property list of §3 there (applied 2026-12-21).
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
13. Signal locks are client-side HUD gates only; the server accepts client changes
    during a lock and lets the next signal overwrite them (§2.9.4).
14. Steering and reactor signal control disable nothing in the interface; only pump and
    engine show the auto-control light (§2.9.3).
15. The pump's target level and the engine's last signalled force outlive their locks
    (sticky) with no indicator (§2.9.1).
16. The pump's power button clears the target level even while `set_targetlevel` holds
    the speed lock (restored by the next signal).
17. Steering `DisableControls` does not gate keyboard steering (§2.9.5).
18. A drag in progress when a lock starts freezes and ends only on the first update after
    the lock (§2.9.3).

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
- Signal control (§2.9), with a fixture circuit feeding the component every n ticks:
  - lock timer f32 decay: positive after 6 steps, negative after 7; HUD lock seen for
    6 vs 7 ticks depending on sender/receiver order; n = 6/7/10 → continuous vs gaps;
  - pump: which inputs set which lock; a `toggle` "0" still toggles and locks; an
    unparsable `set_speed` neither changes the flow nor locks; hijacked ignores all;
    target level sticky until a slider move or power click;
  - engine: sticky last force after the lock; a slider move clears it;
  - steering: 1 s window with the non-strict comparison (autopilot resumes only when
    last < now − 1); manual input in the HUD update replaced by a same-tick signal;
  - reactor: strict 1 s window; pull-back at 5/s without overshoot; slider placement;
    signals ignored while `PowerOn` is false;
  - battery: `set_rate` places the knob without a move event; NaN/∞ ignored;
  - custom interface: `toggle` "0" ignored, `set_enabled` "0" disables every element;
  - server read of client events ignores locks (pump keeps the target level only while
    its own speed lock runs).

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
| N | Vanilla sub, nav terminal powered (§2.9.6 #1): engine interface | engine frame as §4.4; auto-control light lit, force slider in the disabled colour |
| O | Same, ballast pump interface, pump on | pump frame as §3.4; auto-control light lit, speed slider disabled, power button enabled |

Also once each at 1280×720 and 2560×1440 for A, C, D (values derived by the same rules;
the test computes them from our implementation and compares to the original's screenshot).

### 19.3 Interaction parity (manual or scripted against the original)

Slider steps (pump 21, engine, battery 11, reactor 1/255), keyboard reactor/steering
control rates, nudge buttons (500 ÷ zoom), maintain-position click mapping, sonar wheel
zoom, directional ring drag, docking button flows in single player, custom interface
button press → signal on the wired output.
Signal control (§2.9.6): examples 1–8 built in the sub editor's test mode. Record per
tick the auto-control light, slider enabled state and the controlled value; compare the
lock length (6/7 ticks), the sticky force/target level after cutting the nav terminal's
power, the reactor pull-back at 5/s, and the door/siren behaviour.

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
6. Signal control timings and visuals (§2.9; all derived from the source): the 6/7-tick
   lock, the flicker of example 3 with a 10-tick circuit, the disabled-colour fade on
   the engine slider, and the frozen drag of quirk 18. Check: §19.3 signal-control
   recordings, plus a screen recording of example 3.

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
- `reactor.md` §7.2 "Generic inputs (`signals.md` §7.1) are handled first by the base
  component": wrong. The reactor's base handler handles only `shutdown` and does not
  forward to the generic handler, so `toggle`/`set_active`/`set_state`/`activate` do
  nothing on a reactor. `signals.md` §7.1 is right; fix the sentence in `reactor.md`.
- `engine-steering.md` §5 (`set_force`): add that the last received force is sticky after
  the 0.1 s lock and keeps the engine at the last signalled thrust when the nav terminal
  stops sending (e.g. unpowered); §17 could take §2.9.6 #2 here as a worked example.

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
- Signal control versus manual control (append to the entries above, same spec §2.9):
  `Pump.cs` (S, C, server) — "lock timers, sticky target level, server read ignores
  locks"; `Engine.cs` (S, C, server) — "control lock, sticky last force";
  `Steering.cs` (S, C, server) — "velocity_in window and manual override, DisableControls
  enabled rules"; `Reactor.cs`, `ReactorBase.cs` (S) — "signal window, 5/s pull-back,
  slider placement"; `PowerContainer.cs` (S, C, server) — "set_rate writes the knob, no
  lock"; `CustomInterface.cs` (S) — "enabled-flag inputs"; `Door.cs` (S) — "button vs
  signal, cooldown (doors.md)"; `ItemComponent.cs` (S) — "generic inputs,
  AllowInGameEditing". (spec: docs/specs/machine-interfaces.md §2.9)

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
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUIScrollBar.cs` (append) — "Disabled bar
  skips its update (frozen drag), relative drag by mouse delta. (spec:
  docs/specs/machine-interfaces.md §2.9.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/SubmarineBody.cs` (append) — "Sub outline
  polygon: gift-wrapped wall corners (+rotation), no hulls, rebuilt on flip. (spec:
  docs/specs/machine-interfaces.md §7.4.1)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Sonar.cs` and
  `Steering.cs` (append) — "Point blips of items (`sonarsize`) and characters (mass
  clamps); keyboard steering nudge in steering-input units. (spec:
  docs/specs/machine-interfaces.md §6.6, §7.6)"

---

## Implementation status (Abyssal)

Code:
- `crates/abyssal-ui/src/hud/machines/` — the interfaces are built with their own `Ui` tree
  (styles, layout groups, sliders, buttons, tick boxes, list boxes, text boxes) from a model
  the client fills every frame; they return `MachineAction`s. `frame.rs`: `<GuiFrame>`
  parsing (§2.1: defaults, `rect` error, sentinel offsets, `color`, `draggable`,
  `hidedragicons`), HUD properties (§2.3), item frame margin/offset (§1), overlap
  prevention (§2.4 step 3: size order, clamp, 100 rounds, axis lock, outside-side rule,
  disallowed areas), the close rule (§2.6), normalize and limit-string helpers (§2.8), the
  French punctuation rule. `widgets.rs`: drag handle with icon and settings button
  (§2.2: drag inside the item HUD area, icon-overlap validation with flash, refused drop
  with `PickItemFail`, reset/lock context menu; offsets and locks are kept per item and
  component for the session), indicator lights, lines, rotated sprites and lines.
  `mod.rs`: `MachineHud` (build on a change of the active set or resolution, active-HUD
  layout with saved offsets and clamp-only frames, update/draw order with custom-drawn
  components, overlays over container slots, tooltips last).
- Interfaces: reactor (§5: tree, lights and buttons with the blink phase and the meltdown
  precedence, sliders bound to the targets or the actual values, keyboard control over the
  padded area with run/crouch rates, auto-temp switch, power button, boost buttons with the
  boost sounds of §5.3, meters with sectors, jitter and pointer, temperature meter with
  bars, blink fill and range indicators, the 25-sample graph, the fuel window with the
  reactor's container laid out in it), pump (§3), engine (§4), batteries/supercapacitors
  (§9.1–§9.3, recharge warning fill), junction boxes and relays (§10, digital displays),
  custom interface (§12: buttons, tick boxes, text rows; shown when the element has a
  property or a wired connection; frame hidden with nothing shown), terminal (§13:
  history with filler, 60-line cap, input box with focus on selection, Enter sends),
  fabricator and deconstructor (`fabricators.md` §8–§9).
- Inventory interface (`hud/inventory/`): containers inside interfaces (`HudEmbedded`: §3.1
  with a target rectangle, slot input, drag and drop, drawing), draw phases split for the
  order characters → frames → container slots → overlays → front layer → tooltips; clicks
  inside other interface frames do not close a container window.
- Rendering: `DrawCmd::Rotated` (rotated quads; sprite instances gained a rotation, used by
  the meters, pointers and graph lines).
- Client (`crates/abyssal/src/view/machines.rs`, `viewer.rs`): which components of the
  selected item show (selectable with a `<GuiFrame>`, ordered by `HudLayer`), models from
  the simulation (reactor state and ranges, power devices, pumps, engines, batteries,
  junction boxes/relays incl. the relay's `power_out` load, terminals, custom interfaces,
  fabricators, deconstructors), actions applied through `Simulation` (reactor targets,
  power, auto temp, boost with last user and degree of success from the character's
  skills; pump active/flow; engine force and user; recharge speed; terminal text; custom
  interface buttons and tick boxes), the container window suppressed when an interface draws
  the container, mouse consumption, controls disabled over the reactor, Escape closing, and a
  focused text box taking the keyboard. Debug key M gives the controlled human a fuel rod,
  materials, a crowbar and scrap.

Tests (`hud/machines/tests.rs`, `frame.rs`, `devices.rs`, `widgets.rs`): frame rectangles of
the pump fixture and the reactor (§5.4: frame, padded, help, drag icon, settings, fuel
inventory area exact; meters, sliders, temperature column and graph within 2 px), the
fabricator layout of `fabricators.md` §8.9, f32 products, battery and screwdriver overlap
cases, close rule, limit string, reactor lights and buttons, slider → fission target,
dragging with a kept offset, pump/engine slider mappings and thresholds, junction box
lights. Screenshots (release, 1920×1022 drawable of a 1920×1080 window, English):
`/tmp/claude-1000/s/278554437582/scratchpad/machine-ui/` (reactor off and on with automatic
control, fabricator idle and fabricating a welding fuel tank, deconstructor, medical
fabricator, junction box, pump), checked by eye only.

Signal control (§2.9): the pump's and engine's auto-control lights follow their lock timers
(the simulation's `speed_lock`/`active_lock`, `lock_timer`), their controls are disabled
while locked and their knobs follow the values while the primary button is not held; a
pump power click or slider move clears the target level, an engine slider move clears the
last received force (sticky values otherwise stay); reactor and battery knobs follow the
targets each frame while not dragged, so signal pulls show (§2.9.6 #5, #6); custom
interface elements are disabled with the interface's enabled flag; the reactor ignores the
generic `toggle`/`set_active` (its handler replaces the default one, `reactor.md` §7.2).
Steering (`velocity_in`): the interface shows no sign of signal control (§2.9.2). Disabled-control
drags freezing (§2.9.3 last-but-one point) follow the generic scroll bar, which simply
skips its update while disabled.

Assumptions and deviations:
1. `hudpriority` (INT §14.2) is applied by the view: when any active interface has a
   priority above 0 only the highest stay, so a damaged machine shows only its repair
   frame (§14, contents `repair.md` §8, 2026-12-21) and a screwdriver selection shows the
   connection panel with the repair frame.
2. Saved frame offsets and locks live in the client for the session; they are not written
   to the item's `GuiFrameOffset`/`LockGuiFramePosition` or saves.
3. The reactor's temperature column is sized after layout (meter = column − 2 buttons − 2
   spacings) instead of the stretch result (±2 px against §5.4).
4. The infographic (§5.6), the item-in-use warning (§2.5) and disallowed areas (no crew
   list or chat box yet) are not implemented. Alternative layouts and linked side-by-side
   items are (below).
5. Custom interface: number inputs are text boxes; text box values are not sent yet; key
   bindings of buttons (§12.3) are not handled.
6. The graph samples are taken by the client every 500 ms of frame time.

Navigation terminal and sonar (2026-12-20; `hud/machines/steering.rs`, `sonar.rs`, client
`steering_model`/`sonar_model`/`apply_steering` in `view/machines.rs`):
- §6.1 the three components with their frames, layers and overlap rules; the steering
  graphics are drawn by the sonar view after its picture (the original draws the hidden
  steering area from the sonar's draw callback); the steering tip is a child of the view.
- §6.2 sonar control box (mode switch with `UISwitch`, passive/active lights with tips,
  zoom label and slider, divider, directional switch and label, mineral scanner row with
  the box resizes; labels normalized), §6.3 steering control box (switch, lights,
  autopilot box with the three radio boxes, limited and normalized labels, the end box
  shown only with an end location; enabled states refreshed on autopilot/disable
  changes), §6.4 status box (three rows, columns normalized, values "0.0"/"0.0"/int, no
  controlled sub → 0/0/−1000) and docking box (button and four nudges; hidden: docking
  mode needs docking targets, which the level-less view has none of), §6.8 rectangles
  (test `nav_terminal_rectangles_at_1080p`, ±2 px).
- §6.6 steering view: FG-squircular input arrow (`SteeringIndicator`, 100 px), target
  velocity arrow (gray, 90 px, y scale 0.7), the red 8 × 8 square when the mouse is in
  the inset area, maintain-position indicators (orange pulse, clamped offset); mouse
  steering inside the steer radius (input or position to maintain), controls disabled
  over the view, keyboard steering (run: 200/s; else the accumulating nudge). Tip:
  `SteeringNoPowerTip` without power, the maintain-position tip in autopilot.
- §7.1–§7.4 sonar view: geometry (R = half width × 0.8, display scale), focus only inside
  the inscribed circle, zoom slider and wheel, directional ring with hover/drag button
  sprites and drag, steer radius coupling, draw order (background, directional
  background and button, ping circles (directional rotated), blips, the own sub's
  outline in LightBlue × s × 0.5 width 4 with the `LineSprite`, clipped to the display;
  sector lines with their fade; overlay; signal warning ≤ 0.5).
- §7.5–§7.6 blips: aging with the distortion rate; generated by each ping's annulus from
  characters outside hulls (directional sector respected), drawn twice (main and jittered
  half-alpha) with the default colour gradient and the §7.6 scale.
- §8 sonar monitor layout (control box with the 16:9 max size, view bottom right with the
  ratio offset; test `sonar_monitor_rectangles_at_1080p`).
- Linked side-by-side items (`interaction.md` §14.2) and `<AlternativeLayout>` (§2.4):
  the selected item's linked items marked `DisplaySideBySideWhenLinked` add their
  interfaces; with more than one interface, components with an alternative layout use it
  (Humpback: the status monitor beside the nav terminal). Their component indices are
  offset per link (`LINKED_COMPONENT_STRIDE`) and actions are routed to their item.
- Sounds: the ping's OnUse item sounds and the OnUse status-effect far sounds
  (`sonar.md` §4.2, run by the simulation on every ping); `UISwitch` on the mode
  switches; `Select` on the other buttons.

Sonar/steering not yet: docking ports and the docking indicator (§7.7), markers (§7.8,
no AI targets with sonar labels, no other subs or level in the level-less view), the
level hooks of §7.9, items outside hulls as blips (prefab sonar size is not loaded),
pressure and ice-spire warnings (need a level), the client network (§6.7, §7.2
multiplayer).

Spec answers (2026-12-20), **implemented**: the outline is built at sim build from the
wall corners (`sim/sonar_view.rs`: `wall_corners`, `gift_wrap` with the guard, the
fallback triangle, sim units, `None` without hulls; tests `worked_example_outlines`,
`rotation_is_plus_theta_about_the_centre`, `sonar_sources_from_items_outside_hulls`);
subs never flip in Abyssal yet, so the horizontal-flip rebuild has no caller. The keyboard
nudge is `sonar.rs` `Nudge` (test `keyboard_nudge_worked_example`: 0.1 / 4.85 / 100,
release → 57.7, tap → k 0.05); the run key does not set the user. Point blips use
`Simulation::sonar_sources` (characters: simplified body or enabled limbs with
non-zero positions, body masses; items with prefab `sonarsize` outside hulls, loose, held
in a hand slot or in a container whose first `ItemContainer` shows its items) and
`point_blips` (annulus, radius pre-check from the ping source, exact-length offsets,
Visible; test `point_blip_worked_examples`). The rules were:
1. **Sub outline (§7.4.1).**
   - Build it from **wall corners only**: structures whose prefab declares a body. Do not
     use hull (room) rectangles.
   - Rotate the corners by **+rotation**, ignoring flips.
   - Use the gift-wrap rules: start at the first leftmost point; clockwise; collinear
     points kept by input order.
   - Store the result in sim units relative to the sub, built at body creation and on
     horizontal flip, with no outline for a sub without hulls.
   - Tests: the two worked examples (single wall; two walls in both input orders: 6 vs 5
     vertices).
2. **Keyboard steering (§6.6).**
   - Units are steering-input units (S is ±100 per axis).
   - Keep the client state (c, k). Add the **accumulated vector** k to S each update
     while |k|² > 0.01. Do not add `dir × 0.2 c`.
   - Decay k only when it was applied. Reset both on the gate. The run key path does not
     set the user.
   - Test the worked example: S = 0.1 on update 3, 4.85 on update 12, 100 on update 59;
     a release after 30 updates coasts to 57.7; a 2-update tap stores k = 0.05.
3. **Point blips (§7.6).**
   - Characters: simplified → fade clamp(m, 0.1, p), scale clamp(0.03 m, 0.1, 2), no
     offset. Limbs → fade clamp(limb mass, 0.1, p), scale clamp(0.1 × limb mass, 0.1, 2),
     random offset of exact length limb mass ÷ 10. The display-radius pre-check is
     measured from the ping source.
   - Load `sonarsize` on item prefabs (`abyssal-content`). Make items outside hulls
     visible by the §7.6 rule (inventory, holdable or container visibility; annulus only;
     offset of length `sonarsize`; fade clamp(size, 0.1, p); scale clamp(0.1 × size,
     0.1, 10)).

Autopilot controls (2026-12-22, `engine-steering.md` §7.4): the three destination boxes with
the location names (current and selected location at the round's start; the `play --level`
test round, which has no locations, shows "Start" and "End"), one group (a click on the
selected box only makes the tick sound), the destination tip, the ice-spire warning, the
nudge buttons, the docking-mode shift of the position to maintain, mouse clicks in the view
moving the position only without a level destination, the real-world depth in the status box,
and the start and end location markers (§7.8, `sonar-level-content.md` §8.2, §8.8). Tests:
`destination_boxes_and_sounds`, `nudge_buttons_move_the_position`,
`view_clicks_keep_the_level_destination`, `markers_are_placed_and_faded`; ignored install test
`autopilot_texts_fit_in_every_language` (en/ru/de, 1920×1080 and 1280×720, a long location
name). Not checked on screen.

Docking on the sonar (2026-12-22, user report): §7.7 in full (port strips, docking indicator),
the display offset of §7.1, the docking zoom steps of §7.9 and the markers of other submarines
(§7.8). The visibility rules are in `sim/docking/mod.rs` (`sonar_ports`, `sonar_marked_subs`),
the drawing in `hud/machines/sonar.rs` (`port_strip`, `docking_lines`). A linked submarine
counts as a shuttle (the file's `Shuttle` tag is not loaded). Tests: `shown_docking_ports`,
`docking_port_strips`, `docking_indicator_lines`, `docking_zoom_steps`. Mission markers come
from `Simulation::mission_markers`. Not yet in §7.8: AI targets, caves, mineral clusters. Not checked on screen.

Not yet: the in-world battery charge indicator (§9.5), screenshot parity against the
original (§19.2), other resolutions. The repair interface (§14) is done (`repair.md`
status; `repair_interface_layout` checks scenario K's frame (568, 741, 400, 180)); the
connection panel (§15) follows the wiring spec.

Long-text fix (2026-12-21, `HANDOFF.md` 0i): the shared normalize helper (`frame.rs`
`normalize`, §2.8) now requests horizontal auto-scaling on every block before measuring
(`normalize_with` adds vertical); before, blocks without their own auto-scale stayed at scale
1, so the junction box's Russian left labels ("Энергия"/"Нагрузка", `LargeFont`) overflowed
their 40 % cells and were clipped. `Ui::set_auto_scale` now also reaches tick-box labels
(indicator lights). The digital display value now follows §2.8: scale = max((height − 10) ÷
`DigitalFont` line height, 0.1), limited so "8888" fits the width, the same for both
displays. Every interface that normalizes (pump, engine, reactor, junction box, steering,
sonar, custom interface, fabricator) gets the fix. Ignored install test
`crates/abyssal-ui/tests/machine_labels_install.rs` (Russian, install fonts: overflowing
`LargeFont` labels shrink to their blocks with one common scale). Not yet re-checked on
screen (the user's game was running).

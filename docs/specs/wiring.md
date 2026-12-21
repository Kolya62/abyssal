# Wiring: connection panels and wire items (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how players and the
sub editor **change** wiring: the `ConnectionPanel` component (who may open it, locks,
the panel interface: connector layout, labels, wires, hover, tooltips, sounds), the
rewiring rules (dragging wire ends between connectors, disconnecting, hanging wires,
taking a wire off a panel, connecting a held wire), the electrical shock on rewiring, the
`Wire` item component in the hand and in the world (connecting ends, node placement,
length limit, node cleaning, drawing extras), how a change reaches power grids and signal
recipients, and the sub editor differences. Networking appears as hooks only.

The circuit box (`CircuitBox` component, its internal components, wires, labels and its
editor view) is in `circuit-box.md`.

**Not repeated here** (owned elsewhere, linked):

- Connection data, wire set order, name lookup, signal walk, connection effects, saved
  `link`/`nodes` format and the network payload of the panel event: `signals.md` §3, §4,
  §6, §12, §14; power-side data and grid bookkeeping on connect/disconnect: `power.md`
  §2.1, §3.4–3.6.
- `.sub` element layout and id remapping: `submarine-format.md` §3.3.2–3.3.3, §4.
- Wire section quads, depth, hanging ends, default wire sprite: `map-entity-prefabs.md`
  §4.8 "Wire".
- Selecting the panel (keys, required items, `canInteractWith` rule for wires) and the
  use of a held wire: `interaction.md` §3.4 step 6, §3.8, §6.3, §10.3, §16.2.
- Inventory moves, item drag and drop and their release rules: `inventory.md` §4, §7.3,
  §8, §12.2; `inventory-hud.md` §8.5, §8.11.
- The outer machine-interface frame (`<GuiFrame>`, placement, item frame margin):
  `machine-interfaces.md` (in progress), `inventory-hud.md` §4.2–4.3.
- Status effect application (`OnFailure` shock): `status-effects.md`; random streams:
  `random.md` §3.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§15 says how). Terms
introduced here (hanging wire, held wire, panel user, effective lock) are ours.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Items/Components/Signal/ConnectionPanel.cs`, `C/Items/Components/Signal/ConnectionPanel.cs`,
  `V/Items/Components/Signal/ConnectionPanel.cs`
- `S/Items/Components/Signal/Connection.cs`, `C/Items/Components/Signal/Connection.cs`
- `S/Items/Components/Signal/Wire.cs`, `C/Items/Components/Signal/Wire.cs`,
  `V/Items/Components/Signal/Wire.cs`
- `S/Items/Components/ItemComponent.cs` (degree of success, required items)
- `S/GameSession/GameSession.cs` (lock all default wires), `S/Map/Submarine.cs` and
  `S/Map/Outposts/OutpostGenerator.cs` (outpost locks), `S/Networking/ServerSettings.cs`
  (`AllowRewiring`, `LockAllDefaultWires`)
- `C/Items/Components/StatusHUD.cs` (debug wiring view from equipment),
  `C/DebugConsole.cs` (`debugwiring` command), `C/GUI/GUI.cs` (wire cursors),
  `C/GUI/GUIStyle.cs` (item frame margin and offset)
- `C/Screens/SubEditorScreen.cs` (wire picker list, wiring mode)
- `S/Map/Submarine.cs` (grid size), `L/Utils/MathUtils.cs` (rounding helpers)
- Install data: `Content/Items/**/*.xml` (`<ConnectionPanel>`, `<Wire>`, wire items),
  `Content/UI/style.xml` (styles `ConnectionPanel`, `ConnectionPanelFront`,
  `ConnectionPanelLabel`, `ConnectionPanelConnector`, `ConnectionPanelWire`,
  `ConnectionPanelConnection`, `ConnectionPanelScrew`), `Content/Submarines/Humpback.sub`.

---

## 1. Overview

An item with a `ConnectionPanel` owns an ordered list of **connections** (inputs and
outputs). A **wire** is a separate item with a `Wire` component that has two **ends**;
each end is empty or holds one connection. A wire whose both ends are set carries
signals and can join power grids (`signals.md`, `power.md`). A wire may also be:

- **held**: in a character's inventory (usually a hand), with zero or one end connected
  — this is how a wire is run from one item to the next;
- **hanging**: connected at at most one end, lying in no inventory, and listed in the
  *disconnected wires* of a panel it was taken off (drawn at the bottom of that panel,
  sparking);
- **free**: a loose item in the world or in a container, no ends (nodes cleared).

Rewiring always happens through a panel interface: the player opens an item's panel with
a screwdriver equipped and drags wire ends between that panel's connectors, off the
panel, or from the held wire onto a connector. The wire's path through the submarine is a
list of **nodes** (sub-local points) placed while the wire is held.

## 2. Data

### 2.1 `ConnectionPanel` component

| Attribute / element | Default | Meaning |
|---|---|---|
| `Locked` | false | Saved, editable; instance value always used. Locked panels cannot be rewired in game (§3). |
| `<input>` / `<output>` children | — | Connections, at most 256 (`signals.md` §3.1). |
| `<GuiFrame>` | none | The interface frame (§5.1). Vanilla: `relativesize="0.2,0.32" minsize="400,350" maxsize="480,420" anchor="Center" style="ConnectionPanel"`; junction boxes and distributors bigger. Without a frame there is no interface. |
| `<RequiredItem>` | — | Vanilla: `screwdriver`, type `Equipped`. Checked to open (interaction spec) and every update while open (§4). |
| `<RequiredSkill>` | none | Drives the shock roll (§6.7). |
| `<StatusEffect type="OnFailure">` | none | The shock (§6.7). |
| generic component attributes (`selectkey`, `canbeselected`, `msg`, `hudpriority`, …) | | `interaction.md` §1.3. |

Runtime state (not saved unless noted):

- **user**: the character that has the panel open (or none);
- **disconnected wires**: a hash set of wires hanging on this panel (saved as
  `disconnectedwires`, `signals.md` §12.1);
- **temporarily locked** flag and **locked in a non-player outpost** flag (§3.1);
- the component is always active while it has a user or hanging wires; signals and status
  effects **cannot** deactivate it (setting "active" from outside is ignored).
- It ignores all signals.

At load (after the item's components exist) a content check: if the item has a
**dynamic** physics body and no `Holdable` with `attachable="true"`, report a content
error ("has a connection panel but cannot be wired"); the item still loads.

### 2.2 Connection display fields

The simulation fields of a connection are in `signals.md` §3.1 and `power.md` §2.1. The
fields used only by this spec:

- **Display order**: `displayorderoverride` if present, else one more than the largest
  display order among the **same-direction** connections defined before it (0 for the
  first). The panel draws and the circuit box lists connections by ascending display
  order (stable: equal values keep definition order). Vanilla uses −1 for the circuit
  box's `signal_in0`/`signal_out0` so they come first.
- **Display name**: the text tag in the instance's `displayname`; if the instance element
  has no `displayname` attribute (the usual case for `.sub` files), the prefab's panel is
  searched for a connection whose `name` equals the instance name or lists it in
  `aliases` — or, during an **item swap**, whose index equals this connection's index —
  and its `displayname`/`fallbackdisplayname` are used (the **last** match wins). A tag may
  carry variables after `~` (`connection.signalinx~[num]=1`); only the part before the
  first `~` is tested for existence. The tag is used if it exists, else the fallback tag
  if that exists, else the raw connection name.
- **Display name override**: set by a circuit box's pin label (`circuit-box.md` §7.2);
  when set it replaces the display name everywhere the panel shows it.
- **Max player-connectable wires**: `maxplayerconnectablewires` (default = max wires).
  Only the drop-on-connector rule (§6.2) uses it.

### 2.3 `Wire` component

| Field | Default | Saved | Meaning |
|---|---|---|---|
| ends | none, none | via panels' `link` | Two connection slots, index 0 and 1. |
| nodes | empty | `nodes` | Sub-local points of the path; ≤ 255. |
| sections | — | — | One per consecutive node pair, rebuilt on every node change (§7.9). |
| `Width` | 0.3 | editable (saved) | Drawing thickness factor. |
| `MaxLength` | 5000 px | no | Length limit while running the wire (§7.4). |
| `HiddenInGame` | false | no | Not shown on connection panels outside the sub editor. |
| `NoAutoLock` | false | yes | Exempt from "lock all default wires" (§3.4). Set to true by the game whenever a character holds the wire in game (§7.4). |
| `UseSpriteDepth` | false | yes | Drawing depth source (`map-entity-prefabs.md`). |
| `DropOnConnect` | true | no | When both ends become connected, the wire leaves the inventory it is in (§7.2). Circuit boxes set it false for their internal wires; equipping sets it true. |
| hidden | false | no | Runtime flag (docking-port wires); hidden wires are neither drawn nor listed on panels. |
| own lock | false | no | Set by "lock all default wires"; see effective wire lock §3.3. |
| length | 0 | no | Sum of section lengths. |
| min/max node position | 0 | no | Node extents for visibility culling. |

Constructing a wire marks its item shootable (`interaction.md` §1.2) and inactive.

Vanilla wire items (`Content/Items/Electricity/signalitems.xml` and others): tag `wire`
(plus `electricalwire`), `<Wire />` with no attributes, `Holdable` slots
`Any,RightHand,LeftHand`, max stack 32 (8 in a character inventory). Colours come from
the item's sprite colour.

### 2.4 Survey of vanilla panels (install 1.15.40.0)

| Panels | Required skill | `OnFailure` shock | Required item |
|---|---|---|---|
| 333 (doors, logic, sensors, lights, most devices) | none | no | screwdriver |
| 21 (junction box, distributor, shuttle battery, supercapacitor, charging dock, engines, fabricators, deconstructor, planters …) | electrical 55 | yes | screwdriver |
| 2 (`battery`, `ethanolpowergenerator`) | electrical 55 | yes | `Screwdriver` (capitalised; identifiers are case-insensitive) |
| 5 (nav terminal, shuttle nav terminal, sonar monitor, status monitor, surveillance centre) | electrical 40 | yes | screwdriver |
| 3 (oxygen tank shelves, diving suit locker) | electrical 25 | yes | screwdriver |
| 3 (reactors incl. `outpostreactor`) | electrical 70 | yes | screwdriver |
| 1 (`junctionbox_tutorial`) | electrical 30 | no | screwdriver |
| 73 alien/ruin items | none | no | none (59) or none at all (14) |

The vanilla shock effect (junction box): target the character's hands, sound
`Electrocution1.ogg` range 1000, a spark explosion (range 100, force 1, no flames, no
shockwave), afflictions `stun` 4 (probability 0.5), `electricshock` 60, `burn` 5, five
`ElectricShock` particles; `AllowWhenBroken="true"`. Values are read from the install.

## 3. Locks and permissions

### 3.1 Effective panel lock

A panel is **effectively locked** when `Locked` is true or it is **temporarily
locked**. Temporarily locked = any of:

- the explicit temporary flag: set by the outpost generator on doors of removed/blocked
  outpost connections (also makes the door item non-interactable, `doors.md`);
- the **non-player-outpost** flag: set on every panel of a non-player outpost (and its
  connected modules) unless the outpost's generation parameters say `AlwaysRewireable`;
  the outpost spec toggles it when the player team gains or loses the outpost;
- the item has a `DockingPort` that is docked, while the loaded level is an outpost
  level.

None of the temporary flags is saved.

### 3.2 Server rewiring permission

In multiplayer the server setting `AllowRewiring` (default true; host setting) gates all
in-game rewiring. A panel **always allows rewiring** regardless of that setting when its
item has no submarine, or its submarine type is wreck, beacon station, AI-controlled or
ruin.

*Rewiring allowed* (client, for the interface) = single player, or `AllowRewiring`, or
the panel always allows rewiring. The server additionally refuses every client panel
change while the panel is effectively locked or `AllowRewiring` is false — **without**
the "always allows" exception (derived quirk: in multiplayer with rewiring disabled, a
wreck panel shows as rewirable on the client, but the server ignores the change without
any reply, so the client keeps showing its local change until the next panel event for
that item; reproduce).

### 3.3 Effective wire lock

A wire is **locked** when (in multiplayer with `AllowRewiring` false → never; this
shortcut returns "not locked" because rewiring is blocked anyway) its own lock flag is
set, or the panel of either end is effectively locked. Locked wires cannot be dragged
(§6.1) and are labelled as locked (§5.4); a client that tries anyway is logged by the
server as an error and ignored for that wire.

### 3.4 Lock all default wires (round start, multiplayer)

When a round starts and the server setting `LockAllDefaultWires` is on: for every item of
the main submarine (and of the second main submarine in PvP), including items of docked
connected subs: a circuit box becomes temporarily locked (`circuit-box.md` §3); a wire
with `NoAutoLock` false and at least one connected end gets its own lock flag. Wires a
player has held in game have `NoAutoLock` true (§7.4), so wires laid by players stay
free after the next round start.

### 3.5 Disabled items and `NonInteractable`

- A wire whose item is **disabled** (map entity disabled flag, e.g. by a linked outpost
  module) is labelled "locked" and cannot be dragged.
- An item that is not interactable (`NonInteractable`, wrong team) cannot be selected at
  all (`interaction.md` §3.2), so its panel never opens.

### 3.6 Can the panel be rewired at all

Selecting the panel fails when the item has a **dynamic** physics body and is **not**
inside a circuit box (a loose signal component must first be attached to a wall). Items
inside a circuit box are always rewirable by this test (the circuit box wires them,
`circuit-box.md` §6).

## 4. Opening and keeping the panel open

- **Select** (`interaction.md` §6.3): refused by §3.6; otherwise the selecting character
  becomes the user, the component becomes active, success; server: a panel event
  (hook §11).
- **Use** returns true only for the current user (keeps the use input from acting on the
  world while the panel is open).
- **Update** (every item update while active; the broken update does the same):
  1. Client extras (§5.10).
  2. If there is no user, or the user no longer has this item as primary or secondary
     selection: (server) send a panel event if there was a user; clear the user; become
     inactive if there are no hanging wires; stop.
  3. If the user is disabled or no longer has the required items (equipped screwdriver;
     no message): clear the user and become inactive; stop. (The user's selection is not
     cleared here; the interface stops drawing because the user is gone.)
  4. Animate the user's hands towards the item: "use item" pose at the item's world
     position, standing unless climbing, with a hand move of (0, 100 × ((total time / 10)
     mod 0.1)) — a slow upward sawtooth of up to 1 px per second-cycle (derived; tiny).

## 5. The panel interface (client)

Drawn only for the **controlled** character when it is the panel's user and has the item
as primary or secondary selection. All sizes below are at GUI scale `s` (`ui-style.md`
§3; `s` = 1 at 1920×1080, HUD scale 1). `s·n` means `n × s`; "int(…)" truncation where
the original uses integer helpers.

### 5.1 Frame and areas

- The frame is the component's `<GuiFrame>` (outer frame rules: `machine-interfaces.md`).
  It is recreated on resolution change.
- **Label overlap growth** (on creation): reset the frame to its XML relative size and
  max size, then compute (§5.2 positions) every label's background rectangle (§5.3); let
  *rightmost input label edge* and *leftmost output label edge* start at the frame's
  centre x. If the leftmost output edge < rightmost input edge, widen by the overlap
  + int(15 × s). Then grow the height in steps of 10 px until both connector intervals
  (§5.2) are ≥ the connector sprite size (35 × s). If the size changed (width differs or
  height grew), cap it at: width ≤ 2 × min(centre x − crew area right, centre x − chat
  box area right); height ≤ 2 × min(centre y − message area top's bottom, inventory top
  y − centre y) (HUD layout areas, `inventory-hud.md` §2.11); raise the max size to it
  and resize. (Derived: widening only ever increases; a frame already wider than needed is
  left alone.)
- A custom draw layer covering the whole frame draws everything (§5.2–5.9), then the
  **front overlay**: every sprite of style `ConnectionPanelFront` stretched over the frame
  (white). It is the first child, so other children draw over it — there are none in
  vanilla except:
- **drag area**: an invisible rectangle = frame size − item frame margin, centred,
  offset by the item frame offset (`inventory-hud.md` §4.2: margin (50, 56) × sliced
  sprite scale, capped by the `ItemUI` style's slice borders; offset (0, 3) × sliced
  sprite scale). It blocks the frame's drag handle and clamps the dragged wire end
  (§5.6).

### 5.2 Connector layout

Let the frame rectangle be (x, y, w, h). Inputs are on the **left**, outputs on the
**right**, each side in ascending display order.

| Quantity | Value |
|---|---|
| first input connector centre | (x + 80·s, y + 60·s) |
| first output connector centre | (x + w − 80·s, y + 60·s) |
| input interval | int((h − int(60·s)) / max(number of inputs, 1)) |
| output interval | int((h − int(60·s)) / max(number of outputs, 1)) |
| connector sprite size | 35·s (sprite `ConnectionPanelConnection`, state None, scaled to that width) |
| first wire start, inputs | (x + 5·s, y + 30·s) |
| first wire start, outputs | (x + w − 5·s, y + 30·s) |
| wire interval | int((h − int(20·s)) / max(total wires on the panel, 1)) |

Every connector of a side moves down by that side's interval. Wire starts are shared per
side: each connection's wires take consecutive wire intervals; after a connection the
side's wire start moves down by (its wire count × wire interval) — counting hidden wires
even though they are not drawn (derived; hidden wires leave gaps).

The interface is drawn in **two passes** over the connections: pass 1 draws every
connector and its label, pass 2 every wire (so wires are on top). Per-connection order
inside a pass = display order.

### 5.3 Connector labels

- Text = display name in upper case (invariant).
- Input label position: (connector x + 25·s, connector y − text height / 2); output
  label: right-aligned so it ends at connector x − 25·s. Font: small font.
- Background: the first sprite of style `ConnectionPanelLabel` (9-slice) over the text
  rectangle inflated by int(10·s) horizontally and int(3·s) vertically, tinted
  **the style's red** for power connections and **steel blue** (70,130,180) for signal
  connections.
- Text drawn twice: a shadow 1 px lower in black at 80 % alpha, then the text in the
  bright text colour.
- The connector sprite is drawn at the connector centre after the label.

### 5.4 Wires on the panel

For each wire of the connection (wire-set order), skipping: hidden wires; in the game
screen, wires with `HiddenInGame`; the wire being dragged while the mouse is inside the
frame (or always in the sub editor):

- **Line**: from the wire start (§5.2) to a point 30·s short of the connector centre
  along the line, drawn with the sprite of style `ConnectionPanelWire` as a rotated
  rectangle of width 12·s, colour = wire item colour × alpha (alpha 0.5 when the user
  holds a *different* wire, §5.5; else 1). Under it, when hovered, the same rectangle
  at width 17·s in the wire highlight colour (light green 144,238,144).
- **Connector plug**: sprite of style `ConnectionPanelConnector` at the connector centre,
  rotated along the line (+90°), scale 12·s / wire sprite source width.
- **Label**: the far end's item name + " (" + far connection display name + ")", or empty
  when the far end is free; if the wire is locked, a second line with the text tag
  `ConnectionLocked`; a disabled wire item shows only `ConnectionLocked`.
  Placement: for a wire start left of the connector (input side) the text ends at
  start x − 10; for the right side it starts at start x + 10; top at start y − 5; small
  font, black background at 90 % with 3 px padding (so wire labels stick out beyond the
  frame edges). Colour: dim text colour if locked, else highlight colour if hovered,
  else the normal text colour.
- **Hover test** (only if the wire may be dragged, §5.5, and the mouse is not on a drag
  handle): mouse x strictly between the line's ends and squared distance to the line
  < 36; or mouse within 20 px of the connector centre; or the mouse in the label box
  (100 × 14 px, to the left of `start x − 10` for the input side, from `start x + 10` for
  the output side, top at start y − 5).
- After a connection's wires: if the mouse is within 20·s of the connector centre, the
  connector's **hover** sprite (style `ConnectionPanelConnection`, first sprite of state
  Hover) is drawn over it; then, if at least one of its wires is visible and is not the
  dragged one, a **screw** sprite (style `ConnectionPanelScrew`; index =
  floor(connector y / 30) mod sprite count — vanilla has one sprite) at the connector.
- A connector **flash** exists in the original (timer, colour, sine pulse) but nothing
  ever starts it or advances it in 1.15.40.0: dead code, do not draw.

### 5.5 The held wire on the panel

*Held wire for this panel*: only when rewiring is allowed (§3.2) and the panel is not
effectively locked (or always in the sub editor): the **last** item in the user's held
items list that has a wire component; dropped (none) if that wire's single connected end
(the one found as "the end other than none") is on an item of a different submarine than
the panel's.

When there is a held wire and it is not connected to any of this panel's connections, it
is drawn from (x + w/2, y + h) up to (x + w/2, y + h − 150·s) with its label (its far
end's item and connection, or empty), unless it is being dragged with the mouse inside
the frame. Other wires are drawn at 50 % alpha and cannot be hovered or dragged while a
wire is held.

### 5.6 Dragging feedback

While a wire is being dragged (§6.1):

- with the mouse inside the frame: the wire is drawn from (x + w/2, y + h − 10) to the
  mouse position clamped into the drag area, plug at the mouse end;
- the rewiring sound timer is refreshed every frame (§5.10);
- the cursor is the *dragging* cursor; otherwise the *hand* cursor while some wire is
  hovered (`gui-layout.md` cursor states).

The hovered wire (the last one found this frame) is remembered globally; the HUD update
highlights the wire item and the items at both its ends in the world (outline highlight,
`world-rendering.md`).

### 5.7 Hanging wires row

Hanging wires (the panel's disconnected wires) are drawn along the bottom: step =
0.75 w / count; the first at x + w/2 − step × (count − 1)/2, each from (xi, y + h − 100·s)
down to (xi, y + h). Skipped: the dragged one while the mouse is inside the frame;
`HiddenInGame` wires in the game screen (but they still take their x slot). Their labels
(far end, or empty) are drawn **below** the frame, rotated 45°, starting at the bottom
point + (0, 20·s), regular font, white.

### 5.8 Inventory interplay each frame

- During pass 2, if a wire is being dragged and it may be taken off the panel (§6.4
  condition) and it belongs to the current connection or is a hanging wire of this panel,
  the inventory's dragged-items list is set to exactly that wire item (so it follows the
  mouse outside the panel and can be dropped into a slot, `inventory-hud.md` §8.5).
- If the dragged wire is the held wire not connected here, the dragged-items list is set
  to it likewise.
- At the end of the frame, if the mouse is inside this frame, or over any other
  connection panel's custom layer, the dragged-items list is **cleared** (so releasing over
  a panel never drops the item).

### 5.9 Debug wiring view and tooltips

*Debug wiring* is on while the console toggle `debugwiring` is on, or for 0.5 s after an
equipped `StatusHUD` with `debugwiring="true"` updated for the controlled character
(vanilla: electrician's goggles). When on, for every connector:

- a circular glow (style glow sprite, scale 45 / sprite width × s) behind the connector
  (only when the connection has a tooltip): colour transparent by default; power
  connections → red pulse; signal connections → light green while the last received
  signal is < 1 s old, orange (over it) while the last sent signal is < 1 s old. Pulse
  amount = (sin(10 t) + 3) / 4 (t = unpaused total time), then faded towards transparent
  by the signal's age;
- **tooltip** text (shown when the mouse is within 35·s of the connector):
  last received signal < 1 s → tag `receivedsignal` with `[signal]`; else last sent
  < 1 s → `sentsignal`; else for power connections of a powered item: an output whose
  item consumes negative power → `reactoroutput` with `[kw]` = −consumption (truncated);
  an output of a power-transfer or power-container item → `reactoroutput` with the grid's
  power; an input with non-zero (truncated) consumption → `reactorload`. Drawn after
  the front overlay with the generic tooltip (`gui-layout.md`).

Wires themselves also get debug drawing in the world (§7.10).

### 5.10 Sounds and sparks (client update)

- Each hanging wire, each frame, with probability 1/500 (unsynced): sound `zap` at the
  item, and five `spark` particles at the item with velocity (0, −100) + random vector of
  length 100 (unsynced), each particle scaled by a random 0.5–1.
- **Rewiring sound**: any change by the local user (§6) or a remote change seen by this
  client (not caused by the local user) sets a 5 s timer. While the timer runs and the
  user has the panel as primary selection, the sound `rewire` loops at the item (started
  again whenever it stops); otherwise it fades out and the timer resets to 0.

## 6. Rewiring rules

### 6.1 Starting a drag

When nothing is being dragged, a wire on the panel (or the held wire, or a hanging wire)
that is hovered (§5.4) becomes the **dragged wire** while the primary button is held,
if rewiring is allowed (§3.2) and the wire is not locked, its item is not disabled and
the panel is not effectively locked — or always in the sub editor. A dragged wire whose
item was removed is forgotten at the start of the next draw.

### 6.2 Releasing on a connector

When the primary button is released with the mouse within 20·s of a connector C of the
panel (checked in pass 2, connections in display order; the first match ends the drag):

1. Single player only: the **shock roll** (§6.7); on failure nothing changes.
2. If C has fewer wires than its max player-connectable wires, C has a free wire slot
   (max wires) and C does not already hold the dragged wire:
   - remember whether the wire was connected to this panel's item at all;
   - disconnect the wire from every connection of this item (§7.6 "remove from item");
   - connect the wire's first free end to C (§7.2), placing a node only if the wire was
     not already on this item; on success add the wire to C (§8).
3. Multiplayer client: send the panel state (§11). The drag ends.

Moving a wire end between two connectors of the same panel therefore keeps its nodes.
Dropping the held wire onto a connector connects its next end and adds a node at the
item (§7.3).

### 6.3 Releasing anywhere else

When the primary button is released and the drag did not end on a connector:

1. Single player: the shock roll; on failure nothing changes. (Multiplayer: no local
   roll; the server decides.)
2. If one of the wire's ends is on this panel's item: remove it from this item (§7.6).
   Then, if the wire is in no inventory, it becomes a **hanging wire** of this panel;
   else, if both its ends are now free, clear it (§7.7).
3. Multiplayer client: send the panel state. The drag ends.

So dropping a connected wire's end in the empty panel area (or outside the frame)
disconnects it at this item and leaves it hanging there, still connected at its other
end.

### 6.4 Taking a wire off the panel

A dragged wire may leave the panel into the inventory (follow the mouse as a dragged
item, §5.8) when: in the sub editor always; in game only if both its ends are free, or it
is connected to the current connection and its other end is free. A wire connected at
both ends, or hanging while still connected elsewhere, cannot be taken; it must first be
disconnected at its other item.

Released outside the frame, the inventory release step runs first in the frame (update
before draw): over a slot the wire is put there (`inventory-hud.md` §8.5 step 5); over
nothing it is dropped to the floor (step 3; a panel is selected, so "dragging to the
world" is false). Then the panel's own release (§6.3) runs: the wire's end on this item
(if still there) is removed, and a wire now in an inventory with no ends is cleared. Net
effect: the wire ends up **fully disconnected** in the slot (nodes cleared) or on the
floor. (Derived from the update/draw order; confirm per §16 item 2.)

### 6.5 Connecting a held wire

The held wire's first end is connected by dropping it on a connector (§6.2). While it is
held with exactly one end connected, it is **active**: the player places nodes in the
world (§7.4–7.5). Opening the second item's panel and dropping it on a connector connects
the other end; with `DropOnConnect` the wire then leaves the inventory and stays in the
world (§7.2). A held wire whose connected end is on another submarine is not offered on
the panel (§5.5).

### 6.6 Server validation (multiplayer)

The client sends the complete state of the panel after each change (per connection: its
wire ids; plus the hanging wire ids; format `signals.md` §14). The server:

1. Reads the lists, resolving ids to wire items (unknown ids skipped). Extra
   connections in the message beyond the panel's count are ignored.
2. Refuses silently (no change, no reply) if the panel is effectively locked or the server
   disallows rewiring (§3.2).
3. Queues a panel event to all clients (the reply that resets the sender to the server's
   state whatever happens next).
4. Refuses if the client may not access the panel's item, or a wire the client adds that
   is in none of the panel's connections and not hanging here is not accessible to the
   client (`inventory.md` §6.13 / item access).
5. **Shock roll** for the client's character (§6.7). On failure: re-send the panel, the
   character's inventory, and for each held wire its wire state and the panels of both
   its ends; repeat those panel and wire events after 1 s (so late client predictions are
   overwritten); broadcast an "apply `OnFailure` of this component to the character"
   item event; stop.
6. **Removals**, per connection in panel order, per existing wire (snapshot): if the
   client list for this connection lacks it: skip with an error log if the wire is locked
   or disabled; else remove the wire from this item (§7.6); if it is in no inventory,
   make it a hanging wire here; if it appears in no connection list of the message,
   report "wire disconnected" to the karma system (hook); if both ends are now free: log;
   clear it if it is in an inventory, else drop it (dropper = the client's character)
   unless the client lists it as hanging. If one end remains: log only. Finally remove
   it from the connection.
7. **Additions**, per connection, per listed wire not already there: connect the wire's
   first free end to the connection with node placement and a wire network event
   (§7.2), add it to the connection's wire set (no grid bookkeeping here — the connect
   flags grids, §8), log.
8. **Hanging cleanup**: each hanging wire of this panel with both ends free, not listed by
   the client and in no inventory is dropped (dropper = the character) and logged.

The server log lines (`Wiring` and `Inventory` categories) are hooks for the server log
spec.

### 6.7 The shock roll

*Check character success* for character c on this panel:

1. No character → failure (server path only; never happens from the UI).
2. In the sub editor → success.
3. The item has a `Reactor` whose current power consumption is ≈ 0 (near-equality,
   `signals.md` §2.1 tolerance) → success.
4. The item has a `PowerContainer` (battery, supercapacitor) with charge ≤ 0 → success.
5. The item has a powered component (the first one) and no power container, and that
   component's voltage < 0.1 → success.
6. Otherwise: degree of success d = (mean over the panel's required skills of (c's skill
   level − required level) + 100) / 200; with no required skills d = 1. Draw u uniformly
   in [0, 0.5) from the **unsynced** stream (`random.md` §3.3); success if u < d.
7. Failure: apply the component's `OnFailure` effects (delta time 1, user = c) and
   report failure.

Consequences: panels without a required skill never shock; a character at or above the
required level never fails (d ≥ 0.5); a powered junction box (electrical 55) shocks an
electrical-30 character with probability 1 − 0.375/0.5 = 25 %, an electrical-0 character
with 55 %. In single player the roll happens on every release (§6.2, §6.3); in
multiplayer only on the server per received panel state. A reactor producing power is
**not** exempt even if its voltage is low (step 3 fails, step 5 sees the reactor's own
powered component).

## 7. The wire item

### 7.1 Equip, unequip, drop, pick

- **Equip** (put into a hand): `DropOnConnect` = true (a wire in hand must leave the
  inventory once connected); clear the wire (§7.7) unless the sub-editor end pick-up
  (§9) suppressed it; become active.
- **Unequip** and **drop**: clear the wire (drop: unless suppressed); become inactive.
- **Pick** (taking a loose wire from the world): clear the wire; success.

Consequence: grabbing an installed wire item, or moving a held wire between hand and
inventory, always drops all its ends and nodes.

### 7.2 Connecting an end

*Try connect* (connection, place node?, send event?): use end 0 if free, else end 1 if
free, else fail. *Connect at end i*:

1. Fail if either end already holds this connection, or i is not 0/1 (content error), or
   end i is occupied (error).
2. If the other end is on the same item, no node is placed.
3. If the wire item has a body, its submarine becomes the connection item's submarine.
4. Remove the wire from the connection panel's hanging wires; set end i; fix the node
   order (§7.6 "fix ends").
5. If placing a node: §7.3.
6. Mark both ends' power/junction-box state dirty and recipients dirty (§8).
7. If `DropOnConnect` and both ends are now set: every **other** component of the wire
   item runs its drop routine with no dropper (the holdable leaves the hand/inventory
   without the wire clearing itself), the item is removed from its container if any, its
   body is disabled, the wire becomes inactive, and nodes are cleaned (§7.6).
8. If the item has a body, set its submarine again (as 3).
9. If sending an event: (server) wire network event (§11); the wire becomes active iff it
   is in a character inventory and exactly one end is set.
10. Drawable = active or has nodes; rebuild sections.

### 7.3 Placing the node at a connected item

1. Reference submarine = the connection item's submarine. If none: find a structure
   (wall) to attach to at the item's world position; if there is none and the item is not
   an attached holdable, **undo** the connection at this end (end set back to empty;
   the caller still sees success — derived quirk) and stop. Else the reference sub is the
   structure's submarine (may be none).
2. Node = the item's position rounded to the node grid (§7.6), made sub-local by
   subtracting the reference sub's hidden position.
3. If it equals the first node, or (with ≥ 2 nodes) the last node, stop.
4. Which end: with ≥ 2 nodes, if the other end is connected, the new node goes at the
   **end of the list** when the first node is closer to the other end's item than the
   last node is, else at the front; with no other end, at the end when the last node is
   closer to the new node than the first is, else at the front. With < 2 nodes it is
   appended.

### 7.4 While held: preview and length limit

Every update of a wire with nodes (inactive wires without nodes do nothing):

- *User* = the character whose inventory holds the wire. *Edit delay*: 0.5 while the
  user has an item selected, else decreases by the frame time.
- *Wire sub* = the wire item's sub; overridden by end 0's item's sub if set, then by
  end 1's (end 1 wins).
- **Sub editor**: next node = the wire item's position rounded to the grid (unrounded with
  Shift), sub-local; can place. Stop.
- **In game**: if there is a user, `NoAutoLock` = true. If the wire item's sub differs
  from the wire sub (both set): clear the wire (§7.7) and stop (wires cannot cross subs,
  `signals.md` §4).
- Next node position: *attach position* = the user's position + (cursor world position −
  user world position) clamped to length 150, rounded to the grid; without a user the
  item's position. Outside any hull: can place only if a wall is at the item's world
  position; the wire sub falls back to that wall's sub; the next node = attach position −
  sub position − sub hidden position (or the raw attach position without a sub). Inside a
  hull: next node = attach position − sub hidden position; can place.
- **Length limit** (only with a user): current length = sum of node-to-node distances +
  distance from the last node (made absolute again: + hidden position, + sub position if
  the user is outside the sub) to the wire item's position. If it exceeds `MaxLength`:
  pull the user back: direction = normalised (last node − user position) (zero if equal),
  vertical part removed unless the user is in water; force = direction × user mass × 50,
  capped at half the maximum physics body velocity (`physics-body-net.md`); if the gap is
  > 50 px also pose the user's arm towards the user's position + direction × min(150,
  gap). On the server (or in single player), beyond 1.5 × `MaxLength` the wire is cleared
  (server: wire event) — the wire snaps off both items.

### 7.5 Placing and removing nodes (use / secondary use)

- **Use** (primary use with the wire held, `interaction.md` §10.3): only for the
  controlled character with nothing selected; in the sub editor only on the frame the
  primary button is clicked; not on a server. If the next node is set, placing is
  allowed, the edit delay ≤ 0, the wire has ≥ 1 node and the next node is more than 7 px
  from the last node: if there are already 255 nodes the last one is removed first; append
  the next node, clean nodes (§7.6), rebuild sections, become drawable, reset the next
  node; multiplayer client: send the node count and the last node (§11). After the
  guards (whether or not a node was placed): edit delay = 0.1; returns true. The guards
  return false.
- **Secondary use**: controlled character only, not on a server. If ≥ 2 nodes and the
  edit delay ≤ 0: remove the last node, rebuild sections, multiplayer client sends the new
  count. Edit delay = 0.1; drawable = active or has sections.

### 7.6 Node helpers

- **Grid rounding**: node grid = half the submarine grid (16/2 = 8 px): each coordinate
  of (p + 8) is rounded to the nearest multiple of 8 (round-half-to-even on the quotient
  (p + 8)/8, .NET `MathF.Round`), then 8 is subtracted. The result is the nearest multiple
  of 8; an exact half goes to the neighbour that is an **odd** multiple of 8 (8·(2k+1)),
  because the even quotient is taken before the 8 is subtracted. Examples: 4 → 8, 12 → 8,
  20 → 24, −4 → −8, −12 → −8; 3.9 → 0, 4.1 → 8. Rounding is done in 32-bit floats on the
  item position (before making it sub-local).
- **Clean nodes** (repeat until nothing changes): for inner nodes from the second-last
  down to the second, remove node i when its x is within 1 px of both neighbours' x and
  the neighbours lie on opposite sides in y (signs of y differences differ), or the same
  with x and y swapped. (Removes redundant points on straight runs; "opposite sides" uses
  the sign, so a zero difference counts as its own sign.)
- **Fix ends**: let A = end 0's item, B = end 1's item; if exactly one is set, the other is
  taken from the first item (in item list order) whose panel lists the wire as hanging.
  With both known and ≥ 1 node: if the first node (made absolute with A's or else B's sub
  hidden position) is farther from A than from B, reverse the node list and rebuild
  sections.
- **Remove from item**: for each end on that item: if the connection holds the wire,
  mark dirty (§8) and disconnect it from the connection; set the end empty.
- **Remove a connection** (by connection, used by the panel's clear): empty the matching
  end(s), mark dirty.

### 7.7 Clearing a wire

Removes all nodes and sections; removes the wire from every panel's hanging list (server:
panel event for each, unless that item is removed); (server, with a user) karma "wire
disconnected" if any end was set, and a log line naming the ends; marks dirty; then for
each set end: if the connection holds the wire, (server) panel event for that item unless
it is removed, its sub is loading or a level is generating; disconnect it from the
connection; set the end empty. Drawable = has sections (false).

### 7.8 Removal

- **Wire item removed**: if it sits in a circuit box, the box drops its internal wire
  (`circuit-box.md` §6.3); then the wire is cleared.
- **Panel item removed** (the panel component's removal): each hanging wire with no
  connected end is removed in the sub editor or dropped elsewhere; the hanging list is
  cleared; each connection's wires: a wire whose other end is free is removed (editor) /
  dropped (game); otherwise it is removed from this item only (stays on the other
  item, now hanging nowhere). Grids cleared, connections removed from the power changed
  set, recipient lists cleared, connections list emptied; the rewiring sound stops.
- A shallow removal (item swap) keeps everything.

### 7.9 Sections, length and extents

Rebuilt whenever nodes change: one section per consecutive pair (start, end, angle,
length); length = sum of section lengths; extents = min/max over nodes (zero without
nodes); drawable = active or sections exist.

### 7.10 Drawing additions (client)

The base drawing is `map-entity-prefabs.md` §4.8 "Wire". Additions:

- Not drawn when hidden, or when it has no sections and is not active; skipped when
  `Width × wire sprite height × camera zoom` < 1.
- Draw offset = sub draw position + sub hidden position, where an **active** wire without
  a sub uses its ends' sub (end 1 wins).
- Depth: 0 if the item is selected (editor); 0.02 in the editor's wiring mode; else the
  base depth (§map-entity-prefabs).
- Highlighted (hovered on a panel or in the editor): every section again at width ×2,
  depth + 0.00001, colour = light green in game, yellow in the editor. Selected (editor):
  same in red.
- Active wire held by the controlled character: if the character can interact and the
  current length < `MaxLength`: a 14-cell grid around the character (alpha 0.25, unless
  the sub editor already draws its grid), a section from the last node to the next node,
  a section from the next node to the item's draw position (at the item's depth), and a
  6 × 6 filled square in the wire colour at the next node. Otherwise a single section from
  the last node to the item. Hanging stubs are not drawn on an active wire.
- **Debug view** (§5.9 debug wiring on; alpha 0.2 in normal drawing): for a wire with both
  ends: voltage = the larger of, for each end, "that end is an output whose grid power
  > 0.01 and the other end's item consumes power on that connection (or is a power
  transfer item) → the grid voltage, else 0". If > 0: pulse speed 10 when voltage > 1.2
  else 5; pulse = (sin(speed t) + 1.5) / 2.5; voltage clamped to 1; highlight width scale
  lerp(1.5, 2.5, voltage); colour red × voltage × pulse; every section drawn at depth 0
  with that width. **Signal dots** while the last signal through the wire is < 1 s old:
  5 × 5 squares every 15 px along each section, moving at 100 px/s in the signal's
  direction (wires with odd item id offset by 7.5 px), alpha fading by 1 − distance from
  the camera's view centre / 500 and by the signal's age; colour: red for "0", light green
  for "1", other numbers on a gradient white → light blue → cornflower blue → blue → blue
  violet → violet by |value| / 200, other text light blue.
- Editor wiring mode: node squares (6 × 6 at depth 0.015 normally, 10 × 10 filled when the
  wire is selected, a 20 × 20 outline in yellow for the highlighted/selected node).

### 7.11 Flips

Flipping a wire (editor flip of a selection, or the whole sub) mirrors node x (or y)
around the wire item's sub-local position, or around the sub origin when flipping relative
to the sub. Wires inside an inventory ignore horizontal flips; in game only sub-relative
flips apply (the server ignores item-relative horizontal flips; the client applies them
only in the sub editor while the sub is not loading).

## 8. Effects on power grids and signals

Every end change marks both connections' recipients dirty (the far end's too) and, for
power connections, adds them to the power changed set; a junction-box-like item at
either end marks its pass-through cache entry dirty. Adding a wire to a connection also
does the immediate grid join, removing one does the immediate grid split, exactly as in
`power.md` §3.5 rows 1–2; adding also removes the wire from the panel's hanging list.
Grids are finalised by the next power maintenance (`power.md` §3.3–3.4); signal
recipients are recomputed lazily (`signals.md` §3.3). A wire removed while its connection
is sending is removed after the send (`signals.md` §4). Nothing else in the simulation
reacts to rewiring.

## 9. Sub editor differences

- No shock roll (§6.7 step 2); locks and `AllowRewiring` ignored on panels (§6.1, §5.5);
  any wire can be taken off a panel (§6.4); hidden-in-game wires are shown.
- Moving an item with a panel (editor move, not while its sub loads) moves the first or
  last node of each connected and hanging wire whose node lies inside the item's rect
  (tested after the move; first node preferred) — unless that wire is itself selected.
- Moving a selected wire moves all its nodes except an end node lying in (before or
  after the move) the rect of an unselected item at that end.
- Removing an item removes (instead of dropping) wires that would become free (§7.8).
- **Wiring mode** (editor tool, `UpdateEditing` each frame, client only):
  - With a wire held and the mouse on no UI: a primary click with nothing selected places
    a node (§7.5) and nothing else happens.
  - While dragging a node: inputs cleared, selection kept on the wire; on release the
    drag ends. While held: the node follows the mouse (sub-local), rounded to multiples of
    8 (toward zero: floor for positive, ceiling for negative values) unless Shift; a node
    is picked for dragging only after the mouse moved ≥ √128 ≈ 11.3 px from the
    highlighted node, or immediately with Shift.
  - With exactly one wire selected: Ctrl + primary click on a section (within 5 px; the
    mouse must be between the section's ends in each axis unless that axis' extent < 5)
    inserts a node there. Otherwise the node nearest the mouse within 10 px is
    highlighted; arrow-key nudges move it; holding primary starts the node drag; a
    secondary click removes it (inner nodes only); a double click on a free end node of a
    wire with one connected end **picks the end up**: the wire becomes active, that node is
    removed, (end 0 case) nodes reversed and the ends swapped so the connected end is end
    0, then the wire is put into the controlled character's left or right hand without
    clearing (§7.1), removed from all hanging lists, and the selection cleared.
  - Hover: over all wires, the nearest node within 10 px wins; a section within 5 px wins
    if its distance + 5 is smaller; the hovered wire is highlighted and a primary click
    selects it.
- Wire picker: the editor's wire list (also used by the circuit box, `circuit-box.md`
  §8.6) shows every item prefab with a name, not hidden in menus/editors, tagged `wire`;
  outside editors excluding tags `thalamus` and `alien`; ordered by "cannot be bought"
  last, then by the prefab's numeric identifier.

## 10. Loading, saving, cloning

- Save/load of `link`, `disconnectedwires`, `nodes`: `signals.md` §12, `submarine-format.md`
  §3.3.3. Links are resolved on map load; hanging wire ids too: a hanging wire that is
  **also** listed as hanging by another panel is disabled (body off), made inactive and
  its sections rebuilt; every resolved hanging wire is added to this panel's set and
  makes the panel active.
- **Item swap** (replacing an item by a variant, `upgrades` spec): connections are matched
  by index and display names looked up by index (§2.2).
- **Copy/paste and cloning** in the editor keep wire ends by the remapped ids (editor
  spec; hook).

## 11. Networking (hooks)

| Message | Direction | Content / trigger |
|---|---|---|
| Panel state | client → server | §6.6; sent after each local change; a client also triggers its rewiring sound when sending. |
| Panel state | server → client | user id + panel state (`signals.md` §14). Sent when the user changes, on every accepted or refused client change, when a wire is cleared, and on failure retries. While the client is still mid-round syncing it delays applying the event until syncing ends. |
| Apply remote state (client) | — | Set the user (0 = none; a user makes the panel active); clear all connections' wires, then per connection: disconnect wires not in the new list, connect new ones (wire's first free end, no node); rebuild the hanging set; any previously connected wire that is now connected nowhere, hanging nowhere and in no inventory is dropped; any previously hanging wire that is now free and not hanging is dropped. |
| Wire nodes | server → client | Chunks of ≤ 30 nodes: chunk index (ranged 0…9, = ceil(255/30)), node count (ranged 0…30), then x, y as 32-bit floats. Sent in as many chunks as needed (at least one) after node changes or connect events. Client: copies existing nodes, overwrites the chunk's range, truncates to the chunk's end; any invalid float clears all nodes; active iff exactly one end is set and the wire is equipped by its inventory owner. |
| Wire nodes | client → server | node count (byte) and, if > 0, the last node (2 floats). Server: ignore unless the client can access the wire; truncate to the count; append the last node if the count grew, else overwrite the last node; echo all chunks. |
| Shock | server → all | "apply status effects" item event with type `OnFailure`, this component, target character. |

Byte layouts are for the networking spec; byte-parity tests are required there.

## 12. Constants

| Name | Value | Where |
|---|---|---|
| Max connections per panel | 256 | §2.1 |
| Default max wires per connection | 5 | `signals.md` §3.1 |
| Wire `MaxLength` | 5000 px | §7.4 |
| Snap-off length | 1.5 × `MaxLength` | §7.4 |
| Pull-back force | 50 × mass, cap ½ max body velocity | §7.4 |
| Arm pose threshold / reach | 50 px / 150 px | §7.4 |
| Attach distance from character | 150 px | §7.4 |
| Min node distance | 7 px | §7.5 |
| Max nodes | 255 | §7.5 |
| Nodes per network chunk | 30 | §11 |
| Node edit delay | 0.1 s after use; 0.5 while an item is selected | §7.4–7.5 |
| Submarine grid / node grid | 16 px / 8 px | §7.6 |
| Panel: connector offset from frame edge | 80·s; first row 60·s | §5.2 |
| Panel: wire start inset | 5·s; first row 30·s | §5.2 |
| Panel: label gap | 25·s; background inflate 10·s × 3·s | §5.3 |
| Panel: connector sprite size | 35·s | §5.2 |
| Panel: wire width / hover extra | 12·s / 5·s | §5.4 |
| Panel: wire stops short of connector | 30·s | §5.4 |
| Panel: hover radii | connector 20·s (highlight, drop), wire end 20 px, line √36 = 6 px | §5.4 |
| Panel: held wire length | 150·s | §5.5 |
| Panel: hanging row | 100·s tall, spread 0.75 w, labels +20·s at 45° | §5.7 |
| Label overlap padding / height step | 15·s / 10 px | §5.1 |
| Rewire sound duration | 5 s | §5.10 |
| Hanging wire spark chance | 1/500 per frame | §5.10 |
| Debug wiring keep-alive (goggles) | 0.5 s | §5.9 |
| Shock: success threshold | u ∈ [0, 0.5) < degree | §6.7 |
| Shock-free voltage | < 0.1 | §6.7 |
| Failure retry resend | 1 s | §6.6 |
| Wire highlight colours | light green (game), yellow (editor), red (editor selected) | §7.10 |

## 13. Worked examples (Humpback, `Content/Submarines/Humpback.sub`)

Humpback has no free-standing buttons: its doors are `doorwbuttons` (buttons built into
the door) opened automatically by `motiondetector` items wired to them. The example uses
that real wiring; a player-placed `button` (one output `signal_out`) behaves the same.

**Data.** Door 662 (`doorwbuttons`, rect −708,136,24,208 → centre (−696, 32)); motion
detector 663 (rect −707,136,22,21 → centre (−696, 125.5)); `bluewire` 665 with nodes
(−696,128) (−696,120); detector 663 `state_out` has `link w=665 i=0`, door 662
`set_state` has `link w=665 i=1`. Door 1012 (centre (−264, 32)) is driven by detector 1013
through wire 1015.

### 13.1 Moving detector 663's wire from door 662 to door 1012 (single player)

1. The player equips a screwdriver, faces detector 663 and selects its panel (E). Frame
   (1920×1080, `s` = 1): 400 × 350 centred → (760, 365); one output → `state_out`
   connector at (1080, 425); wire 665 is drawn from (1155, 395) to 30 px short of the
   connector, label "<door 662's item name> (<display name of `set_state`>)" (localised)
   starting at x = 1165.
2. The player drags wire 665 and releases it in the empty panel area: the detector panel
   has no required skill → no shock; the wire's end 0 is removed from the detector;
   it is in no inventory → it hangs on the detector's panel (drawn at the bottom, x = 960,
   label below the frame at 45°), still connected to door 662's `set_state`. The detector's
   `state_out` has no recipients; door 662's `set_state` recipient is gone (signals and
   power marking §8). Sparks may appear at the detector (1/500 per frame).
3. The player closes the panel and opens door 662's panel: inputs `toggle` (840, 425) and
   `set_state` (840, 570) (interval int(290/2) = 145); outputs `state_out`,
   `condition_out`, `activate_out` at y 425, 521, 617 (interval int(290/3) = 96). Wire 665
   is on `set_state`, its far end free → it may be taken off (§6.4). Dragged out over the
   right-hand slot and released: the inventory puts it in the hand (equip → `DropOnConnect`
   true, wire cleared: nodes gone, removed from the detector's hanging list), then the
   panel release finds no end on the door → nothing more. Wire 665 is now a free held wire.
4. Back at detector 663's panel the held wire is drawn from (960, 715) up to (960, 565)
   with an empty label. Dragging it onto `state_out` (1080, 425): end 0 = `state_out`;
   node at the detector rounded to the 8-px grid = (−696, 128); the wire is active.
5. The player walks right and clicks once with the cursor at about (−480, 130): next node =
   (−480, 128) (rounded, ≤ 150 px from the character); 216 px from the last node → node
   added. Length while walking ≈ 216 + distance to the hand ≪ 5000.
6. At door 1012 the player opens its panel and drops the held wire on `set_state`
   (840, 570): end 1 = door 1012 `set_state`; node rule (§7.3): the first node (−696, 128)
   is closer to the detector than the last node (−480, 128) → append the door's rounded
   position (−264, 32). Both ends set and `DropOnConnect` → the wire leaves the hand,
   body disabled, inactive; clean nodes keeps all three (no straight-run middle node).
   Length = 216 + √(216² + 96²) ≈ 452.4 px.
7. Result: detector 663 now also drives door 1012; door 662 no longer opens automatically
   (its own buttons still work, `doors.md`). Saved: detector 663 `<output
   name="state_out"><link w="665" i="0"/></output>`; door 1012 `<input name="set_state">`
   with `<link w="665" i="1"/>` then `<link w="1015" i="1"/>` (sorted by wire id); door 662
   `set_state` empty; wire 665 `nodes="-696;128;-480;128;-264;32"`.

In multiplayer each panel change in steps 2, 3, 4 and 6 is sent as the full panel state
and applied by the server (§6.6) — with `LockAllDefaultWires` on, wire 665 (a default wire
with `NoAutoLock` false) is locked from round start and step 2 is impossible.

### 13.2 Shock on a junction box

An assistant (electrical 30) rewires a powered junction box (required electrical 55, grid
voltage ≥ 0.1): d = (30 − 55 + 100) / 200 = 0.375; each release rolls u ∈ [0, 0.5):
25 % failure → the vanilla `OnFailure` effect (hands: stun 4 with probability 0.5,
electric shock 60, burns 5, sound, sparks) and the wire stays where it was. With the
junction box unpowered (voltage < 0.1) or an engineer with skill ≥ 55, never.

## 14. Screenshot parity plan (connection panel, 1920×1080)

Setup: Humpback in single player, default settings (HUD scale 1, English), a character
with a screwdriver in the right hand, camera fixed; capture the full screen with the
cursor hidden unless the case is about hover. Compare against the original with a
per-pixel tolerance (font rasterisation differences reported separately).

| # | Case | Checks |
|---|---|---|
| P1 | Door 662 panel, idle | frame 400×350 at (760,365), front overlay, connector and label positions (§5.2–5.3), label colours (all signal: steel blue), wire 665 line/plug/screw, wire label outside the frame |
| P2 | Same, mouse on wire 665's line | wire highlight (width 17, light green), label colour, hand cursor, wire and both items outlined in the world behind |
| P3 | Same, dragging wire 665 inside the frame | wire drawn from (960, 705) to the mouse, plug at the mouse, wire missing from its connector, dragging cursor |
| P4 | Holding a new `wire` in hand, door 662 panel | held wire at bottom centre (960, 565–715), other wires at 50 % alpha |
| P5 | Hanging wire (after §13.1 step 2) on detector 663 | hanging row, 45° label under the frame |
| P6 | Junction box panel near the reactor (Humpback) | bigger frame from XML, red power labels, many wires, wire intervals |
| P7 | Circuit box outer panel (Humpback item 296) | 20 connectors, `displayorderoverride` −1 rows first, label overrides ("TERMINAL_IN" …) from the box, overlap growth |
| P8 | Locked panel (set `Locked` in the editor, then play) | no hover highlight on drag attempt, labels dim with the "locked" line |
| P9 | Electrician's goggles equipped, oscillator wired to a light | glow pulses, tooltip "received signal …" |
| P10 | 2560×1440 and HUD scale 0.75 variants of P1 | scaling of all §12 panel constants |

## 15. Test plan

Unit tests (hand-written fixtures, no install data):

- Connection display order with and without overrides; display-name lookup by name,
  alias, item-swap index, `~` variables, fallback, raw name.
- Effective panel lock (each source), "always allows rewiring" by sub type, effective wire
  lock including the `AllowRewiring = false` shortcut; lock-all-default-wires selection.
- Panel layout numbers (§5.2) for 0/1/2/3/20 connections, wire intervals with hidden
  wires, label overlap growth (with a fake font metric).
- Rewiring state machine (§6.2–6.5): drop on another connector of the same panel (nodes
  kept, no node added), on a full connector (max player wires), release elsewhere
  (hanging vs cleared), take-off condition, held wire connect (both ends, `DropOnConnect`),
  cross-sub held wire hidden.
- Shock roll: every exemption, degree formula, threshold edge (d = 0.5 never fails),
  failure applies `OnFailure` with user; RNG on the unsynced stream.
- Wire: try connect / connect errors, same-item no node, node placement end choice (all
  branches), outside-hull attach failure quirk, grid rounding (halves to odd multiples of 8, negatives),
  clean nodes (vertical/horizontal runs, zero differences), fix ends reversal, length limit
  force and 1.5× snap, use/secondary use limits (7 px, 255 nodes, delays), clear (hanging
  lists, ends, dirty marks), removal of panel items (editor vs game).
- Grid/recipient marking on every end change (with `power.md` fixtures).
- Server validation (§6.6) with fake clients: locked panel, inaccessible wire, failure
  path resends, removals/additions/hanging cleanup and karma/log hooks.
- Network node chunks: encode/decode round trip, invalid floats, client append/overwrite.

Parity (`crates/abyssal-parity`, `#[ignore]`, install needed):

- Load every vanilla sub: all links resolve; panel layouts for every vanilla prefab panel
  match the original's frame sizes after overlap growth (needs a font metric dump from the
  original, UNVERIFIED §16).
- §13.1 scripted on Humpback: final save XML equals the expected elements.
- Screenshot tests P1–P10 (§14).

## 16. UNVERIFIED (running game only)

1. §5.1 label overlap growth on the circuit box panel and the junction box at 1920×1080:
   record the original's final frame rectangles (debug draw of the GUI or a screenshot).
2. §6.4 net result of dragging a wire into a slot (fully disconnected, nodes cleared):
   do it in the original and inspect the wire in the sub editor afterwards.
3. §6.7 shock frequency: with an electrical-30 character, 200 releases on a powered
   junction box should give ≈ 25 % failures (console `setskill`).
4. §7.3 outside-hull attach quirk: connect a held wire to a detached item lying outside
   any sub (e.g. on the sea floor) and check the end stays unconnected while the panel
   shows it connected until reopened.
5. §3.2 quirk: multiplayer with rewiring disabled, try to rewire a wreck panel; expect the
   client to keep showing the change while other clients and the server do not see it.
6. §4 step 4 hand sawtooth: observe the arm while a panel is open (expected: practically
   still).

## 17. Decisions for the user

None. (Every point above is either settled from the reference and the install or is a
running-game check in §16.)

## 18. Ledger notes (to apply)

- `ledger/items.toml`:
  - `S/Items/Components/Signal/ConnectionPanel.cs` → keep `studying`; add "Wiring: panel
    state, locks, select/update, shock roll, removal. (spec: docs/specs/wiring.md §2–4,
    §6.7, §7.8)".
  - `C/Items/Components/Signal/ConnectionPanel.cs` → `studying`; add "Wiring: panel
    interface frame/overlap growth, highlight, sounds, remote state apply. (spec:
    docs/specs/wiring.md §5, §11)".
  - `V/Items/Components/Signal/ConnectionPanel.cs` → `studying`; add "Wiring: server
    validation of client panel state. (spec: docs/specs/wiring.md §6.6)".
  - `S/Items/Components/Signal/Connection.cs` → keep status; add "Wiring: display order,
    display name lookup and override. (spec: docs/specs/wiring.md §2.2)".
  - `C/Items/Components/Signal/Connection.cs` → `studying`; replace notes with "Wiring:
    panel drawing, drag/drop rules, labels, debug tooltips; flash is dead code. (spec:
    docs/specs/wiring.md §5–6)".
  - `S/Items/Components/Signal/Wire.cs` → keep `studying`; add "Wiring: ends, connect,
    node placement, length limit, clean/fix nodes, clear, flips. (spec:
    docs/specs/wiring.md §7)".
  - `C/Items/Components/Signal/Wire.cs` → `studying`; add "Wiring: active-wire preview,
    debug view, editor wiring mode, node network read. (spec: docs/specs/wiring.md §7.10,
    §9, §11)".
  - `V/Items/Components/Signal/Wire.cs` → `studying`, `source = "reference"`; notes
    "Wiring: node chunk events and client node edits. (spec: docs/specs/wiring.md §11)".
  - `S/Items/Components/ItemComponent.cs` → add "Wiring: degree of success formula used by
    the shock roll. (spec: docs/specs/wiring.md §6.7)".
- `ledger/map.toml` (or wherever these live): `S/Map/Outposts/OutpostGenerator.cs`,
  `S/GameSession/GameSession.cs` → add "Wiring: temporary panel locks / lock all default
  wires. (spec: docs/specs/wiring.md §3.1, §3.4)".
- `C/Screens/SubEditorScreen.cs` → add "Wiring: wire picker list, wiring mode node
  editing. (spec: docs/specs/wiring.md §9)".
- `C/Items/Components/StatusHUD.cs` → add "Wiring: debugwiring keep-alive. (spec:
  docs/specs/wiring.md §5.9)".

## Implementation status (Abyssal)

Implemented from this spec (2026-12-21):

- **Simulation** (`crates/abyssal-sim/src/sim/wiring/`): `WireState` (nodes, width,
  `MaxLength`, `HiddenInGame`, `NoAutoLock`, `UseSpriteDepth`, `DropOnConnect`, own lock,
  active, edit delay, next node) on wire items and `PanelState` (lock, user, hanging wires,
  required skills, display data of §2.2 incl. display order, display name tags, max
  player-connectable wires, circuit-box label overrides) on panel items. Wire ends stay in
  the `PowerNet`; every end change goes through its connect/disconnect (grid join/split and
  recipient marking of §8). Rules: try connect / connect at end (§7.2, drop on connect),
  node placement (§7.3), grid rounding, clean nodes, fix ends, remove from item (§7.6),
  clear (§7.7), effective panel and wire locks (§3.1, §3.3), rewiring allowed (§3.2, single
  player; no sub types yet), select (§3.6, §4), panel user validity per tick (§4 steps 2–3),
  the held wire a panel offers (§5.5), the shock roll with every exemption and `OnFailure`
  on the character (§6.7, unsynced stream), release on a connector / elsewhere (§6.2–6.3),
  take-off condition (§6.4), held-wire update: next node, length limit pull-back and
  1.5 × snap (§7.4), use / secondary use (§7.5), inventory hooks equip / unequip / drop
  (§7.1). Items created at runtime join the net (`register_created`, called by item
  creation). Save records: `Simulation::wiring_save` → `PanelSave::to_element` (links
  sorted by wire id with their end, `disconnectedwires`) and `WireSave::nodes_attr`.
  `disconnectedwires` is now read at load (`entities::Item::disconnected_wires`).
- **Interface** (`crates/abyssal-ui/src/hud/machines/connection_panel.rs`, client glue
  `crates/abyssal/src/view/machines_wiring.rs`): frame from `<GuiFrame>`, label overlap
  growth (§5.1, capped at 90 % of the screen instead of the HUD-area rule), connector layout
  (§5.2), labels with tinted 9-slice backgrounds and shadow (§5.3), wires with plug, label,
  lock line, hover (§5.4), the held wire (§5.5), dragging feedback (§5.6), hanging row
  (§5.7), front overlay. With a screwdriver the panel in use is the only interface (priority
  10). The interface model and actions follow the machine-interface pattern
  (`MachineAction::Rewire`).
- **Sounds** (§5.10): the `rewire` loop for 5 s after a change while the panel is open,
  `zap` with probability 1/500 per frame per hanging wire (`view/audio` `play_tag_at`,
  `rewire_loop`). The shock's own sound comes with its status effect.
- **World drawing** (§7.10, `crates/abyssal/src/view/items/wires.rs`): wires are drawn per
  frame from the simulation (the static scene leaves installed wires out); the held wire
  shows the section to the next node, the stretch to the holder and the 6 × 6 node marker.
- `turret-hud.md` §2 condition L uses the real panel user (`Simulation::hud_conditions`).

Deviations and gaps:

- Taking a wire off the panel (§6.4, §5.8) does not hand the wire to the inventory's drag:
  on release outside the frame the wire goes into the character's inventory automatically
  (or is dropped), then the panel's release runs — the net effect of §6.4 without the slot
  choice.
- Hanging-wire labels are drawn level (the draw list has no rotated text), not at 45°.
- Not done: debug wiring view and connector tooltips (§5.9), world highlight of the hovered
  wire's items (§5.6), the hand pose while the panel is open (§4 step 4), the arm pose of the
  length limit, attaching outside hulls (§7.3 step 1, §7.4 outside a hull: a node cannot be
  placed there), wires crossing submarines (§7.4), outposts' temporary locks, lock all
  default wires (§3.4), panel item removal (§7.8), sub editor (§9), networking (§11),
  the "always allows rewiring" submarine types (§3.2).
- §7.6 grid rounding (settled 2026-12-21 from the reference): halves go to odd multiples
  of 8 (4 → 8, 12 → 8, −4 → −8), as the formula says; the earlier "even multiples"
  wording was wrong and is fixed. The implementation already follows the formula; no code
  change needed.

Fixed (2026-12-21): in `play --sub` the panel closed one tick after opening. Cause: the
viewer's repair stand-in (`RepairConfig::start_on_select`, no repair interface yet) pressed
"Repair" for the junction box's `Repairable`, which the same Use key selects; the repair of
the intact item finished at once and deselected it. The stand-in now presses Repair only
when the button would be enabled (item not full, `repair.md` §9). Regression tests:
`screwdriver_opens_the_panel` (fixture with a `Repairable`) and the ignored
`humpback_junction_box_panel_opens`, both through the interaction input with the stand-in
on. The debug lines `connection panel of … opened` and `panel user check: …` stay at debug
level.

Ledger notes of §18: listed for the lead to apply (not applied here).

Tests: `crates/abyssal-sim/tests/wiring.rs` (rewiring updates the signal graph with the
§13.1 node rules and save links; equip clears; power grid follows rewiring; connector
limits; length limit and snap; locks; shock roll rate and exemptions), unit tests in
`sim/wiring/nodes.rs`, `save.rs`, `hud/machines/connection_panel.rs` (§13.1 layout numbers),
ignored `tests/wiring_install.rs` (every Humpback panel holds the `.sub`'s links, ends and
hanging wires).

**§5.9 / §7.10 debug wiring (2026-12-21):** on while the console `debugwiring` toggle is on
or for 0.5 s after an equipped status HUD with `debugwiring` (electrician's goggles,
`character-hud.md` §13.6). Every installed wire with both ends: powered wires as red
sections, width × lerp(1.5, 2.5, voltage), pulsing at 5 (10 above 1.2 V); signal dots every
15 px moving at 100 px/s for 1 s after the last signal, coloured by value; drawn in the world
at alpha 0.2 (depth 0) and in the light map at alpha 0.4 (`view/items/wires.rs`
`debug_parts`; the simulation records each wire's last signal, `SignalBus::wire_signals`, and
`Simulation::wire_debug` gives the voltage). Drawn with a flat white texture instead of the
wire sprite. Not done: connector glows and tooltips on panels (§5.9).

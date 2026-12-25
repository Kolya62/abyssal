# Circuit box (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the `CircuitBox` item
component: a wall-mounted item whose connection panel pins are bridged to signal
components stored **inside** it, wired together in a dedicated editor view. Covered: the
data model (pins, input/output nodes, components, internal wires, labels, ids), locks and
access, how signals flow through the box and what runs per tick, adding/removing/moving
components and their resource cost, internal wiring rules, labels and pin renaming, the
editor view (grid, camera, component menu, wire picker, selection, dragging, context
menu, keyboard, multiplayer cursors, drawing), saving to `.sub`/saves and loading,
cloning, and networking as hooks.

Related: `wiring.md` (connection panels, wire items, locks, wire picker list),
`signals.md` §5–§7 and §10 (sending, wire walk, delivery, the bridge interface this spec
completes), `signal-components.md` (behaviour of the components inside),
`inventory.md` (§2.2 stack order, §4.5 inventory-changed hook, §10.2 spawning into
inventories, §14.2 character inventories), `item-containers.md` (the two containers),
`interaction.md` (§6.3 select rule, §14 interfaces), `machine-interfaces.md` (outer frame,
in progress), `ui-style.md` (GUI scale, colours, fonts), `random.md` (cursor colour),
`submarine-format.md` (§3.3.2 component elements, §4 ids), `game-loop.md` (§3.3 item
update order).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source. Terms introduced here (pin, node, component node, external wire, internal wire)
are ours where they differ from the original's.

Path abbreviations as in `wiring.md` (`S/`, `C/`, `V/`, `L/`).

## Sources

- `S/Items/Components/Signal/CircuitBox.cs`, `C/Items/Components/Signal/CircuitBox.cs`,
  `V/Items/Components/Signal/CircuitBox.cs`
- `S/CircuitBox/*.cs` (component node, connections, cursor, input/output node, label
  node, net structs, node, selectable, sizes, wire, identifiable, item slot index pair)
- `C/CircuitBox/*.cs` (UI, component node, connections, input/output node, label, label
  node, mouse drag snapshot, node, wire, wire renderer), `V/CircuitBox/CircuitBoxConnection.cs`
- `S/Items/Components/Signal/Connection.cs` (circuit-box links in the walk)
- `S/Utils/ToolBox.cs` (square line between points), `L/Utils/MathUtils.cs` (Bézier)
- `S/Characters/Character.cs` (server initialisation of boxes from character inventories),
  `S/Items/Item.cs` (cloning), `S/GameSession/GameSession.cs` (lock all default wires),
  `C/Screens/SubEditorScreen.cs` (wire picker, grid and out-of-bounds drawing)
- `S/Utils/NetStructs/NetLimitedString.cs`, `S/Serialization/XMLExtensions.cs` (formats)
- Install data: `Content/Items/Electricity/signalitems.xml` (`circuitbox`, the 35 items
  tagged `circuitboxcomponent`, `fpgacircuit`, wires), `Content/UI/style.xml` (styles
  `ItemUI`, `CircuitBoxFrame`, `CircuitBoxTop`, `CircuitIndicatorIcon`,
  `UIToggleButtonVertical`, `GUIButtonSettings`), `Content/Texts/*` (tags
  `circuitboxnode.<identifier>`, `circuitbox*`), `Content/Submarines/Humpback.sub`
  (item 296).

---

## 1. The vanilla item

`circuitbox` (signalitems.xml), components in this order:

1. `Holdable` (attachable, detach with wrench, picking time 5 s, `AllowInGameSpriteDepthEditing`).
2. `ConnectionPanel`: frame `relativesize 0.4,0.62 minsize 400,350 maxsize 960,840`;
   screwdriver; inputs `signal_in1…8`, outputs `signal_out1…8`, then (added later)
   `signal_in0` and `signal_out0` with `displayorderoverride="-1"` and `signal_in9`,
   `signal_out9`. Panel order (= save/load index order) therefore ends with the four new
   pins; display order puts 0 first and 9 last.
3. `ItemContainer` #1 — **component container**: capacity 64, max stack 1, only items
   tagged `circuitboxcomponent`, not selectable, no drag and drop, inventory not drawn,
   quick use does not move items inside.
4. `ItemContainer` #2 — **wire container**: capacity 10, max stack 32, only items tagged
   `wire`, same flags.
5. `CircuitBox`: `selectkey Select`, `canbeselected`, `msg ItemMsgInteractSelect`,
   `allowuioverlap`; `<RequiredItem items="idcard" type="Picked"
   msg="itemmsgunauthorizedaccess" ignoreineditor="true"/>` (an ID card anywhere in the
   inventory; an `<Upgrade gameversion="1.6.0.0">` adds the same to older saves);
   `<GuiFrame relativesize="0.7,0.8" style="ItemUI" anchor="Center"/>`; sprites
   `<WireSprite>` (`wire.png` 0,0,16,12), `<ConnectionSprite>`, `<WireConnectorSprite>`,
   `<ConnectionScrewSprite>` (UIAtlasDevices; same rects as the panel styles).

Item flags: `grabwhenselected` (hands animate while open), `disablecommandmenuwhenselected`.
Fabricate: plastic 2, copper 4, tin 4, electrical 35 (a cheaper recipe with a recipe
unlock). Deconstruct: plastic, copper, tin.

Component items (35, tag `circuitboxcomponent`): abs, acos, adder, and, asin, atan, ceil,
color, concat, cos, delay, demultiplexer, divide, equals, factorial, floor, greater,
memory, modulo, multiplexer, multiply, not, or, `oscillator`, pow, regex, relay, round,
signal check, sin, square root, subtract, tan, wifi, xor components. Each has a
`signalcomponentcolor` (the node colour; default white) and a text tag
`circuitboxnode.<identifier>` (the node title).

Requirements for a modded item to be a circuit box: at least one `ItemContainer`
(otherwise a content error; the box then cannot hold anything); the `ConnectionPanel`
must come **before** `CircuitBox` in the item (the pins are taken from the panel when the
box component is created; derived: a box without a panel at that point has no pins). The
first container is the component container; the second the wire container, falling back
to the first when missing.

The box component is always active (cannot be deactivated). Its contents are not
transferred when items move between subs (sub switch), and are never sold from the
container (store spec hooks).

## 2. Data model

### 2.1 Pins

The box creates one **pin** per connection of its panel, in display order: an **input
pin** per input connection, an **output pin** per output connection. Inside the box the
roles flip: an input pin is a *source* (it is classed as an "output" for wiring rules, a
component input may be wired from it); an output pin is a *sink* (classed "input").

- Input pin: a list **feeds** (pins/component connections it delivers to).
- Output pin: on receiving a signal, the box item sends it through the pin's outer
  connection (§4).
- Every pin and component connection: a list **fed from** (bookkeeping for drawing and
  removal).
- Every connection of the game (`signals.md` §3) carries a list of **box links**: pins to
  hand a signal to after its wire walk (`signals.md` §6 step 3).

### 2.2 Input/output nodes

Two fixed nodes: the **input node** (all input pins, start position (−512, 0)) and the
**output node** (all output pins, start (512, 0)). Each keeps a map **pin name → label
override** (§7.2). Nodes have no id; they are addressed by type (input/output).

### 2.3 Component nodes

One per signal component placed in the box:

| Field | Meaning |
|---|---|
| id | box-internal u16 (not an entity id) |
| item | the backing item, stored in the component container |
| position | world position in the box's plane (y up), clamped to ±4096 per axis |
| used resource | the item prefab consumed to place it (§5.1); refunded on removal |
| connectors | one per connection of the item's panel (panel order for data, display order for layout) |

The backing item must have a connection panel (content error otherwise).

### 2.4 Wires

| Field | Meaning |
|---|---|
| id | box-internal u16 |
| from | the source side: a component output connection or an input pin |
| to | the sink side: a component input connection or an output pin |
| backing wire | a real wire item in the wire container — only for component-to-component wires |
| prefab | the wire item prefab chosen when it was made (colour = its sprite colour) |

**External** wires touch a pin (no backing item, no cost). **Internal** wires join two
component connections and are real `Wire` items connected at both ends (`wiring.md`
§7.2), with `DropOnConnect` false, stored in the wire container; signals use them like any
wire.

### 2.5 Labels (text notes)

| Field | Default | Meaning |
|---|---|---|
| id | — | box-internal u16 |
| colour | the style's blue | background colour |
| position, size | cursor, 256 × 256 | world rect centre and size; min 128 × 8 |
| header | `label` | ≤ 255 characters (longer is truncated); may be a text tag |
| body | empty | ≤ 255 characters; may be a text tag |

### 2.6 Ids

Components, wires and labels each have their own id space. A new id is the **smallest**
u16 not used in that space, searched from 0 to 65533; none free → 65535 = "no id" (adding
fails with an error). Ids are never remapped on load or paste (they are internal).

### 2.7 Selection state

Every component node, input/output node, label and wire carries *selected* and *selected
by* (a character id). Selection is per character: a thing selected by someone else cannot
be selected or picked under the cursor by another player (client-side filter only).

### 2.8 Sizes (world units of the box plane)

| Name | Value |
|---|---|
| connector square | 32 |
| wire anchor offset beyond the connector | 24 |
| node header height | 48 |
| node padding | 64 |
| wire width | 10 |
| wire knob length | 16 |
| header / body text padding | 8 / 8 |
| playable area | 8192 (positions clamped to ±4096) |

## 3. Locks and access

- `Locked` (saved, editable in the editor): the box can be viewed but not changed.
- **Temporarily locked** (not saved): set at round start when the server setting "lock all
  default wires" is on, for boxes of the main sub(s) and their docked subs
  (`wiring.md` §3.4).
- *Locked* = either. While locked: the component menu and the wire picker are hidden,
  dragging/wiring/resizing does not start, add/remove/move/wire/label actions are refused
  on the client, context menu entries are disabled, the component editing panel is
  read-only, and the "locked" banner is drawn (§8.8). Selection still works.
- **Open** (select): refused while the item's holdable exists and is **not attached**
  (a carried box cannot be opened); otherwise generic selection with the required items
  (an ID card in the inventory; ignored in editors).
- The server accepts a changing request only if the box is not locked, the client may
  access the item, and the client's character has the required items ("can access and
  unlocked"). **Moving** only checks access (not the lock, not the ID card) — reproduce.
  Selection requests only check access.
- The box's own connection panel is a normal panel (`wiring.md`): its lock is separate.

## 4. Signals through the box

### 4.1 Links created by wires

| Wire (from → to) | Links set up |
|---|---|
| input pin → component input | the input pin feeds the component connection; the component connection gets the input pin as a box link and records it as "fed from" |
| component output → output pin | the component connection gets the output pin as a box link; the output pin records "fed from" |
| input pin → output pin (pass-through) | the input pin feeds the output pin; the box's outer **input** connection gets the output pin as a box link; the output pin records "fed from" |
| component output → component input | an internal wire item joins the two connections (both ends set, `wiring.md` §8 marking); no box links |

Links are created when the wire is made and re-ensured (without duplicates) when a wire is
loaded or constructed. Duplicate external wires between the same two endpoints are
allowed and create duplicate list entries (the signal is then delivered twice).

### 4.2 Delivery

- A signal arriving at the box item's outer **input** connection reaches the box component
  (all components of the box item get it, `signals.md` §7; only the box reacts): the
  **first** input pin whose connection is that connection handles it: for each fed entry
  in list order: an output pin → the box item **sends** the signal through that pin's
  outer connection (`signals.md` §5.2: step count + 1, guards, sender effects); a
  component connection → **delivered directly** into it (`signals.md` §7: last received,
  every component of that item, connection effects) — no step increment, no recipient
  trail.
- A component inside **sends** normally (`signals.md` §5–6): its connection's internal
  wires are walked first, then its box links: an output pin → the box item sends through
  the pin's outer connection (as above). (An input pin can only be a box link of a
  component *input* connection; it is reached only if the component sends on that input,
  which vanilla components do not; it would then re-deliver to everything the pin feeds —
  reproduce, no extra guard.)
- The box's outer output connections are sent through like any connection: their outer
  wires, then (none) box links.

### 4.3 Per tick

- The box component's update does nothing but finish **delayed loading** (§9.2) and, on a
  client whose box was initialised by the server, re-ensure every wire's links once.
- The backing items are ordinary items in the item list: they update in the normal item
  update order (`game-loop.md` §3.3) although contained — an oscillator, delay or memory
  inside a box behaves exactly as outside. Nothing in the box needs power.
- Inventory changes of the box's containers call the box's "view changed" hook
  (`inventory.md` §4.5) — client: refresh the editor view (§8).

### 4.4 Effect on signal numbers

A component input fed from an input pin sees the incoming signal with the **same** step
count as at the box's outer input; a pin-to-pin pass-through or a component output leaving
through an output pin adds one step at the box's send. Wifi components placed by a user
get the user's team (§5.1).

## 5. Components

### 5.1 Adding

The player picks a tile in the component menu (§8.4), which becomes the **held component**
(its sprite follows the mouse); the next primary click in the circuit area adds it at the
cursor's world position (then the held component is cleared whatever happened).

Resource rule (in game; not in editors): the player must have an **applicable resource**:
search the character's inventory recursively, only into containers whose inventory is
drawn (e.g. a toolbelt, not a closed crate), list ordered with `fpgacircuit` items **last**
(stable); the first item that is the same prefab as the chosen component, or an
`fpgacircuit`, is the resource. In editors the used resource is recorded as
`fpgacircuit` and nothing is consumed.

Rules, in this order:

1. Locked → refused.
2. The component container is full (stacks considered) → refused silently.
3. No applicable resource (in game) → refused silently.
4. Single player: the resource item is removed (entity spawner remove queue) — *before*
   the container capacity check of step 6 (derived quirk: if step 6 fails the resource is
   lost; unreachable from the UI).
5. A free component id (§2.6); none → error.
6. The container cannot take one item of that prefab (its containable rule:
   `circuitboxcomponent` tag) → error.
7. Spawn the prefab into the component container: in game through the entity spawner
   (next spawner flush; when the container cannot take it after all, `inventory.md`
   §10.2 applies), in editors immediately. When spawned: every wifi component of the new
   item gets the adding character's team; a component node is created (id, item, position,
   resource) and the view refreshed.
8. Server: log "added a … into a circuit box", remove the resource, event to all clients
   (backing item id, resource prefab, component id, position).

### 5.2 Removing

Selected component nodes are removed by the Delete key / Ctrl+D or the context menu
(§8.6). Locked → refused. In game the **used resource** of each removed component is
refunded: spawned into the remover's inventory (entity spawner, `inventory.md` §10.2) or,
without a character inventory, at the box's position in its sub. Then for each removed
node: remove it, remove its backing item (spawner queue in game, immediately in editors),
and remove every wire touching any of its connectors (§6.3). Server: log, event to all.
Editors: no refund.

### 5.3 Moving

Dragging selected nodes (component, input/output, label nodes) by the drag amount
(§8.5). Locked → refused (client). Each moved node's position += amount (clamped).
Multiplayer: the client sends the ids, node types and amount; the server applies and
echoes to all — the mover sees the final position only on the echo (the drag preview
covers the gap).

### 5.4 Properties of a component

While exactly one of the user's selected component nodes is found (the first in component
order), the **editing panel** shows that item's in-game-editable properties (every
component except `Holdable`; components not allowing in-game editing are skipped outside
editors; components with no in-game editable or currently editable conditional properties
are skipped). Read-only when locked; hidden when there are no fields. Edits use the
generic property editor and its network sync (in-game editing spec; hook).

## 6. Internal wiring

### 6.1 Making a wire

The player presses on a connector (pin or component connector), drags beyond the drag
threshold (§8.5) and releases on another connector. Rules (both client and server):

1. Locked → refused.
2. The two ends must be of opposite role (a source and a sink, §2.1) and different.
3. Two connectors of the **same** component → refused.
4. If either end is a component connector without a free wire slot (max wires,
   `signals.md` §3.1): allowed only if the other end is a pin. (External wires ignore the
   wire limit; component-to-component wires need a slot on both sides.)
5. Order: from = the source end, to = the sink end; id = smallest free wire id.
6. If either end is a pin: create an **external** wire (§4.1 links), no item.
7. Else: spawn one item of the **selected wire prefab** into the wire container (spawner in
   game, immediately in editors; no resource is consumed); when spawned, create the wire:
   the item gets `DropOnConnect` false and is connected end 0 = from, end 1 = to (no
   nodes, no event).
8. Server: event to all (start, end, wire prefab, wire id, backing item id if any), log.
   A rejection is reported to the client as an error message.

The **selected wire prefab** is one global per client (default `redwire`), set by
clicking an entry of the wire picker (§8.6). Multiplayer requests carry it (a client can
choose any prefab id; the server only checks it exists).

### 6.2 Selecting wires

A wire under the cursor (§8.5) is selected on primary click when no drag happened and no
node was selected by that click; Shift adds instead of replacing. A click elsewhere with
the user's wires selected clears them (Shift keeps them).

### 6.3 Removing wires

For each removed wire: the from-side connection loses the to-side from its box links
(and every output pin's outer connection loses the from-side, a no-op in practice); the
to-side loses the from-side likewise; the input pin's feed list and both "fed from" lists
are updated; the backing wire item (if any) is removed — through the spawner in game,
immediately (after disconnecting both connections) in editors, never by a multiplayer
client; the wire is dropped from the list; the view refreshes. A backing wire item removed
by other means (e.g. deleted) also removes its box wire.

## 7. Labels and pin names

### 7.1 Text labels

- **Add** (context menu, §8.6): at the cursor, style blue, header `label`, empty body,
  size 256 × 256, smallest free label id. Server: event to all (id, position, size, colour,
  header, body).
- **Edit** (double click on a label with no wire under the cursor, or context menu):
  a modal prompt over the circuit area (closes the component menu): colour R/G/B number
  inputs 0–255 (alpha unchanged), a header box and a multi-line body box (Enter inserts a
  new line) with a character counter `n/255`; text that is an existing text tag is shown
  in orange with a tooltip of its translation; Confirm sends header, body, colour;
  Cancel closes. Server: event to all.
- **Resize**: drag a label's bottom, left or right border (32 units wide, combinations
  allowed): see §8.5; size clamped to ≥ 128 × 8 by the server (and the client preview).
- **Remove**: Delete key / Ctrl+D on selected labels or the context menu.
- Display: header and body are looked up as text tags (fallback: the raw text); the
  header is truncated to the label width minus padding (large font); the body wraps and
  is cut to the label height (regular font).

### 7.2 Pin label overrides

The context menu "rename connections" on an input/output node opens a prompt listing each
pin: its display name and a text box (placeholder = the connection's default display
name, max 32 characters) prefilled with the current override. On Confirm, entries equal
to the current override are dropped, empty entries without a current override are
dropped; the rest is sent. Applying a set of overrides: if any value is longer than 32
characters the whole set is rejected (error); a blank value removes that pin's override,
others replace it. The node's size and layout are recomputed. Client side, each override
(looked up as a text tag, fallback the raw text) becomes the pin's label **and the outer
connection's display name override** (`wiring.md` §2.2) — the box's connection panel then
shows the new names. Server: no lock check on the client side, but the server requires
"can access and unlocked"; event to all.

## 8. The editor view (client)

### 8.1 Frame, areas and camera

- Outer frame: the component's `<GuiFrame>` (vanilla 0.7 × 0.8 of the screen, style
  `ItemUI`, centred; at 1920×1080: 1344 × 864 at (288, 108)); overlap rules per
  `machine-interfaces.md` (`allowuioverlap`). Rebuilt on resolution change.
- **Circuit area**: a child at 0.97 × 0.95 of the frame, centred. Everything in §8.2–8.3 is
  drawn clipped to it with the box camera; the HUD layer (§8.8) on top, also clipped.
- **Camera**: one per box per client session (kept between openings), zoom 0.25–2,
  starting at zoom 1 centred on (0, 0). Generic free-camera movement and wheel zoom are
  enabled only while the mouse is on the circuit area (camera spec hook); there, the
  character's controls are disabled. Middle button held, or Alt + primary held, pans by
  mouse speed / zoom (x inverted). The movement keys (left, right, up, down bindings) pan too,
  unless a text box has the focus: the speed follows the keys with factor 10 × dt and is
  1200 px/s / zoom, × 2 with left Shift, × 0.5 with left Control. A target position (from §8.7) is approached and
  cleared when reached (within 0.01). The camera position is clamped to ±4096.

### 8.2 Background

1. Areas outside the ±4096 square tinted with the style red at 33 % (sub editor's
   out-of-bounds drawing).
2. A grid with 128-unit cells, drawn at every zoom (sub editor grid drawing).

### 8.3 Contents, in drawing order

1. **Labels**: selection highlight (if selected), then the node (§8.3.1) in the label's
   colour (full alpha), header text, body text.
2. **Wires** (§8.3.2), selection outline in the selector's colour.
3. **Component nodes**: selection highlight, then the node in the prefab's
   `signalcomponentcolor` × 0.8.
4. **Input/output nodes**: selection highlight, then the node in the style green (input) or
   red (output) × 0.8. They have no header text.
5. While dragging nodes: each moved node again at (position + drag amount) in its colour
   × 0.5 (component colour, label colour, green/red).
6. While resizing: a yellow outline of the would-be rectangle (height ≥ 8 + 48, width
   ≥ 128).
7. While making a wire: the dragged wire (§8.3.2) in yellow.

Line width for outlines = 1 / zoom.

#### 8.3.1 Nodes

- **Size**: width = longest input-side connector length + 64 + longest output-side
  connector length; height = 64 + 32 × max(input-side count, output-side count); the node
  rectangle is the size plus a 48-unit **header** on top. Connector length = 32 +
  int(8·s) + label text width (sub-heading font) — a client-only, font-dependent size,
  recomputed when the view is created. Labels use their own size (§2.5).
- **Background**: the first sprite of style `CircuitBoxFrame` over the body and of
  `CircuitBoxTop` over the header (header rectangle overlaps the body by 1 unit), tinted.
- **Component header**: the prefab's inventory icon (or sprite) scaled to the header height
  / its smaller dimension, at the header's top-left, then the title text (tag
  `circuitboxnode.<identifier>`, fallback "[FALLBACK] " + item name) in the large font, 8
  after the icon, vertically centred, normal text colour.
- **Selection highlight**: the node rectangle inflated by int(8·s) filled with the
  selection colour × 0.8. Selection colour: style yellow for my own selection; otherwise
  the selecting character's cursor colour (§8.9), yellow if unknown.
- **Connectors**: laid out per side in display order: side = right for sources (component
  outputs, input pins), left for sinks. With n connectors on a side, connector k
  (0-based) has its centre at x = node x ± (node width / 2 − 32), y (downward) = node y +
  32 k − 16 n + 16 (relative to the node centre, y measured downwards from the centre in
  draw space). Each: label text (sub-heading font, normal colour) on the inner side, 8·s
  from the square; the knob sprite scaled to 32 tall, white × 0.8 (a blue square with
  border if the sprite is missing); a yellow glow (scale 40/size, ×1.2 when screwed) at
  the connector while the mouse is on it; when **screwed** (pin: feeds or is fed;
  component connector: has wires, box links or "fed from"): the screw sprite (32 tall)
  and the plug sprite (64 tall, rotated −90° for sources, +90° for sinks, white). With
  debug wiring on (`wiring.md` §5.9) the connection's debug glow (scale 1.1 screwed, else
  0.9) and its tooltip at the connector's right-bottom corner.

#### 8.3.2 Wire shape

A wire runs from the from-side **anchor** (24 beyond the right edge of the source
connector, at its centre height) to the to-side anchor (24 beyond the left edge of the
sink connector); the dragged wire runs between the pressed connector's centre and the
cursor (swapped when the pressed connector is a sink). Shape ("square line", knob 16):

1. Points p0 = p1 = p2 = start, p3 = p4 = p5 = end.
2. p2.x = start.x + (end.x − start.x)/2, at least start.x + 16; p3.x = p2.x.
3. If p2.x ≤ start.x + 16 (target behind): *backwards*; p1.x += 16; p2.y += (p4.y −
   p1.y)/2.
4. If p3.x ≥ end.x − 16: *backwards*; p4.x −= 16; p3.x = p4.x; p3.y = p2.y.
5. Centre c = (p2 + p3)/2. Two quadratic Bézier curves: (p1, control p2, c) and (c,
   control p3, p4), each sampled at 10 points (t = i/9) and drawn as 9 quads of width 10
   joined at shared corners; the very first quad's start edge and the very last quad's end
   edge are squared to the main axis of their segment. Texture: the box's wire sprite
   texture, whole-texture UVs, coloured.
6. Backwards wires also get straight pieces p0→p1 and p4→p5 (width 10, extended by 5 into
   the curve) and 15 × 15 filled squares at p1 and p4.

Hit test: the two quad strips as polygons. Selected wires: polygon outlines (thickness 5)
in the selection colour under the wire. Colour: the wire prefab's sprite colour; the
dragged wire uses the selected wire prefab's colour (red on its first frame).

### 8.4 Component menu

- A panel anchored to the bottom of the circuit area, full width, 40 % height, sliding:
  open state moves towards 1 (open and not locked) or 0 at 5 per second; screen offset y
  = lerp(panel height − 10, 0, state). Toggle button (style `UIToggleButtonVertical`, 300 ×
  30 px, not scaled, min height 15) centred above the panel; its arrow child flips
  vertically when closed; disabled while locked; starts open.
- Layout (vertical, spacing 2 %): a header row (20 %): three columns of 33 %: empty;
  the hard-coded text "Filter" (15 %) and a search box with a clear button (85 %);
  an inventory indicator (icon style `CircuitIndicatorIcon` + text "used/capacity" of the
  component container, sub-heading font). Then a horizontal line (50 % × 1 %), then the
  **list** (95 % × 65 %, grid layout).
- Tiles: one per item prefab tagged `circuitboxcomponent`, ordered by display name;
  each 10 % of the list width, square (min height 50), style `GUITextBox`; inside (80 %
  padding, vertical): the inventory icon (or sprite) in its colour (dark grey × 0.8 when
  disabled), scale ≤ 1.5 to fit 80 % of the height; the name in the small font,
  truncated to the tile width.
- Refresh (on view changes and filter edits): indicator text; each tile **enabled** iff
  the container is not full and (in editors, or an applicable resource exists, §5.1);
  tooltip = the prefab description when enabled, else tag
  `CircuitBoxUIComponentNotAvailable` with `[item]`; visible iff the filter is blank or the
  name contains it (case-insensitive). Selecting a tile sets the held component.

### 8.5 Mouse handling (each update while the mouse is on the circuit area)

Snapshot on primary **press** (only when no component is held; else the snapshot is
cleared): the nodes under the cursor (excluding things selected by others), the
connector under the cursor (first match in order: input pins, output pins, then node
connectors in node order), the wire under the cursor, the resize border of the topmost
resizable node under the cursor (bottom/left/right bands of 32), my selected nodes, and
the **move set** (all my selected nodes if the pressed nodes include one of them, else
just the topmost pressed node). Topmost = last in the order labels → components →
input/output nodes.

While primary is held: once the cursor is more than **16 units** (world, not scaled by
zoom) from the press point, the gesture becomes *wiring* (press was on a connector),
else *resizing* (press on a border), else *dragging* (press on nodes); nothing starts
while locked.

On primary **click** (release):

1. Resizing → resize the node by the drag amount (§7.1).
2. A held component → add it (§5.1). Otherwise: dragging and released → move the move
   set (§5.3); else if not wiring → select the topmost node under the cursor (a label is
   ignored when a wire was under the cursor; none → empty selection), replacing my node
   selection unless Shift.
3. Wiring and a connector under the cursor now → make a wire (§6.1).
4. Wire selection (§6.2).
5. Held component cleared; gesture state reset.

Rectangle selection: when the press snapshot found no nodes and no connector, a primary
press (without Alt) starts a rectangle at the cursor; on release, if both sides are
≥ 12 / zoom, every node whose rectangle intersects it is selected (replace unless Shift).
It is drawn in the style blue.

Double click with no wire under the cursor on a label → edit prompt.
Secondary click → context menu (§8.6).
Delete key, or Ctrl + D, while no text box has keyboard focus → remove my selected
components, wires and labels.

### 8.6 Context menu, settings, wire picker

- **Context menu** at the mouse: "add label" (enabled unless locked), "edit label"
  (a label under the cursor), "rename connections" (an input/output node under the
  cursor), "delete" (a wire under the cursor, or a component/label node; acts on my whole
  selection of that kind if the clicked thing is selected, else on it alone). Header: the
  component's item name in its node colour, or the wire prefab's name in the wire colour;
  none otherwise. Text tags `circuitboxaddlabel`, `circuitboxeditlabel`,
  `circuitboxrenameconnections`, `delete`.
- **Settings button** (style `GUIButtonSettings`) at the frame's top-left, size =
  int(0.4 × item frame margin height), offset a quarter of that: a menu "reset view"
  (camera target (1, 1), i.e. the origin), "find" → "focus input", "focus output", "focus
  circuits" (the component nearest the camera; disabled with no components), each with a
  description tooltip (tags `circuitboxsetting.*`, `circuitboxsettingdescription.*`).
- **Wire picker**: the editor's wire list (`wiring.md` §9; in game without `thalamus`/
  `alien` wires), placed to the left of the box frame with a gap of int(8·s), top aligned
  (1920×1080: 120 × 378 at (160, 108)); hidden while locked; selecting sets the selected
  wire prefab.

### 8.7 Component editing panel

A frame at the circuit area's top-right, 40 % × 30 %, with a list (80 % padding): the
item's name in the large font, white on black, then per editable component a horizontal
line and a property editor. Recreated when another component becomes the shown one;
removed when none of my components is selected.

Which components and properties (applied 2026-12-21 from `sub-editor/03-properties.md`
§10): the item's components in order, skipping holdable components, and — outside an
editor screen — components that do not allow in-game editing; a component is listed
only if it has an in-game-editable property or a conditionally editable property whose
condition is currently true. Each list is built with the **editor** property set when
the current screen is an editor and the in-game set otherwise, shows no component title,
dims default values, and is **read-only while the box is locked**; component-specific
panel additions run after each list. If the lists have no field at all the frame is
hidden. In the sub editor, commits record undo entries for the internal components.

### 8.8 HUD layer

- Other players' cursors (multiplayer, §8.9): the default cursor sprite tinted with their
  colour at scale s/1.5, their name at +(20, 40) × s/1.5 in the small font with a black
  background (padding int(4·s)); their selection rectangle; the sprite of the component
  they hold.
- My selection rectangle; the held component's sprite at the mouse; while wiring, the
  selected wire prefab's sprite at the mouse scaled by zoom.
- Connector tooltips (debug wiring).
- Locked: text tag `CircuitBoxLocked` (falls back to `ConnectionLocked` in the same
  language) in the large font, red with a black outline/background of 8, centred at 5 %
  from the top of the circuit area.

### 8.9 Multiplayer cursors

While a client has the box open: every frame for the first second it records the cursor
world position at index floor(timer × 9); at 1 s it records index 9 and sends (unreliable)
the 10 positions, the selection-rectangle start if one existed during the second, and the
held component's identifier if any, then restarts. The server relays it (only with exactly
10 positions) to every other client that has this box selected, adding the sender's
character id. A receiver keeps one cursor per character: colour = hue from the
character's name (`random.md`, "circuit box cursor colour"), full saturation and value;
active for 5 s after the last update; its draw position walks through the 10 positions at
10 per second (linear between consecutive ones), then stays at the last.

### 8.10 Closing

Deselecting the box (any reason) clears that character's selections (single player
directly; server: clears and broadcasts the selection state) and resets the cursor timer.

## 9. Saving and loading

### 9.1 Format

The box component element (`<CircuitBox>`, after its saved attributes such as `Locked`)
contains, in this order:

```text
<InputNode pos="x,y"> <ConnectionLabelOverride name="pin" value="text"/>… </InputNode>
<OutputNode pos="x,y"> … </OutputNode>
<Component id="n" position="x,y" backingitemid="slot,stackindex" usedresource="prefab"/>…
<Wire id="n" backingitemid="slot,stackindex | empty" prefab="wireprefab">
  <From name="connection" target="component id | empty"/>
  <To name="connection" target="component id | empty"/>
</Wire>…
<Label id="n" color="#RRGGBB[AA]" position="x,y" size="w,h" header="…" body="…"/>…
```

- Floats: invariant culture, shortest round-trip ("G"); integers plain. Colour: hex, alpha
  only when < 255.
- `backingitemid` = (slot index, index inside that slot's stack, `inventory.md` §2.2) of
  the backing item in the component / wire container. Saving a backing item that is not in
  an inventory is an error in the original (exception; §12 decision).
- `From`/`To`: a pin is named by its connection name with empty `target`; a component
  connector by connection name and the component id.
- The containers save their contents as usual (`item-containers.md`); the components' and
  wires' own items save their panels (internal wires appear as `link` elements on the
  component items, `signals.md` §12.1).

### 9.2 Loading

The element is kept and parsed only when the map has loaded (or at the box's first update,
whichever comes first), because the backing items load after the box:

1. Child elements in order (names case-insensitive): `component` → find the item at
   (slot, stack index) in the component container and the used-resource prefab; either
   missing → error, skip. `wire` → the prefab must exist (else error, skip); a non-empty
   `backingitemid` must resolve in the wire container (else error, skip); `From` and `To`
   are resolved against pins (no target) or components loaded **so far** (by id, then
   connection name, case-sensitive); either missing → error, skip; constructing the wire
   ensures its links and connects its backing item (§6.1 step 7). `inputnode`/`outputnode`
   → position and the override map (child elements named exactly
   `ConnectionLabelOverride`), then sizes and layout. `label` → id, position, size, colour
   (default white), header, body.
2. Server: if the box was flagged for initialisation (loaded from a character inventory,
   `inventory.md` §14.2), send the full-state event (§11) to clients.

Ids are taken as saved (no remapping). Missing optional attributes default to id 65535,
position (0, 0), size (0, 0).

### 9.3 Cloning

Cloning the box item (editor copy, item duplication) copies labels (same ids, colour,
position, text, size), input/output node positions and overrides, components (same ids,
positions and resources, mapped to the cloned contained items; components whose item was
not cloned are skipped) and wires (endpoints resolved in the clone; backing items mapped;
unresolvable → error, skipped).

## 10. Deconstruction, selling, sub transfer (hooks)

Contents are excluded from selling and from inventory transfer between subs (store and
sub-switch specs). What happens to contained components and wires when the box is
deconstructed is the deconstructor's generic rule for contained items (fabricator spec).

## 11. Networking (hooks)

Two channels:

- **Entity events** of the box component (reliable, ordered): a one-byte opcode, then a
  struct. Client → server: add component (prefab numeric id, position), move (component
  ids, node types, label ids, amount), delete components (ids), select nodes (component
  ids, node types, label ids, overwrite, character id), select wires (ids, overwrite,
  character id), add wire (colour, start, end connector ids, wire prefab numeric id),
  remove wires (ids), rename label (id, colour, header, body), add label (position,
  colour, header, body), remove labels (ids), resize label (id, position, size), rename
  pins (node type, map). Server → client: create component (backing item id, resource
  prefab id, component id, position), create wire (the request + wire id + optional
  backing item id), selection state (all components, wires, input/output nodes, labels
  with their selector), add label (id, position, size, colour, header, body), the echoed
  move/delete/remove/rename/resize events, and the full **initialisation** (components,
  wires, labels, pin overrides, input and output node positions). A client applying the
  initialisation clears its components, wires and labels first and re-ensures wire links
  on the next update.
- **Direct messages** (own packet header, item id + component index): cursor state
  (unreliable, §8.9) and server error text (shown as a console error).

Opcode order: error, cursor, add component, move component, add wire, remove wire, select
components, select wires, update selection, delete component, rename label, add label,
remove label, resize label, rename connections, server initialise. Field encodings
(network-serialisable structs, limited strings ≤ 255) are for the networking spec;
byte-parity tests required.

## 12. Constants

| Name | Value |
|---|---|
| component container / wire container | 64 × 1 / 10 × 32 (vanilla XML) |
| input / output node start | (−512, 0) / (512, 0) |
| sizes | §2.8 |
| label default / min size | 256 × 256 / 128 × 8 |
| label header/body max | 255 characters |
| pin label override max | 32 characters |
| id search | 0…65533; 65535 = none |
| grid cell | 128 |
| camera zoom | 0.25…2, start 1 |
| drag threshold | 16 units |
| rectangle selection minimum | 12 / zoom |
| resize border | 32 units |
| node opacity | 0.8; drag ghost 0.5 |
| selection inflate | int(8·s) |
| wire curve samples | 10 per half (9 quads) |
| menu slide speed | 5 per second; hidden offset = height − 10 |
| toggle button | 300 × 30 px |
| cursor sampling | 10 positions per 1 s; timeout 5 s |
| default wire prefab | `redwire` |

## 13. Worked examples

### 13.1 Humpback's box as saved

Item 296 (`circuitbox`, attached, rect 286,375,32,32). Component container `contained=
"297,298,…,309,759,,,…"` (14 items in slots 0–13); wire container `"310;311;…;758;760;761,,,…"`
(12 `bluewire`s stacked in slot 0). `InputNode pos="-626.6631,-42.155884"` with overrides
`signal_in0` → `terminal_in`, `signal_in1…4` → `battery_charge%_in_1…4`; `OutputNode
pos="2387.854,-18.808655"` with `signal_out0…2` overrides. Components 0–13 (`fpgacircuit`
resources); e.g. component 5 = slot 5 = item 302 (`addercomponent`). Wire 6
(`backingitemid="0,0"` = item 310, from component 3 `signal_out` to component 5
`signal_in1`): item 302's panel saves `<input name="signal_in1"><link w="310" i="1"/>` —
end 1 = the "to" side. Wire 0 (`From signal_in0 target=""` → `To signal_in target=0`) is
external, no item. Labels with colour `#7ED3E0`.

At 1920×1080 the box's connection panel shows `TERMINAL_IN` etc. instead of
"SIGNAL_IN 0" (overrides, §7.2) and grows to avoid label overlap (`wiring.md` §5.1).

### 13.2 Adding an AND component (single player)

The player (ID card and one `andcomponent` in the inventory, screwdriver not needed)
opens the Humpback box:

1. Clicks the "And" tile (enabled: container 14/64, resource present) and clicks the grid
   at (0, 300): resource = the `andcomponent` (exact match before any `fpgacircuit`),
   removed; component id 14 (0–13 used); the item spawns into the component container's
   first free slot, 14; node at (0, 300) with inputs `signal_in1`, `signal_in2`,
   `set_output`, `set_falseoutput` (display order) on the left and `signal_out` on the
   right; colour = the `andcomponent`'s `signalcomponentcolor` × 0.8.
2. Drags from the input node's `signal_in5` pin (free) to the AND's `signal_in1`:
   external wire id 22 (wire ids 0–21 used), prefab = selected (`redwire` by default);
   the pin now feeds the AND input.
3. Drags from the relay (component 13) `state_out` to the AND's `signal_in2`: both are
   component connectors; the relay's `state_out` has 1 wire (item 761) < 5 and the AND
   input 0 → internal wire id 23: a `redwire` item spawns into the wire container — slot 0
   holds `bluewire`s (cannot stack with another prefab) → slot 1, stack index 0 — and is
   connected relay `state_out` (end 0) ↔ AND `signal_in2` (end 1).
4. Drags from the AND's `signal_out` to the output node's `signal_out3` pin: external wire
   id 24; the AND's `signal_out` connection gets the pin as a box link.

Saved additions: `<Component id="14" position="0,300" backingitemid="14,0"
usedresource="andcomponent"/>`; `<Wire id="22" backingitemid="" prefab="redwire"><From
name="signal_in5" target=""/><To name="signal_in1" target="14"/></Wire>`; `<Wire id="23"
backingitemid="1,0" prefab="redwire"><From name="state_out" target="13"/><To
name="signal_in2" target="14"/></Wire>`; `<Wire id="24" backingitemid=""
prefab="redwire"><From name="signal_out" target="14"/><To name="signal_out3"
target=""/></Wire>`; the relay item 759's `state_out` gains `<link w="<new wire item id>"
i="0"/>`, the AND item's `signal_in2` `<link w="…" i="1"/>`.

Signal flow per tick: an outside device wired to the box's `signal_in5` sends "1" (step
k) → the box's input pin delivers it straight into the AND's `signal_in1` (still step k);
the relay's `state_out` sends over the internal wire into `signal_in2` (normal walk). In
its own update the AND sends its output (fresh signal, step 1 at its send,
`signal-components.md`): no wires on `signal_out`, so the box link → the box item sends
through its outer `signal_out3` (step 2) → outside wires.

Deleting the AND (select, Delete): the `andcomponent` is refunded into the player's
inventory, its item and wires 22–24 are removed, the `redwire` item of wire 23 is removed
(wires are never refunded).

## 14. Screenshot parity plan (circuit box UI, 1920×1080)

Setup as `wiring.md` §14 (Humpback, single player, English, HUD scale 1), the player with
an ID card, standing at item 296, cursor hidden unless stated.

| # | Case | Checks |
|---|---|---|
| C1 | Open the box (first time) | frame 1344 × 864 at (288,108), circuit area, grid 128, camera at origin zoom 1, nodes/labels/wires of §13.1 visible part, menu open with tiles, indicator "14/64", toggle button, wire picker at (160,108) |
| C2 | Menu closed (toggle) | slide end state, flipped arrow |
| C3 | "Focus output" | output node with overrides, pin knobs/screws/plugs, backwards and forward wire shapes |
| C4 | Zoom 0.25 near (4096, 4096) | out-of-bounds tint, grid at low zoom |
| C5 | Component selected | yellow highlight, editing panel top-right with the component's fields |
| C6 | Wire being dragged from a pin (cursor visible) | yellow dragged wire, wire sprite at the cursor |
| C7 | Context menu on a component | header in node colour, entry states |
| C8 | Label edit prompt; pin rename prompt | modal layouts |
| C9 | Locked box | banner, hidden menu and picker |
| C10 | After §13.2 | new node, three new wires, indicator "15/64" |
| C11 | 2560×1440 variant of C1 | scaling (connector lengths, inflate, picker gap) |

## 15. Test plan

Unit tests (hand-written fixtures):

- Pin creation and display order (including −1 overrides), role flip.
- Wire rules (§6.1): every refusal, external vs internal, slot limit asymmetry, duplicates.
- Links (§4.1) after create, load and ensure (idempotent); removal (§6.3) restores the
  previous state exactly.
- Delivery (§4.2): input pin → component (no step increment), pass-through and component
  → output pin (step + 1 at the box), internal wire walk; recipient trail untouched by
  direct deliveries; the first matching input pin only.
- Resource rule (§5.1): search order (fpga last, drawn containers only), editor resource,
  refund on removal, full container, id exhaustion (65535).
- Ids: smallest free per space.
- Locks: client refusals; server: move ignores the lock (quirk), rename requires access.
- Label rules: defaults, truncation to 255, resize clamps and position shifts; override
  rules (32-char rejection of the whole set, blank removes).
- Save/load round trip of §13.1-like fixtures (field order, float and colour formats,
  backing slot/stack pairs, external wires with empty attributes); loading errors skip
  only the broken element.
- Clone (§9.3).
- Geometry: node size, connector positions, anchors, square-line points for forward and
  backwards cases, Bézier samples, hit polygons.
- Mouse state machine (§8.5) with scripted input: threshold, move set choice, rectangle
  selection threshold, click outcomes.
- Cursor sampling and interpolation (§8.9).

Parity (`#[ignore]`, install): load every vanilla sub with a box (Humpback), compare the
model with the XML; §13.2 scripted, compare the saved element; signal trace through the
Humpback box (battery status outputs) against the original (UNVERIFIED §16); screenshots
C1–C11.

## 16. UNVERIFIED (running game only)

1. §4.2/§13.2 step counts and order through a box: trace with a probe (e.g. a delay chain)
   in the original vs. Abyssal.
2. §5.1 spawn timing: the component appears on the next spawner flush; check that a
   double click cannot place two components with one resource.
3. §8.3.1 node sizes depend on font metrics: measure a node's rectangle in a screenshot of
   the original at 1920×1080.
4. §8.9 remote cursor smoothing: observe a second client's cursor in a two-client session.

## 17. Decisions for the user

1. **"Filter" label** (§8.4): the original hard-codes the English word "Filter" in every
   language. Options: (a) show "Filter" in all languages (exact parity); (b) add an
   Abyssal i18n key with English "Filter" and translations. Recommendation: (b) — it is
   our own string by AGENTS.md §6 and only visible text differs.
2. **Full wire container** (§6.1 step 7, §9.1): with 10 × 32 = 320 internal wires the
   next wire item cannot enter the container; the spawner places it outside the box, and
   saving the box then fails in the original (exception). Options: (a) reproduce the
   behaviour but report an error instead of failing the save (skip that wire's backing id);
   (b) refuse to create the wire when the wire container cannot take it. Recommendation:
   (b) — no save written by Abyssal can then contain the broken state, and the original
   loads such saves fine.

**Decided (user, 2026-12-20):** both recommendations — 1 (b) an Abyssal i18n key for
"Filter" in every supported language; 2 (b) refuse to create the wire when the wire
container cannot take it.

## 18. Ledger notes (to apply)

- `ledger/circuitbox.toml`: every `S/CircuitBox/*`, `C/CircuitBox/*`,
  `V/CircuitBox/CircuitBoxConnection.cs` entry → `studying`, `source = "reference"`, notes
  "Circuit box: <topic>. (spec: docs/specs/circuit-box.md §n)" with topics: component node
  §2.3/§5; connections §2.1/§4/§8.3.1; input/output node §2.2/§7.2; label node §2.5/§7.1;
  node geometry §8.3.1; selectable §2.7; sizes §2.8; wire §2.4/§6/§8.3.2; identifiable
  §2.6; item slot index pair §9.1; cursor §8.9; net structs §11; UI §8; drag snapshot
  §8.5; wire renderer §8.3.2; label §8.3. `S/CircuitBox/CircuitBoxConnection.cs` keep its
  signals note and add "(full: circuit-box.md §4)".
- `ledger/items.toml`: `S/…/Signal/CircuitBox.cs`, `C/…/Signal/CircuitBox.cs`,
  `V/…/Signal/CircuitBox.cs` → `studying`, `source = "reference"`, notes "Circuit box:
  model, rules, save/load, network. (spec: docs/specs/circuit-box.md)".
- `S/Utils/ToolBox.cs` (square line), `S/Characters/Character.cs` (initialisation flag),
  `S/Items/Item.cs` (clone) → add "Circuit box: … (spec: docs/specs/circuit-box.md §8.3.2 /
  §9.2 / §9.3)".
- `signals.md` §10 is consistent with §4 here; add a pointer "full rules:
  circuit-box.md §4" when editing it next.

## Implementation status (Abyssal)

Implemented from this spec (2026-12-21):

- **Simulation** (`crates/abyssal-sim/src/sim/wiring/circuit_box/`): the `CircuitBox`
  component (pins in display order, input/output nodes with overrides, components, wires,
  labels, the two containers), loading the saved element after the map has loaded (§9.2,
  broken children reported and skipped), the save element (§9.1: floats shortest round
  trip, colour `#RRGGBB[AA]`, `slot,stack` backing ids, empty targets for pins), ids
  (§2.6), box links and pin feeds (§4.1) rebuilt from the wire lists into the `BoxLinks`
  resource, delivery (§4.2: pin feeds into components without step increment, the box
  sends through output pins with the step increment; box links after the wire walk in
  `signals::walk`), adding components with the resource rule (§5.1: recursive search of
  drawn containers, `fpgacircuit` last, editor records `fpgacircuit`), removing with refund
  (§5.2), moving (§5.3, lock not checked — quirk), making wires with every rule (§6.1),
  internal wires as wire items with `DropOnConnect` false, removing wires (§6.3), labels
  (§7.1: add, edit, resize clamp, remove), pin renames (§7.2: 32-character rejection, blank
  removes; overrides become the panel's display overrides), locks (§3).
  Boxes created during a round (bought, fabricated, out of an inventory) have the component too;
  one out of an inventory connects its circuit when its contents are back (2026-12-22).
- **Decisions (§17):** the "Filter" label is Abyssal's i18n key `circuitbox-filter` in
  every language; a component-to-component wire is refused with
  `CircuitBoxError::ContainerFull` when the wire container cannot take the wire item.
- **Interface** (`crates/abyssal-ui/src/hud/machines/circuit_box.rs`): circuit area with
  camera (zoom 0.25–2 about the cursor, middle / Alt + primary pan, clamp), out-of-bounds
  tint and 128 grid, labels, wires (square line with two quadratic Béziers of 10 samples,
  backwards pieces), component and I/O nodes with headers, icons, titles and connectors
  (§8.3.1 sizes and positions), selection highlight, drag ghosts, resize outline, the
  dragged wire, the component menu (slide, toggle, filter box, indicator, tiles enabled by
  container and resource, held component), the wire picker, the mouse state machine (§8.5:
  16-unit threshold, move set, rectangle selection, click selection, wire selection), the
  context menu (add label, delete), Delete / Ctrl + D, and the locked banner.

Deviations and gaps:

- In single player and on a server changes apply at once (the original spawns in game on the next
  spawner flush, same tick).
- Networking (§11): the entity events are done since 2026-12-25 (`circuit_box/net.rs`, `abyssal-net`:
  `circuit_box.rs`, `box_watch.rs`, `bridge/circuit_box.rs`; `net-client-simulation.md`, "Circuit boxes").
  What others have selected is shown in their colour. The direct messages (cursors of others, §8.9, and
  error texts) are not.
- Not done in the interface: the label edit prompt and the pin rename prompt (§7.1–§7.2
  modal dialogs; the simulation supports both), "edit label" / "rename connections"
  context entries, the settings button menu (reset view, find), the component editing panel
  (§8.7), connector knob/screw/plug sprites (drawn as plain squares), debug wiring glows,
  scaled text (drawn at the zoom clamped to 0.5–1.5).
- Wifi components placed by a user do not get the user's team (no teams yet).
- Cloning (§9.3) and deconstruction/selling hooks (§10) are not implemented.

Ledger notes of §18: listed for the lead to apply (not applied here).

Tests: `crates/abyssal-sim/tests/wiring.rs` (§13.2-style worked example on a small box:
resource order, pin → AND → pin, the box's send at step 2, save element, delete with refund;
internal wires and the full wire container; a saved box with a pass-through wire, unknown
wire prefab skipped, overrides, renames, locks), unit tests in `circuit_box/mod.rs` (ids,
colours, clamp) and `hud/machines/circuit_box.rs` (square line, curve samples, node
geometry, label resize), ignored `tests/wiring_install.rs` (Humpback item 296: components,
wires, labels, backing ids, overrides, save element).

# Electrical power (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the electrical
simulation of the original as it runs inside one tick: which connections carry power,
how grids are built from wires and rebuilt when something changes, the per-tick solve
(loads, prioritised sources, voltage), batteries and supercapacitors, junction boxes,
relays, the power distributor, the power side of the reactor, the generic rules a
consumer uses to react to voltage, the power signals, and which power state is saved
and synchronised. Component-specific consumer behaviour (pumps, engines, lights, sonar,
turrets), the reactor's temperature/fuel/control model, repair and deterioration,
status effects and EMP explosions are later specs; this one names the points where
they hook in.

**Order** inside the tick is given by `game-loop.md` (§3 map entities, §6.1 power
solve, §6.2 grid rebuilds); this spec refers to it instead of repeating it and adds the
formulas. Written in our own words; no code copied. "Derived" = follows from reading the
reference source; nothing here has been traced in the running game yet (§15 says how).

Related: `game-loop.md` (tick order, item update, condition setter §3.4, random
streams §8.1), `random.md` (unsynced stream, `Range` helper §3.3, float rules §7),
`submarine-format.md` (§3.3.2 component elements, connection panel `link` elements,
entity order after load), `map-entity-prefabs.md` (item prefabs, component elements),
`xml-reading.md` (case-insensitive attribute reading).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`X/` = `Libraries/XNATypes/`, `L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Items/Components/Power/Powered.cs` (priorities, power range, connection roles,
  grid registry, full and incremental grid building, the solve, voltage rules, valid
  power link, directly connected batteries, removal)
- `S/Items/Components/Power/PowerContainer.cs`, `V/Items/Components/Power/PowerContainer.cs`,
  `C/Items/Components/Power/PowerContainer.cs` (batteries, supercapacitors; network event)
- `S/Items/Components/Power/PowerTransfer.cs`, `C/Items/Components/Power/PowerTransfer.cs`
  (junction boxes, docking-port power, extra load, overvoltage, signal pass-through cache)
- `S/Items/Components/Power/PowerDistributor.cs`, `V/Items/Components/Power/PowerDistributor.cs`
- `S/Items/Components/Signal/RelayComponent.cs` (relay as a two-grid power device)
- `S/Items/Components/Machines/ReactorBase.cs`, `S/Items/Components/Machines/Reactor.cs`
  (power output side only), `V/Items/Components/Machines/Reactor.cs` (network fields)
- `S/Items/Components/Signal/Connection.cs` (power flag, priority, grid reference,
  recipients, connect/disconnect bookkeeping)
- `S/Items/Components/Signal/Wire.cs` (wire ends, dirty flags)
- `S/Items/Components/Signal/ConnectionPanel.cs` (removal of an item's connections)
- `S/Items/Components/DockingPort.cs` (docking wire, flags)
- `S/Items/Item.cs` (condition setter flags), `S/Items/Components/ItemComponent.cs`
  (`IsActive`, broken update, `Load`/`Save` of properties)
- `S/Items/Components/Repairable.cs` (power consumption adjustment, tinkering)
- `S/Map/Explosion.cs` (EMP effect on powered items)
- `S/Map/MapEntity.cs` (call site of the solve), `S/GameSession/GameSession.cs`,
  `S/Map/Submarine.cs` (grid registry cleared)
- `S/Map/Creatures/BallastFloraBehavior.cs` (vanilla user of junction-box extra load)
- Consumers, for the generic rules and the examples only:
  `S/Items/Components/Machines/{Engine,Pump,Sonar,SonarTransducer,Fabricator,Deconstructor,MiniMap,OxygenGenerator,Steering}.cs`,
  `S/Items/Components/Signal/LightComponent.cs`, `S/Items/Components/Turret.cs`,
  `S/Items/Components/ElectricalDischarger.cs`
- `X/MathHelper.cs` (MIT; `Min`/`Max`/`Clamp` semantics that decide NaN handling),
  `L/Utils/MathUtils.cs` (rounding helpers)
- Install data: `Content/Items/Electricity/poweritems.xml`, `signalitems.xml`,
  `lights.xml`, `Content/Items/Reactor/reactor.xml`, `Content/Items/Pump/pump.xml`,
  `Content/Items/Engine/engine.xml`, `Content/Items/Command/command.xml`,
  `Content/Items/OxygenGenerator/oxygengenerator.xml`,
  `Content/Items/Fabricators/fabricators.xml`, `Content/Items/Door/doors.xml`,
  `Content/Items/Assemblies/*.xml` (saved component attributes)

## 1. Overview, units, arithmetic

### 1.1 Units and time

| Quantity | Unit | Notes |
|---|---|---|
| Power, load, consumption, output | kW | Instantaneous; no dt in the solve except where noted. |
| Battery charge, capacity | kW·min | "1000" = 100 kW for 10 minutes. |
| Recharge speed | kW | Power drawn while charging. |
| Voltage | ratio | Grid power ÷ grid load; 1 = exactly supplied; 0…1000. |
| Relay buffer | kW (per tick, no dt) | Internal relay state, §8. |
| Solve step | Timing step = 1/60 s | Energy per tick = kW × (1/60 s) ÷ 60 = kW·min. |

The solve runs once per world tick with dt = the fixed step (`game-loop.md` §1.1, §6.1).
Two different "step" values appear: the **dt argument** (used for voltage decay) and a
**constant step** equal to the fixed step stored in single precision (1/60 as float =
0.016666668), used by batteries for charge accounting and output limits. In normal play
they are equal; they differ only if the solve is called with another dt (it never is in
vanilla).

### 1.2 Arithmetic (compatibility-relevant)

All quantities are single-precision floats; expressions are evaluated left to right in
single precision. Three kinds of helpers occur and treat NaN differently; the spec names
them explicitly where it matters:

| Name in this spec | Rule | NaN behaviour |
|---|---|---|
| `xmax(a, b)` | a if a > b, else b | either NaN → returns `b` |
| `xmin(a, b)` | a if a < b, else b | either NaN → returns `b` |
| `xclamp(v, lo, hi)` | v := hi if v > hi; then v := lo if v < lo | NaN stays NaN |
| `max`, `min`, `clamp` (IEEE) | standard library semantics | NaN propagates; `clamp` NaN → NaN |
| `round` | round half to even | used for every integer power signal except where "truncate" is said |
| "is negative" | sign bit set | true for −0 and for negative NaN |

These come from the MIT-licensed XNA math helpers the game uses (`X/MathHelper.cs`) and
the .NET runtime; they are interoperability facts, not game code.

### 1.3 Where it runs

`game-loop.md` §6.1: inside the map-entity update, after hulls, structures and gaps and
before the item loop; skipped entirely while the round is ending. It runs on the server,
in single player **and on every client** (clients simulate power themselves; only a few
inputs are synchronised, §13). Items read the voltages of this tick during their update;
anything they change (turned on/off, damaged, recharge rate) affects the **next** solve.

## 2. Data

### 2.1 Connections

A connection belongs to an item's connection panel (`submarine-format.md` §3.3.3).

- **Direction**: an `output` element (case-insensitive element name) is an output;
  anything else an input.
- **Name**: the `name` attribute (case preserved); default `output` / `input`.
- **Power flag**: the `ispower` attribute (bool) if present; otherwise true exactly when
  the name is `power_in`, `power` or `power_out` (**case-sensitive** comparison). Vanilla
  uses `ispower="true"` only on the power distributor's `power_out_0…7`.
- **Max wires**: `maxwires` (default 5), raised to the number of `link` children if
  larger. Vanilla: reactor `power_out` 1, distributor outputs 1, docking port `power` 6.
- **Priority** (power-source priority of the connection, §2.3): starts at 0 (default).
- **Grid**: reference to the grid the connection belongs to, or none.
- **Recipients**: the other ends of the connection's wires (wire ends that are not
  connected are skipped), in the order of the connection's wire set. The wire set is an
  insertion-ordered set with .NET hash-set slot reuse (a removed wire frees a slot that
  the next added wire takes, most recently freed first). This order decides flood-fill
  order (§3.2) and hence the order of connections in a grid. Recipients are recomputed
  lazily when wires change.
- Circuit-box bridge links (the connection's circuit-box links) do **not** count as
  recipients; power never crosses them (derived).

Vanilla power connection names (install count of elements): input `power_in` 83,
input `power` 28 (lamps), output `power` 8 (junction boxes, docking ports), output
`power_out` 24, distributor outputs `power_out_0…7`.

### 2.2 Powered component: fields and XML attributes

Every powered component (base type of lights, pumps, engines, sonar, steering,
fabricators, deconstructors, oxygen generators, mini maps, turrets, electrical
dischargers, sonar transducers, batteries, junction boxes, relays, distributors,
reactors) has:

| Field | XML attribute | Default | Saved | Meaning |
|---|---|---|---|---|
| power consumption | `PowerConsumption` | 0 | yes (editable) | Maximum draw when active (kW). |
| min voltage | `MinVoltage` | 0.5 | yes (editable) | Voltage needed to work. **Reads as 0 when power consumption ≤ 0** (the stored value is kept). |
| active | `IsActive` | false | yes | Inactive devices draw nothing. Setting it false also zeroes current consumption. Subtypes set it true on construction (batteries, junction boxes, relays, reactors); lights tie it to `IsOn`. |
| current consumption | `CurrPowerConsumption` | 0 | yes | Last computed draw (kW); negative = providing. Exposed to status-effect conditionals. |
| voltage (stored) | `Voltage` | 0 | yes | Private fallback voltage, see §4.2. Setting it stores max(0, value). |
| vulnerable to EMP | `VulnerableToEMP` | true | yes (editable) | Hook for EMP, §11. |
| power-on sound | child `poweronsound` | — | — | Client only, §5.2. |
| powered by tinkering | — | false | no | Set by repair tinkering (§11): voltage reads 1, load 0. |
| power-in connection | — | none | — | Assigned after load, §2.3. |
| power-out connections | — | empty list | — | Assigned after load, §2.3. |
| priority | — | by subtype | — | Default 0, Reactor 1, Relay 3 (relay and distributor), Battery 5. |

All XML names are read case-insensitively (`xml-reading.md`). Instance values in a sub or
save override prefab values per `submarine-format.md` §3.3.2; attributes are applied in
the order they appear in the element.

### 2.3 Which connections a component uses (after the item has loaded)

Once all of an item's components exist, each powered component walks the item's
connections in panel order and considers only power connections:

- **Junction-box-like components** (power transfer: junction box, relay, distributor,
  docking-port power):
  - name `power_in` → its power-in connection;
  - name `power` → both power-in **and** a power-out (the same connection: "in is out");
  - any other power **output** → appended to power-outs, and the connection's priority
    is raised to the component's priority if lower;
  - any other power input → ignored.
- **All other powered components**:
  - power output → appended to power-outs, priority raised as above (an output named
    `power_in` is accepted with a warning);
  - power input → becomes the power-in (the last one wins; an input named `power_out`
    is accepted with a warning).

Consequences: a lamp with `<input name="power">` has power-in = that connection. A
junction box's `power` output is both in and out with priority 0. A battery's
`power_out` gets priority 5, a reactor's `power_out` 1, a relay's `power_out` 3. Several
components of the same item can list the same connection (a junction box's lights list
its `power` output as one of their power-outs; the supercapacitor's light uses
`power_in`/`power_out` too); the connection's priority is the largest of them.

A junction-box-like component (other than relay and distributor) that has both separate
power inputs and outputs is reported as a content error at load (it still loads).

### 2.4 Grid

| Field | Meaning |
|---|---|
| id | Integer key in the grid registry. Drawn from the unsynced generator (`game-loop.md` §8.1): uniform integer in [0, 2³¹−1), redrawn while already used. The id has **no influence** on results (§2.5). |
| connections | Ordered list of member connections (flood-fill order, §3.2). |
| source groups | Map priority → ordered list of source connections, iterated by **ascending** priority; rebuilt every tick. |
| power | kW supplied this tick (sum of source outputs). |
| load | kW demanded this tick. |
| voltage | power ÷ load, §4.6. **Not reset** between ticks: a fresh grid starts at 0; an existing grid keeps last tick's voltage until it is recomputed in its own iteration. |

### 2.5 Global registries

- **Powered list**: every powered component in creation order (item creation order,
  then component order within the item, which is the prefab's component element order);
  removed components leave the list; new ones are appended. Created on construction,
  i.e. also for items inside inventories and for handheld devices without connections.
- **Grid registry**: a map id → grid with **.NET dictionary enumeration order**:
  enumeration visits slots in slot order; a removal frees its slot; an insertion reuses
  the most recently freed slot (LIFO free list) or appends a new slot; clearing the map
  resets it completely. Abyssal may use sequential ids but must reproduce this slot
  order (a slot map with a LIFO free list) because enumeration order affects a few
  results (§4.8).
- **Changed set**: the set of power connections flagged as changed since the last solve,
  insertion-ordered with the same slot-reuse rule (removals happen only when an item's
  connection panel is removed). Cleared at the end of each grid maintenance.

The registry and the changed set are cleared when a round ends and whenever any
submarine is removed or unloaded (so the next solve does a full rebuild, §3.3).

## 3. Grid building

### 3.1 Valid power link

Two connections A and B joined by a wire form a valid power link when **all** hold:

1. both are power connections;
2. both items have condition > 0;
3. neither item has a power-transfer component that cannot transfer (the "can transfer"
   flag is always true in vanilla: nothing in the game or content can change it; keep it
   as a hook);
4. at least one of the items has the tag `junctionbox` or the tag `dock`, **or** one
   connection is an input and the other an output.

So an output may feed an input directly (reactor → lamp, battery → pump), two inputs or
two outputs need a junction box or docking port between them, and anything wired to an
item tagged `junctionbox` (junction box, power distributor) is valid in either
direction. The vanilla docking ports have the tag `dock` and a `power` output.

### 3.2 Flood fill (grids are per connection, not per item)

Building a grid from a start connection S with a given id:

1. Create an empty grid; push S on a LIFO stack.
2. Pop a connection C; set C's grid to the new grid; append C to the grid's connections.
3. For each recipient R of C in recipient order: if R's grid is not this grid, and R
   has no grid or R's grid is no longer in the registry (deleted), and C–R is a valid
   power link → set R's grid to this grid immediately and push R.
4. Repeat from 2 until the stack is empty.

Key properties:

- The fill follows **wires only**. It never jumps from one connection of an item to
  another connection of the same item. Therefore every device with separate power
  connections (relay `power_in`/`power_out`, battery `power_in`/`power_out`,
  distributor `power_in`/`power_out_N`) sits on **two or more grids**, and a junction
  box joins wires only because they all end on its single `power` connection.
- The fill **stops at connections that still belong to a live grid** (a grid present in
  the registry). Two grids can therefore stay separate although wired together if one
  of them was not rebuilt; reproduce this.
- A connection with no recipients never gets a grid ("a device alone has no grid").
- The start connection's own validity is not checked by the fill; callers check the
  start item's condition (§3.3, §3.4).

### 3.3 Full rebuild

Done when the registry is empty at maintenance time (first solve of a round, after a
submarine removal, or a sub with no grids at all — then every tick, which is cheap):

1. Clear the grid reference of every powered component's power-in and power-outs.
2. Clear the registry.
3. For every powered component in powered-list order whose item has condition > 0:
   - if it has a power-in that is not also a power-out, the power-in has no grid and
     has at least one recipient → flood-fill a new grid from it and insert it;
   - for each power-out in list order with no grid and at least one recipient →
     flood-fill a new grid and insert it.

Power connections that belong to no powered component (possible in mods) are never
start points but are absorbed by fills from neighbours.

### 3.4 Incremental rebuild

Otherwise:

1. For each connection in the changed set (set order): if it has a grid, remove that
   grid from the registry and clear **this connection's** grid reference (other members
   keep their now-dangling reference until a fill reaches them).
2. For each connection in the changed set (set order): if it has no grid, has at least
   one recipient and its item has condition > 0 → flood-fill a new grid from it and
   insert it.
3. Clear the changed set.

A member of a deleted grid that no fill reaches keeps pointing at the deleted grid
(derived; UNVERIFIED whether this happens in practice). Such a grid is never reset,
recomputed or resolved, but loads may still be added to it each tick and its members
read its frozen voltage. Reproduce: keep the reference.

### 3.5 What flags connections as changed

| Event | Flagged | Extra immediate bookkeeping |
|---|---|---|
| A wire end is connected to a connection (player, load, docking) | Both ends of the wire (every power connection among them), and, for a junction-box-like item at either end, its signal pass-through cache entry (§7.5) plus that entry's power connections | If A–B is a valid link: if only B has a grid, A joins B's grid at once (appended to its connections); if only A has one, B joins A's; otherwise nothing (both are flagged anyway). |
| A wire end is disconnected (wire removed from one item, wire cleared, wire picked up) | Both ends, as above | If both ends are power and the disconnecting side has a grid, using the recipient lists **as last computed** (possibly stale): both sides have > 1 recipients → nothing more; only this side > 1 → the other end leaves its grid (grid deleted from the registry if it becomes empty), other end's grid cleared; only the other side > 1 → this end leaves its grid likewise; neither, and the grid has exactly 2 connections → the grid is deleted from the registry and both references cleared. |
| A connection's wires are all cleared | The connection and all its recipients (if it is power and has a grid) | — |
| Item condition reaches 0 from above, or rises above 0 from 0 (`game-loop.md` §3.4) | Every power connection of the item and all their recipients | — |
| A junction-box-like component changes "active" or "can transfer", breaks (first broken update), or is repaired (first update after) | All its power connections and the power connections in their pass-through cache entries | Changing "active" and breaking also zero its transfer load and current consumption. |
| A powered component is removed | Its power connections that have a grid | The item's connection panel then disconnects its wires (flagging the neighbours, row 2), clears its connections' grids and **removes them from the changed set** again. |
| Docking ports dock (hidden locked wire created between the two ports' power connections) or undock | Both port power connections (explicitly and via the wire connect) / own power connection on undock | — |

The immediate bookkeeping only influences what code reading voltages sees before the
next solve and the **slot order** of the grid registry (deletions free slots). Since
every case also flags the connections, the next maintenance produces the final grids.

### 3.6 Summary: what splits grids

- Separate connections of one item (always).
- A broken item (condition 0) on the path: links to it are invalid, so it is a cut.
- Two inputs or two outputs wired directly without a `junctionbox`/`dock` item.
- Wires that end nowhere.
- A relay is a two-grid device whose output side is fed from its own buffer (§8); a
  battery takes power from one grid and gives to another (§6); a distributor feeds up to
  eight output grids from one input grid (§9). If both sides of such a device end up on
  the same grid (wired in a loop) the relay and the distributor detect it ("short
  circuit") and stop outputting; a battery does not (§6.6).

## 4. The per-tick solve

### 4.1 Phases

1. **Round ending** → do nothing.
2. **Grid maintenance**: full or incremental rebuild (§3.3, §3.4).
3. **Reset** every grid in registry order: clear source groups; power = 0; load = 0.
4. **Classify** every powered component in powered-list order (§4.3): decay voltage,
   then power-in, then each power-out: add loads, register sources, resolve devices
   without a grid alone (§4.4).
5. **Per grid** in registry order (§4.5–4.7): for each source group by ascending
   priority — sum the group's output ranges, then collect outputs, add to grid power;
   compute grid voltage; then notify every powered component of every member connection
   that the grid is resolved.

There is no global iteration to convergence: each grid is computed once per tick.
Cross-grid devices (relays, batteries, distributors) carry state from one tick to the
next.

### 4.2 Voltage as a device sees it

A device's **voltage** is, in this order of rules:

1. 1, if powered by tinkering;
2. if it has a power-in: that connection's grid voltage when it has a grid (outputs are
   **not** consulted when the power-in exists but has no grid);
3. else, if it has power-outs and at least one of them has a grid: the arithmetic mean
   of the grid voltages of those outputs that have grids (summed in double precision in
   output order, the quotient rounded to single precision: the .NET float average);
4. else, if it is a junction-box-like component whose item has condition ≤ 0: 0;
5. else: 1 if its power consumption ≤ 0, otherwise its stored voltage.

**Decay** (phase 4, first thing per component): stored voltage := max(0, voltage − dt),
where "voltage" is the value of the rules above at that moment. While on a grid this
simply tracks the grid voltage minus dt; once the device loses its grid (unwired,
broken, cut off), rule 5 applies and the stored value falls by dt per tick, i.e. by 1
per second from the last grid voltage (a lamp unplugged at voltage 1 fades to 0 in
about one second). Devices without power connections (handheld items) use the stored
voltage, which status effects set (e.g. from a contained battery cell) and which decays
when they stop setting it.

### 4.3 Classification pass

For each powered component P in powered-list order:

1. Decay (§4.2).
2. **Power-in** (only if P has one and it is not also a power-out):
   - c = P's current consumption for that connection (§5.1 and the subtype sections).
   - c ≥ 0: if P is powered by tinkering, c := 0; P's current consumption := c; if the
     power-in has a grid, grid load += c.
   - c < 0 and the power-in has a grid: register the power-in as a source of its grid
     (group = the connection's priority).
   - c < 0 and no grid: P's current consumption := −(P's output for that connection
     given power 0, the range P reports for it with load 0, load 0); then P is told the
     connection is resolved.
3. **Each power-out** O in list order:
   - c = P's current consumption for O.
   - Store c: junction-box-like components store it as their **transfer load**;
     batteries store nothing here (they keep their own output value); all others set
     their current consumption := c (overwriting the value from step 2 if they also have
     a power-in).
   - c ≥ 0: if O has a grid, grid load += c.
   - c < 0 and O has a grid: register O as a source (group = O's priority).
   - c < 0 and no grid: **solo resolution** (§4.4).

A source registered twice (two components of one item both reporting negative
consumption on the same connection) appears twice in its group (no vanilla case).

### 4.4 Solo resolution (a source with no grid)

The device computes its range for O with load 0, then its output given power 0, that
range and load 0; the negated output is stored as above (transfer load / nothing for
batteries / current consumption), and the device is told O is resolved. Effects in
vanilla: a battery with an unwired output outputs 0 and refreshes its previous-charge
(§6.4); a reactor with an unwired output "outputs" its minimum (§10.2) and shows it on
`power_value_out`; a relay with an unwired output outputs 0 (§8.6).

### 4.5 Source groups

For each grid, for each group by ascending priority (0 default — status effects and
negative extra loads; 1 reactors; 3 relays and distributors; 5 batteries):

1. Group range := (0, 0, 0). For each connection of the group in registration order,
   for **every powered component of that connection's item** in component order, add
   the component's range for that connection given the grid **load** (component-wise:
   minimum, maximum, reactor maximum).
2. Added power := 0. For each connection of the group, for every powered component of
   its item, add the component's output for that connection given (grid power **as it
   was before this group**, the group range, grid load).
3. Grid power += added power.

Every component of the group sees the same "power so far" (the sum of higher-priority
groups), not the running total within its own group. Components that are not sources
return range 0 and output 0 for the connection, so extra components on a source item
(lights on a junction box, the supercapacitor's light) contribute nothing.

Default range and output of a powered component (used by consumers, lights, junction
boxes without overrides): range (0, 0, 0); output = max(−current consumption, 0) if the
connection is one of its power-outs, else 0.

### 4.6 Grid voltage

voltage := xmin(power ÷ xmax(load, 10⁻¹⁰), 1000); if the result is negative (sign bit,
including −0 and negative NaN) → 0.

| Case | Result |
|---|---|
| load 0, power 0 | 0 |
| load 0, power > 0 | power × 10¹⁰ → capped **1000** (an unloaded grid with a running source is maximally overvolted) |
| power NaN | `xmin(NaN, 1000)` = **1000** (derived from the helper semantics) |
| power < 0 | 0 |
| load NaN | `xmax(NaN, 10⁻¹⁰)` = 10⁻¹⁰ → power × 10¹⁰, capped |

### 4.7 Grid resolved

After the voltage is set, for each member connection in grid order, every powered
component of its item (component order) is told "this connection's grid is resolved".
The default does nothing; batteries update their charge (§6.4), relays their buffer
(§8.4), engines remember their voltage (engine spec). A device with two connections on
the same grid is told twice.

### 4.8 Does grid order matter?

Grids are processed in registry order (§2.5). Derived analysis of what can depend on it:

- **Relays: no.** Both sides use the previous tick's buffer and voltage when computing;
  the buffer update waits until both sides of the relay have been resolved in this tick
  and is symmetric in the two orders (§8.4).
- **Power distributor: yes.** Its output uses the voltage of its input grid, which is
  this tick's value if the input grid was processed earlier, else last tick's (§9).
- **Batteries: slightly.** Previous-charge (used for the next tick's output limit, §6.3)
  includes this tick's charging only if the input grid was resolved before the output
  grid.
- Everything else reads only its own grid.

So the slot order of the registry must be reproduced for distributor and low-charge
battery parity. Within a grid, all sums are in deterministic orders (powered-list order
for loads, registration order for sources, flood order for resolution); reproduce them
for bit-exact floats.

### 4.9 Edge cases

| Case | Behaviour |
|---|---|
| Grid with consumers only | power 0 → voltage 0. |
| Grid with sources only | load 0 → voltage 1000 if any output > 0 (most sources output 0 at load 0: batteries, relays, reactors at minimum 0). |
| Consumer inactive | draws 0; still on the grid; reads the grid voltage. |
| Consumer broken | its links are invalid → no grid → load not counted; voltage decays (§4.2). |
| Reactor alone on a wire to a broken consumer | no grid → solo resolution. |
| Device consuming 0 kW | min voltage reads 0, voltage reads 1 off-grid; on a dead grid reads 0. |
| Item in an inventory (handheld lamp) | in the powered list; no connections → only decay. |
| Round ending | no solve at all (voltages freeze). |

## 5. Consumers: the generic rules

### 5.1 Current consumption (default)

For a powered component without its own rule: 0 if it has neither power-in nor
power-outs; for junction-box-like components power consumption + extra load (§7.1);
otherwise 0 unless the connection asked about is its power-in **and** it is active, in
which case its power consumption.

Consumers with their own rule (listed only so the implementer knows a rule exists; the
details belong to their specs): engine (∝ |force|^exponent × consumption), pump
(consumption × |flow %|/100, 0 when disabled), sonar (passive vs active mode factor),
sonar transducer, fabricator, mini map (× lerp(1.5, 1, condition ratio)), oxygen
generator, turret and electrical discharger (charging draw). Several multiply by the
repair adjustment: below the repair threshold, consumption × lerp(1.5, 1, condition ÷
max condition) (repair spec).

### 5.2 Reacting to voltage

Generic rules every powered component inherits:

- **has power** := voltage ≥ min voltage (min voltage reads 0 at consumption ≤ 0).
  (Pumps add "and active".)
- **relative voltage** := 1 if the stored min voltage ≤ 0, else clamp(voltage ÷ stored
  min voltage, 0, 1). Readable by status effects and sounds.
- **OnActive effects of a plain powered component** (its default update): if both its
  current consumption ≤ 0 and its power consumption ≤ 0 → apply every tick while
  active; otherwise apply only when voltage **>** the stored min voltage (strict; note
  "has power" uses ≥). **[client]** the power-on sound plays once when voltage first
  exceeds min voltage and re-arms when voltage drops below 0.1.
- **Overvoltage factor**: components that scale their effect with voltage cap it at
  **2** (max overvoltage factor): e.g. pump flow, engine force, fabricator and
  deconstructor speed, oxygen output use min(voltage, 2) (pump and engine use 1 when
  their min voltage is 0); the electrical discharger uses clamp(voltage, 1, 2).
- **Deterioration hook**: a plain powered component counts as "in use" for
  deterioration while it has power (subtypes override, §11).
- Lights flicker with probability 5 % per update when voltage < a random value in
  [0, min voltage), and fade brightness towards min(voltage, 1) (`light-component.md` §5).

### 5.3 Typical vanilla consumers

| Item (identifier) | Component | Consumption (kW) | Min voltage |
|---|---|---|---|
| `lamp` (input `power`) | light | 5 | 0.5 (default) |
| `pump` / `smallpump` | pump | 300 / 60 | 0.3 |
| `engine` / `largeengine` / `shuttleengine` | engine | 2000 / 4000 / 500 | 0.5 |
| `oxygengenerator` | oxygen generator | 1000 | 0.5 |
| `navterminal` | steering + sonar | 10 + 100 | 0.5 |
| `sonarmonitor` | sonar | 100 | 0.5 (default) |
| fabricator, deconstructor | — | 500 each | 0.5 (default) |
| `chargingdock` | plain powered, active | 200 | 0.5 (default) |
| junction box lights | light on the `power` output | 1 (never drawn, §2.3) | — |

Vanilla doors have no power connections (signals only). Lights with consumption 0
(neon signs, door indicator lights) work without power.

### 5.4 Batteries wired directly to a device

Turrets and electrical dischargers ask how much power the batteries **directly wired**
to their power-in could give at once: sum over the power-in's recipients that are power
outputs of an item with a battery component, condition > 0 and output not disabled, of
min(charge × 3600, max output ÷ 60). (A helper also lists those batteries.) The units
are the original's; reproduce the numbers as given.

## 6. Batteries and supercapacitors

### 6.1 Attributes

| Attribute | Default | Clamp on set | Meaning |
|---|---|---|---|
| `MaxOutPut` | 10 | — | Maximum output when charge ≥ 10 % (kW). |
| `Capacity` | 10 | ≥ 1 | kW·min. Effective capacity = capacity × talent multiplier "battery capacity" (product of matching talent stats on the item; 1 without talents), refreshed on set and every battery update. |
| `Charge` | 0 | [0, effective capacity]; NaN/∞ ignored | Stored energy. |
| `MaxRechargeSpeed` | 10 | ≥ 1 | kW. |
| `RechargeSpeed` | 0 | [0, max recharge speed], then rounded to the nearest multiple of max(10 % of max, 1) (half to even); NaN/∞ ignored | Selected charging draw. |
| `ExponentialRechargeSpeed` | false | — | Draw = (rate ÷ max)² × max. |
| `Efficiency` | 0.95 | [0, 1] | Fraction of drawn energy stored. |
| `IndicatorPosition`, `IndicatorSize`, `IsHorizontal`, `FlipIndicator` | 0,0 / 0,0 / false / false | — | Drawing only. |

Batteries are active from construction, priority 5 on outputs. Other XML attributes on
vanilla batteries (`rechargeadjustspeed`, `rechargewarningindicatorlow/high`) are not
part of this component in 1.15.40.0 (ignored here; UI/other component, UNVERIFIED).

Vanilla values (`poweritems.xml`):

| Item | Capacity | Max recharge | Max output | Other |
|---|---|---|---|---|
| `battery`, `shuttlebattery` | 2000 | 500 | 1000 | — |
| `supercapacitor` | 20 | 1000 | 20 000 000 | efficiency 0.1, exponential, recharge 0; light active when consumption > 500 |
| `ethanolpowergenerator` | 20 | 0 (→ 1) | 400 | output only (no `power_in`) |

### 6.2 Charging (power-in)

Current consumption for the power-in:

- charge ≥ effective capacity → set charge := effective capacity; draw 0;
- else condition ≤ 0 → 0;
- else: target := recharge speed (or (recharge speed ÷ max)² × max if exponential);
  missing := effective capacity − charge; if missing < 1 → target × missing (linear
  taper over the last kW·min); draw := clamp(target, 0, max recharge speed).

When the power-in's grid is resolved: charge += draw × voltage ÷ 60 × step × efficiency
(clamped by the setter), evaluated left to right, where voltage = the battery's voltage
(its power-in grid voltage, §4.2) and step = 0.016666668. **Overvoltage charges faster**
(a grid at voltage 2 delivers twice the requested energy); undervoltage slower.

### 6.3 Providing (power-out)

- Current consumption for the power-out: set current output := 0; return −1 if charge >
  0 (a source), else 0. The battery does not check its condition here (a broken battery
  has no grid anyway).
- **Range** for the power-out (zero range if output is disabled): r := previous-charge ÷
  effective capacity; max := max(r × 10, 0) × max output if r < 0.1, else max output;
  max := min(max, previous-charge × 60 ÷ step) (the power that would empty it in one
  tick, = previous-charge × 3600); range (0, max).
- **Output** (0 if output disabled; 0 unless the connection is the power-out and the
  group maximum > 0): current output := xclamp((load − power) ÷ group max, 0, 1) × own
  max (own max recomputed as above). So all batteries of a grid share the deficit left by
  higher priorities in proportion to their maxima, and together never exceed it.
- When the power-out's grid is resolved (or after solo resolution): charge :=
  clamp(charge − current output ÷ 60 × step, 0, effective capacity); previous-charge :=
  charge.

Previous-charge is initialised to the charge **from the prefab** when the component is
constructed and is not updated by loading the instance's saved charge (derived;
UNVERIFIED, see the power trace in §15). A
battery loaded with charge therefore reports range 0 and provides nothing in the first
solve after loading, and works from the second.

### 6.4 Charge vs provide

A battery always does both at once: the power-in draws at the selected rate whenever it
is not full; the power-out offers power whenever charge > 0. Providing has the lowest
priority, so a battery only covers what reactors and relays leave. With both connections
on one grid (a loop) it charges from and discharges into the same grid, losing
(1 − efficiency) of the cycled energy; nothing prevents this.

### 6.5 Battery update (item loop)

Each tick while active and not broken:

1. **[server]** if |charge − last sent charge| ÷ effective capacity > 0.05 → network
   event (§13), last sent := charge (also tracked on other machines).
2. Without connections: stop.
3. Refresh effective capacity; mark "running" (later recharge-rate changes count as "set
   by someone" for the AI).
4. If charge > 0: apply OnActive effects (not voltage-gated).
5. Signals (§12): `power_value_out`, `load_value_out`, `charge`, `charge_%`,
   `charge_rate`.

Signal inputs: `set_rate` (float, invariant culture; NaN/∞ ignored): rate :=
clamp(value ÷ 100, 0, 1) × max recharge speed (then rounded as in §6.1).
`disable_output`: output disabled := value ≠ "0". Signals on power connections are
ignored.

### 6.6 Edge cases

- Full battery: draw 0; if the source keeps pushing (constant sources), its input grid
  goes to voltage 1000 when nothing else loads it.
- Battery wired output → its own input: same grid; draw and output in one grid; no short
  circuit detection.
- Ethanol generator: max recharge speed clamps to 1 but there is no power-in, so it never
  charges from the grid (it is refuelled by status effects).

## 7. Junction boxes and power transfer

### 7.1 Role in the grid

A junction-box-like component is an ordinary grid member whose `power` connection lets
any number of wires (≤ max wires) meet. Its consumption for any connection is power
consumption + extra load (vanilla consumption 0), **regardless of "active"**; positive →
load on its grid; negative → a priority-0 source whose output is max(−(consumption +
extra load), 0) on its power-out. The value is stored as its **transfer load**. Its
displayed load is its grid's load (relays: own transfer load). Junction boxes still pass
power while inactive (only the signal pass-through cares about "active").

Vanilla: `junctionbox` (tag `junctionbox`, output `power`, Repairable, overloadable),
`powerdistributor` (tag `junctionbox`, §9), docking ports (`<PowerTransfer
CanBeOverloaded="false" FireProbability="0.0"/>`, tag `dock`, output `power` max 6
wires), `junctionbox_tutorial`.

| Attribute | Default | Saved | Meaning |
|---|---|---|---|
| `CanBeOverloaded` | true | yes (editable) | Overvoltage can damage it. |
| `OverloadVoltage` | 2.0 | yes (editable, min 1) | Voltage above which it is overloaded. |
| `FireProbability` | 0.15 | yes (editable, 0…1) | Fire chance when it breaks from overvoltage. |
| `ZapSoundTag` | "zap" | no | Client sound. |
| `Overload` | false | no | Current overload flag (for status-effect conditionals). |

### 7.2 Extra load

A value set from outside (vanilla: ballast flora draining power sets it on the junction
box it grows on). Setting it records the game time. In the junction box update, if more
than 1 s has passed since the last set, it moves towards 0 by 1000 kW/s × dt (from
either sign, not overshooting). Relays add extra load to their input draw but never
decay it (their update does not run this step; derived).

### 7.3 Overvoltage (junction box update)

Per tick, in the item loop, while not broken (order inside the update: refresh signal
pass-through cache; extra-load decay; stop here if it cannot transfer; if it was broken
before, flag all its connections (repair); OnActive effects (not voltage-gated);
signals §12; overvoltage):

1. Skip unless the item has a repairable component and "can be overloaded".
2. overloaded := voltage > max(overload voltage, 1), **and not** (a game session exists
   and its round duration < 5 s). Voltage = the component's voltage (§4.2): the
   junction box's grid voltage, the distributor's **input** grid voltage. The round
   duration is a single-precision sum of the tick steps, so it is ≥ 5 (5.00001) from
   the **300th** tick of the round on. The flag is stored (`Overload`, read by the
   box's warning-light `<IsActive>` conditionals) every tick of this step, also on
   clients.
3. Stop if not overloaded, or on a multiplayer client (clients never damage; condition
   arrives by network).
4. If the overload cooldown > 0: cooldown −= dt; stop (no draw this tick).
5. Remember the condition c₀. With probability 1 % (one unsynced `Range(0, 1)` draw
   < 0.01): condition := c₀ − (dt × r) × k through the condition setter (`repair.md`
   §1.2, so `Indestructible` and `InvulnerableToDamage` block it, and a crossing to 0
   runs OnBroken inside the write), with r = a second unsynced `Range(10, 500)` draw and
   k = lerp(5, 1, c₀ ÷ max condition) = 5 + (1 − 5) × ratio (damaged boxes break
   faster). Single-precision, in that order.
6. If c₀ > 0 and the condition is now ≤ 0: cooldown := 5 s; then, **in the client build
   in single player only** (multiplayer clients left at step 3, a dedicated server has
   no client part), the zap sound (`ZapSoundTag`) and 10 `spark` particles, which
   consume unsynced draws (one 2-D direction, then per particle a direction and, when
   the particle was created, a size factor); **then** the fire roll: if fire
   probability p > 0 and an unsynced `Range(0, 1)` draw < lerp(p, 0.1 p, current event
   intensity) (intensity 0.5 without an event manager) → a fire source at the item's
   world position (`fire.md` §3.1: refused when the point has no hull or is below the
   hull's water surface). Relays never start fires (§8.5).

Average damage while overloaded: 0.01 × dt × 255 × k per tick, i.e. about 2.55
condition points per second at full condition and up to 5 times that when nearly broken
(derived; random). Mean-rate time from full condition to 0: ln 5 ÷ (2.55 × 0.04) ≈ 15.8 s.

Only junction-box-like items take overvoltage damage: no consumer, battery, reactor or
light has such a rule. Protection: `CanBeOverloaded="false"` (vanilla relay, docking
ports), no `Repairable` component, or a higher `OverloadVoltage`. Vanilla subs may save
their own value: every Humpback junction box saves `OverloadVoltage="1.7"`, so it is
overloaded above 1.7, not 2. The upgrade `increaseovervoltageresistance` (category
`junctionboxes`, i.e. junction boxes and distributors; max level 3) applies
`overloadvoltage` +10 % and `fireprobability` −10 % per level (`upgrades.md`); the
engineer talent that grants one level of it after 50 completed electrical repairs is the
only talent that touches overvoltage.

Worked examples (f32, dt = 0.016666668, max condition 100), given the draws:
- condition 100, hit with r = 255: k = 1, damage 4.25 → **95.75**;
- condition 50, r = 255: k = 3, damage 12.75 → **37.25**;
- condition 100, r = 10: damage 0.16666667 → **99.833336**;
- condition 10, r = 500: k = 4.6, damage 38.333336 → clamped to **0** → cooldown 5 s,
  fire chance lerp(0.15, 0.015, 0.5) = **0.0825** (0.15 at intensity 0, 0.015000001 at
  intensity 1).
- Grid voltage exactly 2.0 with the default `OverloadVoltage` 2 → not overloaded (strict);
  2.0001 → overloaded. Humpback box at voltage 1.7 → not; 1.71 → overloaded.
- Tick 299 of a round at voltage 3 → not overloaded (round duration 4.9833); tick 300 →
  overloaded.

### 7.4 Broken (condition 0)

The broken update clears the overload flag and, the first time: zeroes transfer load and
current consumption, flags all its power connections (§3.5), refreshes the pass-through
caches of all junction boxes it was connected to and its own, and remembers it is
broken. Being broken makes all its links invalid (§3.1), so the box is a cut and its
voltage reads 0 (rule 4 of §4.2).

### 7.5 Signal pass-through cache (only as far as power uses it)

Junction boxes forward signals between their `signal_*` connections and everything
reachable through chains of junction boxes; for this they keep, per connection, the set
of connections reachable through wires and through other active, transferring,
unbroken junction-box-like items. The cache is refreshed lazily in their update. Power
uses it only to widen the "flag as changed" set (§3.5). The forwarding itself belongs to
the signal spec.

### 7.6 Hooks

- Deterioration: a junction box counts as "in use" while its voltage > 0.1.
- EMP (§11): damages it if vulnerable and repairable.
- The overload flag drives the junction box's two lights through their `<IsActive>`
  component conditionals (`overload="eq False"` / `"eq True"`, content), not through
  status effects.
- **Water** (content, `status-effects.md` §3.2 "item in water"): `junctionbox`,
  `junctionbox_tutorial` and `powerdistributor` carry `InWater` `condition="-0.25"` with
  `<Conditional voltage="gt 0.1"/>` on the power-transfer component. The conditional
  passes when **any** property object of the item (the item and all its components)
  has a voltage > 0.1: the transfer component (and the box's lights) read the grid
  voltage (distributor: input grid). Consequences of §4.2: a box on a grid without any
  supply reads 0 and is safe; a box with **no wires** on `power` has no grid and reads
  **1** (rule 5, consumption 0), so a flooded unwired box still corrodes; a broken box
  runs no `InWater` effects at all (condition > 0 required). Rate: −0.25 × dt per tick
  (−0.004166667), 100 → 0 in **24 004** ticks (400.07 s) when submerged and powered the
  whole time; the write goes through the condition setter (OnBroken at 0, not
  OnDamaged).

### 7.7 Worked example: the Humpback main grid (install data, derived)

`Content/Submarines/Humpback.sub`: all twelve `junctionbox` items (ids 361–372) are wired
into **one** grid (the `power` connections are chained through 370, 371, 368 and 369),
each with `OverloadVoltage="1.7"`, `FireProbability="0.15"`. On that grid: the reactor's
`power_out` (`MaxPowerOutput="3100"`, priority 1), the four batteries' `power_in` and
`power_out` (capacity 500, full, recharge speed 0 → draw 0, output 0 while the reactor
covers the load), both supercapacitors' `power_in` (full → 0; 400 kW each while
recharging after a shot), the docking hatch's `power` (consumption 0) and the
consumers below. Steady loads (kW) at full condition with the sub idle and dry:

| Consumer | Load |
|---|---|
| `oxygenerator` 541 | 1000 |
| `statusmonitor` 255 (mini map 100 + light 5) | 105 |
| `navterminal` 254 (two lights 5 + 5, steering 10, passive sonar 100 × 0.1) | 30 |
| `searchlight` 478 (light 50; the turret draws nothing) | 50 |
| six lights on the boxes (350, 351, 320, 323, 324, 319) | 30 |
| lights of `fabricator` (2 × 5), `deconstructor`, `medicalfabricator` (5 each) | 20 |
| relay 354 input (its output grid: two shelves 30, two lockers 10, relay 357 → lights 295 and 322) | ≈ 90 |
| relay 356 input (two shelves, two lockers, relay 355 → two shelves, two lockers, light 321) | ≈ 165 |
| **idle total** | **1490** |
| `largeengine` 475 (`PowerConsumption="1000"`, × (\|force\| ÷ 100)^1.5) | 0 … 1000 |
| ballast `pump` 404, 405 (300 × \|flow\| ÷ 100 each) | 0 … 600 |
| bilge `smallpump` 406–408 (60 each, active only while their water detector reports water) | 0 … 180 |
| fabricators/deconstructor while working (500 each) | 0 … 1500 |

The relays are `canbeoverloaded="false"` and only pass the voltage on (§8.3).

With one reactor its output is clamp(load, min, max) (§10.2): min = 3100 ×
clamp(min((t − tol) ÷ 100, T ÷ 50), 0, 1). The voltage exceeds 1 only when min > load,
and the boxes are overloaded when min ÷ load > 1.7:

- **Automatic control, steady load**: t follows the load (C ≈ load ÷ 31), min ≈ load −
  31 (tol 1) → voltage 1. No overload, ever, in steady running.
- **Manual turbine, idle load 1490, temperature ≥ 50**: min = 31 × (t − 1) (t outside
  the optimal band, tol 1) → overloaded for t > 82.71 (t 83 → 1.706, t 90 → 1.852,
  t 100 → 2.060). With the engine at full (load 2490) the maximum is 3069 ÷ 2490 = 1.233:
  no overload is possible. Once overloaded, every box takes the §7.3 damage
  independently (≈ 2.55/s each at full condition, mean ≈ 15.8 s to break); the first box
  that breaks cuts the grid (§7.4), and what is left can go far higher (box 362 breaking
  drops the oxygen generator: 3069 ÷ 490 = 6.3) or lose the reactor (box 372).
- **Automatic control, sudden load drop** (f32 simulation of `reactor.md` §4.2–4.4 with
  speed 2, no operator, T ≥ 50): from 3090 (engine and both ballast pumps at full, t ≈
  99.7) to idle 1490: t* falls only 2 points/s, so the boxes are overloaded for **570
  ticks (9.5 s)** starting with the first tick (voltage 2.05 at first). Mean-rate loss
  per box over that time ≈ 41 condition (100 → ≈ 59); breaks are possible but not
  expected. From 2490 (engine only) to 1490, or from 3090 to 2090: never above 1.7.

Flooded devices on the same sub (water depth above the item's centre, hull height 208 or
256 px; times from full condition while submerged): junction boxes need ≈ 52.7 % of their
hull's height (electrical room: 57.2 %) and break after 400.07 s if powered; batteries
(electrical room, 18.5 %) 200 s; supercapacitors (command room, 14.5 %) 200 s; loaders
(34 %) 400 s; fabricator, deconstructor, medical fabricator, nav terminal 200 s; the
large engine 100 s; the reactor stops at 9.993959 (10 801 ticks) and never breaks. Pumps,
the oxygen generator, lights and monitors take no water damage.

## 8. Relays

### 8.1 State and attributes

| Attribute / state | Default | Saved | Meaning |
|---|---|---|---|
| `MaxPower` | 1000 | yes (editable) | Maximum power through the relay (kW); ≥ 0. Setting it resets the buffer to 2 × max power. |
| `IsOn` | true | yes (always instance value) | Off → no output, signals not forwarded; turning off zeroes current consumption. |
| `CanBeOverloaded`, `OverloadVoltage`, `FireProbability` | as §7.1 | yes | Vanilla relay item: `canbeoverloaded="false"`, `vulnerabletoemp="false"`. |
| buffer | 2 × max power | no | Internal load buffer (kW). |
| previous voltage | 0 | no | Input voltage remembered from the last completed tick. |
| previous internal load | 0 | no | Smoothing memory of the input draw. |
| previous external load | 0 | no | Output grid load seen in the last output computation. |
| pending | none | no | "One side resolved this tick" marker with a stored voltage and buffer difference. |

Connections: `power_in` (power-in), `power_out` (power-out, priority 3). Missing pair
partners (`power_in`/`power_out`, `signal_inN`/`signal_outN`) are content errors.

### 8.2 Input draw (current consumption for `power_in`)

Broken (remembered broken flag from §7.4) → 0 for both connections. Otherwise, with
M = max power and b = buffer:

- b ≤ M → draw = M (previous internal load unchanged);
- b > M → raw := xclamp(b × b × k₁ − 2 × b + k₂, 0.001, M) with k₁ = 1 ÷ (3M) and
  k₂ = 8M ÷ 3 (both precomputed in float when M is set, evaluated in that order);
  draw := xclamp((raw + previous internal load × 0.1) ÷ 1.1, 0.001, M); previous
  internal load := draw.
- Then draw += extra load.

The polynomial equals (b − 3M)² ÷ (3M) − M ÷ 3: M at b = M, falling to 0 (→ 0.001) at
b = 2M. A full buffer draws almost nothing; an emptying buffer draws up to M. The
relay's `power_out` reports −1 (a source) whenever not broken, on or off.

### 8.3 Output (`power_out`)

"Can output" := on, both connections have grids, buffer > 0, and the two grids differ
(same grid = short circuit → no output).

- **Range**: if it can output: b' := min(buffer, M); limit := min(M, load) × previous
  voltage; if previous voltage < 1, limit := limit × previous voltage (squared
  undervoltage, so other relays in the group can take over); range (0, min(limit, b')).
  Otherwise (0, 0).
- **Output** given (power so far, group range, load): if it can output: b' and
  limit' := min(M, load) × previous voltage (**without** the extra factor); max out :=
  min(limit', b'). If max out < 0 → transfer load := 0, output 0. Else previous external
  load := load; transfer load := xclamp((load × previous voltage − power) ÷ xmax(group
  max, 10⁻²⁰) × (−max out), −max out, 0); output := −transfer load. If it cannot output:
  transfer load := 0, output 0.

So a relay delivers load × previous voltage minus what higher priorities supplied, shared
among the relays of the group by their range maxima, limited by M and its buffer: it
**reproduces the input grid's voltage on the output grid one tick later** (over- and
undervoltage both pass through).

### 8.4 Buffer update (grid resolved)

- Input side resolved (only if the input has a grid): add := input voltage × (current
  consumption − extra load); if input voltage > 1, add := previous voltage × (current
  consumption − extra load) instead; add := min(add, M).
- Output side resolved: add := transfer load (≤ 0).
- If no side is pending: store "pending" with the voltage (input side: input voltage;
  output side: the marker value −1) and the add as buffer difference.
- If one is pending: apply the update with (this side's add, voltage = input side's
  voltage — the stored one if the input was first, the current input grid voltage if the
  input is second):
  1. limit := 2M; if it can output and the input grid voltage > 2: limit := min(limit,
     3M − √((3 × previous external load + M) × M)) (the buffer level at which the draw
     formula gives exactly the external load; prevents oscillation under heavy
     overvoltage).
  2. buffer := clamp(buffer + stored difference + add, 0, limit).
  3. If voltage > 1: voltage := max(voltage − 0.0005, 1) (slow decay of passed-on
     overvoltage, helps loops settle).
  4. previous voltage := voltage; clear pending.

Both orders give the same result (buffer += input add + output add; previous voltage :=
this tick's input voltage, decayed), so grid order does not matter (§4.8).

### 8.5 Update (item loop) and switching

Each tick while not broken: refresh the signal pass-through cache; signals `state_out`
("1"/"0"), `power_value_out` = round(−transfer load), `load_value_out` = round(output
grid load, 0 without grid); if it was broken before, flag all connections; OnActive
effects (not voltage-gated); if voltage (= its **input** grid voltage) > overload voltage
(strict, no max with 1, no randomness, no start-of-round grace, no cooldown), "can be
overloaded" and it has a repairable component → condition := 0 at once through the
condition setter (OnBroken runs inside the write; no fire, no zap). On a multiplayer
client the check runs too, but the setter ignores non-network writes there
(`repair.md` §1.2), so only the server's condition update breaks the relay on clients.
Vanilla: the `relaycomponent` item has `canbeoverloaded="false"` (immune); only content
that saves `canbeoverloaded="True"` on a relay with a `Repairable` can break this way
(the alien pump assemblies' relays save it but have no `Repairable`, so they are immune
too). Example: such a relay at input voltage 2.0 with `OverloadVoltage` 2 → intact;
2.0001 → condition 0 in that tick.

Signal inputs: `signal_inN` → forwarded to `signal_outN` while on (the `power_in` →
`power_out` pair is in the same table but signals on power connections are ignored);
`toggle` (value ≠ "0") flips on/off; `set_state` sets on := value ≠ "0". **[client]**
signal-driven switching is ignored on clients (the server's state arrives by event).

### 8.6 Edge cases

- Off relay: no output; the buffer fills by input voltage × draw per tick until 2M;
  the draw then sits at 0.001 kW (an off relay is a 0.001 kW load).
- Output unwired: solo resolution every tick (pending set, then the input side applies
  the update) → buffer fills as when off.
- Input without grid but output on a grid: only the output side is resolved each tick,
  so the pending marker alternates; on every second tick the update runs with voltage
  −1 and **previous voltage becomes −1** (derived; UNVERIFIED). It cannot output meanwhile; on
  reconnection the first tick may see −1 (output 0, but range may be positive because
  the squared factor makes it positive). Reproduce.
- Max power 0: buffer = 0 ≤ M, so the draw is M = 0 (plus extra load) and it can never
  output (buffer not > 0); k₁ = ∞ is never used.
- Short circuit (output wired back into the input grid): no output, draw continues.

## 9. Power distributor

`powerdistributor`: junction-box-like, tag `junctionbox`, input `power_in`, outputs
`power_out_0…7` (each `ispower`, 1 wire, priority 3), inputs `set_supply_ratio_0…7`,
outputs `supply_ratio_out_0…7`, `power_value_out`, `load_value_out`; overloadable,
vulnerable to EMP.

- One **power group** per power-out (in power-out order) with a name (default the text
  "group N", 1-based; saved) and a supply ratio in [0, 1] rounded to steps of 0.05
  (default 1; saved). Ratio-in/out connections are paired by index among the
  `set_supply_ratio*` inputs and `supply_ratio_out*` outputs.
- Group load := its output grid's load as seen in the last output computation (0 when
  the output has no grid); modified load := load × ratio.
- **Input draw** (power-in): broken → 0; else Σ over groups whose output grid is not the
  input grid of modified load, + extra load. Uses group loads from the previous tick.
- Power-outs report −1 (sources). Range: none (0, 0) — it does not take part in the
  group sharing and ignores power already on the grid.
- **Output** for a group's connection: group load := this tick's grid load; output :=
  0 if broken, the input has no grid, or the output is on the input grid; else
  max(modified load × voltage, 0) with voltage = its input grid voltage (§4.2), which is
  this or last tick's value depending on grid order (§4.8).
- Update: as a junction box (§7.3, overvoltage against its input grid voltage); signals:
  `power_value_out` = round(input grid power, 0 without grid), `load_value_out` =
  round(its current input draw, recomputed at that moment), each `supply_ratio_out_N` =
  round(ratio × 100) every tick. Input `set_supply_ratio_N`: float (invariant) → ratio :=
  value ÷ 100 (NaN/∞ ignored).
- Saved as child elements `<PowerGroup name="…" ratio="…"/>` of the component element in
  group order; on load they are matched by index after the item has loaded. Network:
  name changes (≤ 32 characters) and ratio changes (integer step 0…20) per group.

## 10. Reactor: power output side

The reactor's temperature, fission, turbine, fuel, auto-control, meltdown and fire
model is the reactor spec. Here: only what the grid calls and what it hands back.

### 10.1 Inputs from the reactor model (previous tick's values)

turbine output t (0…100), temperature T (0…100), the optimal turbine range and optimal
temperature range (open intervals, computed in the reactor's update), power on, max
power output (`MaxPowerOutput`, default 10000; vanilla `reactor1` 5000, outpost override
8000) × talent multiplier "reactor max output" = P.

### 10.2 Range and output

- Consumption: −1 for any power **output** connection, 0 otherwise (so the reactor's
  `power_out`, priority 1, is a source every tick, even broken — but then it has no
  grid).
- **Range**: tolerance := 3 if t is inside the optimal turbine range **and** T inside
  the optimal temperature range, else 1. f := min(T ÷ 50, 1). min := P × clamp(min((t −
  tolerance) ÷ 100, f), 0, 1); max := P × min((t + tolerance) ÷ 100, f). The reactor
  remembers min and max as its own update range. Reactor maximum := P if power on, else
  max. Range (min, max, reactor maximum).
- **Output** given (power so far, group range (gmin, gmax, gR), load):
  1. left := xmax(load − power, 0); expected := xclamp(left, gmin, gmax).
  2. ratio := xmax((left − gmin) ÷ (gmax − gmin), 0); if ratio is ±∞ → 0. (0 ÷ 0 = NaN
     → `xmax` gives 0.)
  3. output := xclamp(ratio × (own max − own min) + own min, own min, own max).
  4. share := left. If P ≠ gR (several reactors, **or a single reactor that is powered
     off**, since then gR = its max): ideal := P ÷ gR × left; adjust := xclamp((ratio −
     0.5) × 25 + ideal − (t ÷ 100 × P), −P ÷ 100, P ÷ 100); share := xclamp(left −
     (expected − output) + adjust, 0, left).
  5. If share is negative (sign bit) → 0. The reactor stores share as its **load**
     (saved as `Load`) and current consumption := −output; returns output.
- A cold reactor (T = 0) has range (0, 0): ratio = ∞ or NaN → 0 → output = 0.

### 10.3 What the reactor model does with it (hook)

The reactor update reads its stored load to follow demand: its "correct turbine output"
moves towards load ÷ P × 100 (rate-limited) and automatic control raises fission when
−current consumption < load. Signals `power_value_out` = truncate(−current
consumption), `load_value_out` = truncate(load) (truncation, not rounding). Broken
update: current consumption := 0. In the first 5 s of a round an automatic reactor not
run by a player is adjusted rapidly to avoid start-up overvoltage (reactor spec).

## 11. Hooks to other systems

| System | Power fields it touches | Rule (numbers here; mechanics in the other spec) |
|---|---|---|
| EMP explosions (explosion spec) | first powered component's `VulnerableToEMP`; condition; light flicker; battery charge | For each item within range whose first powered component is vulnerable: if repairable, condition −= max condition × EMP strength × distance factor; its first light component flickers for min(strength × factor × 10, 10) s; its first battery component loses effective capacity × strength × factor charge. An item whose first powered component is **not** vulnerable gets nothing at all (no damage, flicker or drain): vanilla `reactor1` (its `Reactor` comes first, `vulnerabletoemp="false"`) and `relaycomponent` are immune. Distance factor = 1 − distance ÷ range with falloff, else 1. Vanilla reactor meltdown EMP strength 1.25. |
| Deterioration (repair spec) | "in use" predicates | Full list in `repair.md` §4.1. Plain powered: has power (voltage ≥ min voltage). Pump: \|target flow %\| > 1 and active and has power. Engine: \|target force\| > 1 (no power needed). Oxygen generator: current flow > 0.1. Junction box, distributor, docking port: voltage > 0.1. Battery: \|current consumption\| > 0.1 or \|current output\| > 0.1. Reactor: temperature > 0.1. Lights, fabricators, deconstructors: never. |
| Repair tinkering (repair spec) | powered by tinkering | Sets it on every powered component of the item except batteries while tinkering (if the repairable allows it): voltage reads 1, input load 0. |
| Repair threshold (repair spec) | consumption | × lerp(1.5, 1, condition ratio) for engines, pumps, fabricators, oxygen generators below the threshold. |
| Status effects (status effect spec) | any saved property, e.g. `Voltage`, `CurrPowerConsumption`, `Charge`, `RechargeSpeed`, `IsActive`, `PowerConsumption` | Writes go through the same setters and clamps. Conditionals read `Voltage`, `RelativeVoltage`, `CurrPowerConsumption`, `Overload`, `Charge`… |
| Ballast flora (`ballast-flora.md` §9.1) | junction box extra load; battery charge | Sets extra load to its drain (lerp 750 → 100 kW over a 10-s cycle in vanilla) every tick, so it never decays while claimed (§7.2); claimed batteries lose min(max output, drain × dt × 0.1) charge per tick. |
| Talents (talent spec) | effective capacity, reactor max output, fuel consumption | Multiplicative item stats. |
| Item condition (`game-loop.md` §3.4) | grid membership | Flags at 0 crossings (§3.5). |
| AI (AI spec) | battery recharge rate | Bots set 50 % rate ("charge") or 0 unless a player tuned it. |

## 12. Power signals

All are sent from the component's update in the item loop (after the solve), every tick
while the component is active and the item not broken, unless stated.

| Component | Output | Value |
|---|---|---|
| Battery | `power_value_out` | round(current output) |
| Battery | `load_value_out` | round(load of the power-out's grid), 0 without grid |
| Battery | `charge` | round(charge) |
| Battery | `charge_%` | round(charge ÷ effective capacity × 100) |
| Battery | `charge_rate` | round(recharge speed ÷ max recharge speed × 100) |
| Junction box | `power_value_out` | power-out grid's power; without grid −transfer load if that is negative (a source), else 0 |
| Junction box | `load_value_out` | power-out grid's load; without grid: extra load (0 if a source) |
| Relay | `power_value_out`, `load_value_out`, `state_out` | §8.5 |
| Distributor | `power_value_out`, `load_value_out`, `supply_ratio_out_N` | §9 |
| Reactor | `power_value_out`, `load_value_out` | §10.3 (truncated); also `temperature_out`, `fuel_out`, `fuel_percentage_left`, `meltdown_warning` (reactor spec) |

Junction box quirk: the two strings are cached; a new string is made only when
truncate(reading) differs from the stored integer (or no string exists yet), and the
stored integer is round(reading). So a reading that rises from 10.4 to 10.7 keeps
sending "10" (hysteresis); reproduce. Integer formatting: invariant decimal, "-" for
negatives.

## 13. Save and network state

### 13.1 Saved (sub and save files, item component elements)

Saveable properties are written when they differ from their declared default, editable
ones always (`submarine-format.md` §3.3.2 for the element rules). Attribute names as
written by the game (read case-insensitively):

| Component element | Attributes |
|---|---|
| any powered (`Powered`, `LightComponent`, `Pump`, …) | `MinVoltage`, `PowerConsumption`, `VulnerableToEMP` (always); `IsActive`, `CurrPowerConsumption`, `Voltage` (if ≠ default) |
| `PowerContainer` | `MaxOutPut`, `Capacity`, `Charge`, `MaxRechargeSpeed`, `RechargeSpeed`, `Efficiency`, `FlipIndicator` (always); `IndicatorPosition`, `IndicatorSize`, `IsHorizontal`, `ExponentialRechargeSpeed` (if ≠ default) |
| `PowerTransfer` (and subtypes) | `CanBeOverloaded`, `OverloadVoltage`, `FireProbability` |
| `RelayComponent` | + `MaxPower`, `IsOn` |
| `PowerDistributor` | + child `PowerGroup` elements (`name`, `ratio`) |
| `Reactor` | `PowerOn`, `AutoTemp`, `AvailableFuel`, `Load`, `MaxPowerOutput`, `FuelConsumptionRate`, `Temperature`, `FissionRate`, `TurbineOutput`, `TargetFissionRate`, `TargetTurbineOutput`, `CorrectTurbineOutput`, … (reactor spec) |

Example of a vanilla-saved relay (`Content/Items/Assemblies/BackupPowerSetup.xml`):
`MaxPower="1000" IsOn="True" CanBeOverloaded="False" OverloadVoltage="2"
FireProbability="0.15" IsActive="True" MinVoltage="0" PowerConsumption="0" Voltage="1"
VulnerableToEMP="False"`.

Not saved: grids, grid ids, the changed set, relay buffer/previous voltage (reset to
2 × max power and 0 on load), battery previous-charge (§6.3), junction box overload
flag, cooldown and extra load. A loaded `Voltage` only seeds the stored fallback voltage
(it decays unless a grid supplies a value). Loading `Charge` clamps to the effective
capacity in effect when the attribute is applied (attribute order; talent multipliers
may not be known yet; UNVERIFIED).

### 13.2 Synchronised

Grids, voltages, loads and outputs are **never** sent; each machine computes them. Sent:

| What | Direction | Encoding |
|---|---|---|
| Battery | server → client | recharge rate as integer 0…10 (rate ÷ max × 10, truncated), charge ratio as ranged float 0…1 in 8 bits. Sent when a client or a bot changes the rate and when charge moved > 5 % of capacity since the last send (rate changes by signal are not sent; clients compute them locally from the same signal). Clients apply the charge ratio × effective capacity (possibly delayed while they are correcting). |
| Battery | client → server | recharge rate integer 0…10; server applies if the client may access the item, logs, and echoes an event. |
| Relay | server → client | on/off bit, on every state change. |
| Distributor | both | group index + name or ratio step (§9). |
| Reactor | both | reactor spec (auto, power on, temperature, targets, skill, boost). |
| Item condition | server → client | `game-loop.md` §3.4 / §9.2: drives breakage, hence grid splits, on clients. |

Wire connections are synchronised through the connection panel (signal/wiring spec).
Because power is simulated locally, client voltages can differ transiently from the
server's (unsynced grid order is irrelevant except §4.8).

## 14. Constants

| Constant | Value | Origin |
|---|---|---|
| Solve interval | every tick (interval mechanism disabled) | `Powered.cs` |
| Constant step | 1/60 as float (0.016666668) | `Powered.cs` (from the timing step) |
| Voltage cap | 1000 | `Powered.cs` |
| Load floor in voltage | 10⁻¹⁰ | `Powered.cs` |
| Voltage decay | dt per tick (1 per second) | `Powered.cs` |
| Priorities | default 0, reactor 1, relay 3, battery 5 | `Powered.cs` |
| Max overvoltage factor | 2 | `Powered.cs` |
| Default min voltage | 0.5 | `Powered.cs` |
| Battery defaults | capacity 10, max output 10, max recharge 10, efficiency 0.95 | `PowerContainer.cs` |
| Battery low-charge zone | < 10 % of capacity → output × charge ratio × 10 | `PowerContainer.cs` |
| Recharge rate step | max(10 % of max, 1) | `PowerContainer.cs` |
| Battery network threshold | 5 % of capacity | `PowerContainer.cs` |
| AI recharge target | 50 % | `PowerContainer.cs` |
| Junction box overload voltage | 2 (min 1) | `PowerTransfer.cs` |
| Fire probability | 0.15; × 0.1 at full event intensity | `PowerTransfer.cs` |
| Overload damage chance | 1 % per tick; damage dt × [10, 500) × lerp(5, 1, condition ratio) | `PowerTransfer.cs` |
| Overload cooldown | 5 s after breaking | `PowerTransfer.cs` |
| Start-of-round grace | no overload in the first 5 s | `PowerTransfer.cs` |
| Extra load decay | 1000 kW/s after 1 s | `PowerTransfer.cs` |
| Relay max power | 1000 | `RelayComponent.cs` |
| Relay buffer | initial and max 2 × max power; draw floor 0.001; smoothing 0.1 / 1.1 | `RelayComponent.cs` |
| Relay overvoltage clamp | input > 2 → buffer ≤ 3M − √((3 × ext + M) M) | `RelayComponent.cs` |
| Relay voltage decay | 0.0005 per tick above 1 | `RelayComponent.cs` |
| Relay ε | group max floor 10⁻²⁰ | `RelayComponent.cs` |
| Distributor | 8 outputs; ratio step 0.05; name ≤ 32 chars | `PowerDistributor.cs`, `poweritems.xml` |
| Reactor tolerance | 1, or 3 inside both optimal ranges; temperature factor T ÷ 50 | `Reactor.cs` |
| Reactor multi-share gain | 25 × (ratio − 0.5), clamp ± P ÷ 100 | `ReactorBase.cs` |
| Reactor default max output | 10 000 (vanilla 5 000) | `ReactorBase.cs`, `reactor.xml` |

## 15. Test plan

Fixtures are hand-written item XML (our own minimal prefabs, `crates/*/tests/fixtures/`).
Generic test items:

- **SRC** — a junction-box-like component with `PowerConsumption="-100"` and one
  output `power`: a constant 100 kW priority-0 source (output = 100 regardless of load).
- **CONS(x)** — a plain powered component `isactive="true" powerconsumption="x"` with
  an input `power_in` (min voltage 0.5 by default).
- **JB** — tag `junctionbox`, junction-box-like, output `power`, with a repairable
  component.
- **BAT(cap, rate, out)** — battery component, `power_in`, `power_out`.
- **RELAY** — relay component, `power_in`, `power_out`, max power 1000.

Creation order = order in the test list; wires connect after creation. Expected values
below were computed in single precision following this spec (derived; confirm with the
parity traces).

1. **One source, two consumers.** SRC → JB → CONS(50), CONS(30).
   Tick 1: full rebuild, one grid {SRC.power, JB.power, both inputs} (order per §3.2);
   load 80, power 100, voltage 1.25; both consumers apply OnActive. Turn CONS(30) off
   (inactive) → next tick voltage 2.0: JB **not** overloaded (2 > 2 is false). Then set
   CONS(50) to 40 → 2.5: JB overloaded after the first 5 s of the round; with an
   injected RNG returning < 0.01, condition drops by dt × draw × lerp(5, 1, ratio); when
   it reaches 0 the grid splits next tick into nothing (all links through JB invalid):
   consumers have no grid, voltage decays 1/s from 2.5.
   Also: a CONS(50) with `MinVoltage="0.625"` at voltage 0.625 has power (≥) but does
   **not** apply OnActive (>).
2. **Battery charging.** SRC → BAT(cap 10, max recharge 100, rate 100, efficiency
   0.95), output unwired, charge 0. Per tick draw 100, voltage 1, charge +0.02638889:
   tick 1 → 0.02638889, tick 2 → 0.05277778, tick 60 → 1.5833331, tick 342 →
   9.0250435. Tick 343: missing < 1 → draw 97.49565, voltage 1.0256867 (constant source
   overvolts), charge 9.051433; from here each tick adds exactly 100 × 0.95 ÷ 3600
   because draw × voltage = 100. Tick 379 → 10.0 (full, draw 2.494812 at voltage
   40.08318); tick 380 on: draw 0, voltage 1000.
3. **Battery discharging.** BAT(cap 100, out 60) with charge 100 (also in the prefab, so
   previous-charge = 100) → CONS(30). Range (0, 60), output 30, voltage 1, charge
   99.99167 after tick 1, 99.98334 after tick 2, 99.50012 after tick 60. Variant with
   charge only in the instance element: tick 1 output 0 (voltage 0), tick 2 output 30.
   Low charge: charge 5 (5 %) → max output 60 × 0.5 = 30; charge 2 → 12 → voltage 0.4.
4. **Two grids joined by a relay (battery-fed).** BAT(cap 1000, out 1000, charge 1000
   also in prefab) → RELAY → CONS(50). Expected (input draw, relay output, buffer):
   tick 1: 0.001, 0 (previous voltage 0), 2000; tick 2: 0.001, 50, 1950.001; tick 3:
   31.060104, 50, 1931.0610; tick 4: 46.045193, 50, 1927.1062; tick 5: 49.974056, 50,
   1927.0802; converging to draw 50 at buffer ≈ 1927.62 (= 3000 − √1 150 000). Input
   and output voltage 1 from tick 2 on.
5. **Relay passes overvoltage.** SRC (100) → RELAY → CONS(50). Tick 1: draw 0.001,
   input voltage 1000, output 0, buffer clamped to 1927.62 (input > 2), previous voltage
   999.9995. Tick 2: draw 45.4546, input 2.2, output 1000 (capped by M), output voltage
   20. Tick 3: draw 49.5868, output 109.9748, output voltage 2.1995. Settles at input ≈
   output ≈ 2.0 by tick ~8.
6. **Priorities.** Reactor model stubbed to range (0, 1000, P) + BAT + RELAY sources on
   one grid with load 300: reactor supplies first, relay group sees power so far, battery
   gives the rest; check group sums and that all components in a group see the same
   "power so far".
7. **Grid building.** Two CONS inputs wired directly → no grid; via JB → one grid; two
   SRC-like outputs wired directly → none; output → input direct → one grid. Battery
   with in and out on one JB → one grid with both connections; relay wired output →
   own input grid → no output (short circuit). Breaking an item mid-path splits; repair
   rejoins; only changed connections rebuild (other grids keep their identity and slot).
8. **Registry order.** A scripted sequence of breaks/repairs reproduces the .NET slot
   order (LIFO reuse) — compare with the distributor fixture: a distributor whose input
   grid voltage changes in tick N delivers that tick's voltage only when the input grid
   precedes the output grid.
9. **NaN/edge.** Grid with load 0 and power 100 → 1000; cold reactor (range 0, 0) →
   output 0, no NaN; signals: junction box hysteresis 10.4 → 10.7 keeps "10".
10. **Overvoltage damage** (§7.3) with an injected unsynced stream: the four f32
    examples; tick 299 vs 300 grace; cooldown 5 s after the break (no draws while it
    counts down); an `Indestructible` or `InvulnerableToDamage` box keeps its condition;
    a box at `OverloadVoltage` 1.7 overloads at 1.71; a relay with
    `canbeoverloaded="True"` and a `Repairable` goes to 0 at input 2.0001, without a fire
    request; the box's OnBroken effects run before the fire roll.
11. **Junction box in water** (§7.6): submerged, powered grid → −0.004166667 per tick,
    0 after 24 004 ticks; on a grid without supply → no loss; unwired → loss.
12. **Humpback** (§7.7, `#[ignore]`, install): grid membership of the twelve boxes; idle
    load 1490 ± the relay smoothing; manual turbine 100 at T ≥ 50 → voltage ≈ 2.06 and
    `Overload` set on all twelve boxes from tick 300.

Parity checks against the original (`crates/abyssal-parity`, `#[ignore]`, need
`ABYSSAL_GAME_DIR`):

- **Power trace**: a vanilla sub (e.g. a small shuttle) and our fixture subs loaded in
  the original with a probe that logs, per tick for 600 ticks: every grid (as the
  ordered list of its connections' item ids), its load, power and voltage, every
  source's output, battery charges and relay buffers (via debug console/reflection in a
  modded build or a Lua probe). Compare with Abyssal tick by tick (bit-exact where no
  randomness is involved; the junction box damage path uses the unsynced generator, so
  compare it only with damage disabled).
- **Rebuild trace**: wire/unwire and break/repair scripted at fixed ticks; compare grid
  memberships and enumeration order.
- **Save round trip**: a sub with batteries, relays, a distributor; save in the original
  and in Abyssal; attributes of §13.1 equal (order may differ), and charge/rate survive.

## Open questions / UNVERIFIED

- Dangling grid references after incremental rebuilds (§3.4): whether reachable in play;
  check with the rebuild trace (break a junction box whose neighbours are also cut).
- Battery previous-charge after loading a save (§6.3): confirm the first-tick zero
  output with the power trace on a save with charged batteries.
- Relay with input but no output grid / vice versa, previous voltage −1 (§8.6): confirm
  with the power trace.
- Charge clamp at load time vs talent capacity (§13.1): load a save with a talent-boosted
  battery charged above base capacity.
- Extra attributes on vanilla batteries (`rechargeadjustspeed`, warning indicators):
  confirm they belong to the client UI part and do not affect the simulation.
- Whether the shipped 1.15.40.0 build differs from the reference commit here: compare
  the power trace.

## 16. Implementation status (Abyssal)

Machines audit fixes (2026-12-20): the repair adjustment tests the percentage of the
default max condition (`PowerItem::default_max_condition`, `View::default_condition_percent`;
lerp still on condition ÷ max); junction-box and relay condition writes honour the item's
Indestructible/Invulnerable flags (`PowerItem::guard`, synced every solve) and are applied
through `repair::set_condition`; the voltage of an item without `power_in` is the f64 mean
of its output grids; `overload` is readable as a property of transfer components, and
component `<IsActive>` conditionals (`conditionals.md` §8.1) switch the junction boxes'
warning lights. Relays never start fires (none requested). Accepted divergence: on a box
breaking from overvoltage the fire roll draws from the unsynced stream before the zap
sparks' draws (the original draws the sparks first); only the unsynced sequence differs.
EMP: `attacks-and-explosions.md` §9.6 (first powered component decides).

Implemented in `crates/abyssal-sim/src/sim/power/` (`mod.rs` resource `PowerNet`,
systems and read-only API; `build.rs` building from records; `device.rs` component
rules; `grid.rs` grids, rebuilds and wiring changes; `solve.rs`; `update.rs` item-loop
part, signals, signal inputs; `math.rs` §1.2 helpers; `slots.rs` slot list with LIFO
reuse). The loader (`submarine.rs`) now keeps each item's connections
(`ConnectionRecord`: name, direction, power flag, max wires, saved wire links with their
end, remapped to runtime ids, wire items only) and its tags (instance `Tags`, else the
prefab's). Item condition is the ECS component `ItemCondition` (prefab `health` is the
max). Tests: `crates/abyssal-sim/tests/power.rs` (hand-written fixtures), unit tests in
the modules, and the ignored install test `every_install_sub_builds_power_grids` in
`tests/real_subs.rs`.

- §1.2 helpers (`xmax`/`xmin`/`xclamp`, NaN-propagating `max`/`min`/`clamp`, half-even
  rounding, sign-bit tests).
- §2.1–2.5: connections, wire sets and recipients with slot reuse, all powered fields
  and XML attributes (prefab element, then construction defaults, then the saved
  element, each in attribute order through the setters, `[Serialize]` parsing rules of
  `xml-reading.md` §4), connection roles and priorities, the content error, grids with
  sequential ids, the registry and the changed set with LIFO slot reuse.
- §3: valid links, flood fill, full and incremental rebuild, dangling references kept.
  §3.5 rows: wire connect/disconnect (`PowerNet::connect_wire` / `disconnect_wire`, with
  the immediate bookkeeping), condition crossings (`Simulation::set_item_condition`,
  plus a per-tick re-read of `ItemCondition` that flags crossings made by writers that
  did not report them), junction-box "active" changes (`PowerNet::set_active`), first
  broken update and first update after repair.
- §4 complete (no round-ending state exists yet, so the solve always runs).
- §5.1 generic consumption for every consumer; §5.2 "has power", relative voltage and
  the OnActive decision as a flag (`Device::on_active`, for the status effect system);
  §5.4 `PowerNet::direct_battery_power`.
- §6 batteries, §7 junction boxes (overvoltage damage with the `Unsynced` stream, fire
  requests in `PowerNet::fires`), §8 relays, §9 distributors, §10.2 reactor range and
  output, §10.3 reactor signals and broken update.
- §12 signals go to the outbox `PowerNet::signals` (cleared at the start of each item
  phase; only for outputs the item has); signal inputs through
  `PowerNet::receive_signal` (`set_rate`, `disable_output`, `toggle`, `set_state`,
  `signal_inN` forwarding, `set_supply_ratio_N`).
- §13.1 loading of the saved attributes (saving is not implemented).
- Client extraction: `SimSnapshot::powered` (per powered component: item id,
  component index, kind, voltage, min voltage, consumption, battery charge/capacity).

Worked numbers of §15 reproduced: §15.2 (every listed tick, 2·10⁻⁶ relative), §15.3
(including the instance-only charge variant and the low-charge zone), §15.4 (ticks 1–5
and convergence to 3000 − √1 150 000), §15.5 (ticks 1–3 and settling at ≈ 2), §15.1 except
Q1, §15.6, §15.7 except Q2, §15.8 LIFO registry reuse, §15.9 voltage edge cases, cold
reactor and junction box hysteresis. Install: all 301 subs build their grids and run
300 ticks with finite voltages (986 live grids, 22 034 powered components, 16 609
wires in total; Dugong 6 grids, Humpback 7, Azimuth 8, R-29 15).

Consumer-specific rules implemented since (`pumps-vents-oxygen.md` status): pump draw = consumption × |flow %| / 100 (0 when inactive or disabled) and the oxygen generator's constant draw, both × the repair factor; a pump's `IsOn` sets "active"; oxygen generators are active at construction.

Not implemented yet: other consumer-specific consumption rules (engine, sonar, …, §5.1)
and lights' flicker/fade, the reactor's temperature/fuel/control model and optimal
ranges (§10.1), status effects (OnActive is only a flag), repair tinkering and
deterioration hooks, EMP (§11), talents (multipliers are 1), saving and network state
(§13), the AI rate rule, "connection's wires cleared", component removal and docking
(§3.5 rows 3, 6, 7), the round-ending skip, and the distributor-order parity fixture of
§15.8.

Added 2026-12-22 (parity audit P9, P13): the fire chance of an overvoltage follows the round's
event intensity (`PowerNet::intensity`), and a broken distributor ignores `set_supply_ratio`.

Assumptions (Abyssal choices where the spec is silent):

1. Powered components are exactly the element names of §2.2 (`Powered`,
   `LightComponent`, `Pump`, `Engine`, `Sonar`, `SonarTransducer`, `Steering`,
   `Fabricator`, `Deconstructor`, `OxygenGenerator`, `MiniMap`, `Turret`,
   `ElectricalDischarger`, `PowerContainer`, `PowerTransfer`, `RelayComponent`,
   `PowerDistributor`, `Reactor`; case-insensitive).
2. Lights: `IsOn` sets "active".
3. Reactor inputs come from the saved `Temperature`, `TurbineOutput` (clamped to 0…100),
   `PowerOn`, `MaxPowerOutput` and `Load`. `PowerOn` defaults to false (vanilla subs save
   `PowerOn="True"`, so false must be the declared default). The optimal ranges are empty
   (tolerance 1). Vanilla subs save no temperature, so their reactors are cold and only
   batteries supply power until the reactor spec is implemented.
4. Component updates and broken updates run only while the component is active and the
   item is not disabled (the item's own active flag is not modelled).
5. Sources registered on a deleted grid are dropped (it is never resolved, so this has no
   effect); loads on deleted grids still accumulate (§3.4).
6. Only power connections enter the changed set; otherwise a flagged signal recipient
   would start a grid in §3.4 step 2.
7. The junction box pass-through set (§7.5) is computed when needed: connections
   reachable through wires, continuing through the same connection of active, unbroken
   junction-box-like items. There is no lazy cache, so it is never stale.
8. Condition setter (`game-loop.md` §3.4): NaN is ignored.
9. Loading links: a wanted wire end that is already taken falls back to the first free
   end; with no free end the link is reported and skipped. An `i` other than 0 or 1
   counts as missing.
10. The battery's power-out charge update also goes through the charge setter (NaN/∞
    ignored).
11. The distributor's "broken" is the remembered broken flag (as for relays); its
    power-outs report −1 even when broken.
12. Overload voltage and fire probability are not clamped when set (the "min 1" and
    "0…1" of §7.1 are taken as editor limits).
13. Round time for the 5 s overload grace: (ticks + 1) × step, and a game session is
    assumed to exist. Abyssal runs as the authority (server/single player): overload
    damage applies.
14. Integer signals use saturating float-to-int conversion (NaN → 0).
15. Event intensity for the fire chance is the 0.5 of "no event manager".

Questions found while implementing (to confirm with the power trace or the reference):

- Q1 (§15.1 vs §3.4): after the junction box breaks, §15.1 says the consumers have no
  grid and their voltage decays. By §3.4 step 2 each consumer input is in the changed
  set, still has a recipient (the broken box) and gets a lone grid (load only, voltage
  0); the source gets a lone grid at voltage 1000. Abyssal follows §3.4.
- Q2 (§15.7 vs §3.3): "two inputs wired directly → no grid", "two outputs → none". By
  §3.3 each of them has a recipient and gets its own lone grid. Abyssal follows §3.3
  (two separate grids); only "a device alone" has none.
- Q3 (§15.3): charge 2 of 100 gives 11.999999 kW (voltage 0.39999998) in single
  precision, not exactly 12.
- Q4 (§8.4): the relay buffer update "buffer + stored difference + add" is evaluated
  left to right, so the two grid orders differ in the last bit; the spec calls them
  equal. Which side's add is the stored one matters for bit-exact parity.
- Q5 (§8.4, §1.2): the relay's buffer limit 3M − √((3e + M)M) becomes negative when the
  previous external load e > 8M/3 under input voltage > 2; a .NET-style clamp with
  min > max throws. Abyssal returns the lower bound (0). What does the original do?
- Q6 (§7.5): what exactly a "pass-through cache entry" contains and how stale it may be
  when connections are flagged (this changes changed-set order, hence registry slots).
- Q7 (§12): the junction box's cached text is regenerated with which integer, the
  rounded one (Abyssal) or the truncated one?
- Q8 (§2.2): "Setting it stores max(0, value)": IEEE max (NaN stays NaN, used here) or
  the XNA form?
- Q9 (§7.3, game-loop §3.3): does an inactive junction box still run its update (extra
  load decay, broken handling)?
- Q10 (§2.3): are the role names `power_in` / `power` / `power_out` compared
  case-sensitively like the power flag (assumed)?

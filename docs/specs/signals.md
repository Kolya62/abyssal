# Signals: wiring and delivery (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
moves **signals** (short text values) between items: the signal record, connections
and wires as far as signals use them, how a component sends a value into one of its
connections, how the value walks the wires and reaches the receiving components, the
synchronous recursion and the guards against endless loops (step counter, recipient
trail, deferred delivery), junction-box pass-through, the circuit-box bridge, wireless
(wifi) transmission and chat-linked radios, the rules for reading and writing numbers
as signal text, which signal state is saved and which is synchronised. The behaviour of
each signal-producing or signal-consuming item component (logic gates, arithmetic,
memory, delay, oscillator, sensors, terminals …) is in `signal-components.md`.

**Order** inside the tick is owned by `game-loop.md` (§3.3 item update, §6.3 signals,
§1.6 coroutines); this spec extends §6.3 with the exact rules and does not repeat the
tick structure. Power grids, power connections and the power side of relays and
junction boxes are in `power.md`; this spec only says where signals and power touch.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§18 says how). Terms
introduced here (recipient trail, deferred set, step count) are ours, not the
original's identifiers.

Related: `game-loop.md` (§3.3, §3.4 condition, §6.3, §1.6), `power.md` (§2.1 connection
data and wire-set order, §7.5 junction-box cache, §8 relays, §12 power signals),
`submarine-format.md` (§3.3.2 component elements and property save rules, §3.3.3
connection panel `link` elements), `map-entity-prefabs.md` (item prefab components),
`xml-reading.md` (§4.5 colour parsing, case-insensitive attributes), `doors.md` §5.2,
`pumps-vents-oxygen.md` (signal inputs of those machines), `random.md` (unsynced
stream).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Items/Components/Signal/Signal.cs` (signal record, equality)
- `S/Items/Components/Signal/Connection.cs` (connection definition, wire set, recipients,
  connect/disconnect, send over wires, delivery into a connection, save, load links)
- `S/Items/Components/Signal/ConnectionPanel.cs`, `V/Items/Components/Signal/ConnectionPanel.cs`,
  `C/Items/Components/Signal/ConnectionPanel.cs` (panel: connection list, load by index,
  disconnected wires, locking, rewiring permission, network event)
- `S/Items/Components/Signal/Wire.cs`, `V/Items/Components/Signal/Wire.cs` (wire ends,
  connect rules, clearing, nodes save format)
- `C/Items/Components/Signal/Connection.cs`, `C/Items/Components/Signal/Wire.cs`
  (only: visual signal registration on wires; not simulation)
- `S/Items/Item.cs` (connection name lookup, send by name / by connection, step guard,
  recipient trail, deferred delivery coroutine, sender-side connection effects, status
  effect broken check)
- `S/Items/Components/ItemComponent.cs` (generic signal inputs, ignore-signals flag,
  update vs broken update, property defaults then attributes)
- `S/Items/Components/Power/PowerTransfer.cs` (junction-box signal pass-through and its
  reachability cache)
- `S/Items/Components/Signal/RelayComponent.cs` (signal side only)
- `S/CircuitBox/CircuitBoxConnection.cs` (bridge between box pins and inner components;
  interface only, the circuit box itself is a later spec)
- `S/Items/Components/Signal/WifiComponent.cs`, `V/Items/Components/Signal/WifiComponent.cs`,
  `C/Items/Components/Signal/WifiComponent.cs` (wireless transmission, channels, chat link)
- `S/Characters/Character.cs`, `V/Networking/GameServer.cs`, `C/Networking/ChatMessage.cs`,
  `C/GameSession/CrewManager.cs` (only: radio chat messages entering wifi as signals)
- `S/Networking/ChatMessage.cs` (maximum length 200, distance garbling of radio text)
- `S/Timing.cs` (fixed step)
- `L/Utils/MathUtils.cs` (near-equality used by signal equality)
- .NET 8 runtime behaviour for number text (`System.Single`/`System.Double` parse and
  format; MIT, read from the dotnet/runtime v8.0.0 sources for exactness: shortest
  round-trip digits, scientific switch, special values) and the game's runtime config
  in the install (`Barotrauma.runtimeconfig.json`: invariant globalization on)
- Install data: `Content/Items/Electricity/signalitems.xml`, `poweritems.xml`,
  `Content/Items/Weapons/explosives.xml`, `Content/Items/Alien/alienitems.xml`,
  `Content/Items/Jobgear/misc.xml` (headset wifi), `Content/Items/Button/button.xml`

## 1. Overview

- A **signal** is a text value plus a few attached facts (§2). There are no typed
  numbers or booleans on the wire: every component parses the text it needs.
- An item can have one **connection panel** listing named **connections** (§3). Wires
  join two connections, possibly of different items (§4).
- A component sends by naming one of its item's connections (§5). The value travels
  over every wire of that connection and is handed, **synchronously and depth-first**,
  to every component of every receiving item (§6, §7). A receiver may send again
  from inside its handler, which nests the call chain further.
- Loop guards: a per-chain **step count** and the source item's **recipient trail**
  can drop a signal; a chain longer than 10 sends is **deferred** to the next tick (§8).
- Junction boxes forward signals between their `signal…` connections and everything
  reachable through chains of junction boxes without counting steps (§9).
- Wifi components carry signals without wires to other wifi components on the same
  channel and team, within range (§11).
- Signals are **not** sent over the network. Every machine (server, each client, single
  player) runs the same sends locally; only some component states are synchronised
  (§14).

## 2. The signal record

| Field | Type | Default when created | Meaning |
|---|---|---|---|
| value | string | (required) | The payload. May be empty. Vanilla code never sends a null value; a null from a code mod compares unequal to every text and fails every number parse (result 0), so Abyssal represents "no value" as the empty string and accepts the tiny difference (null ≠ `""` in equals/signal check) as a documented deviation. |
| step count | int | 0 | Number of item sends this signal has gone through in the current synchronous chain (§8). |
| sender | character or none | none | The character responsible (who pressed the button, typed the text …). Doors and other machines use it for permissions, logging and AI. |
| source | item or none | none | The item where the chain started. Filled in with the sending item on the first send if still empty (§5). |
| power | float | 0 | Unused by vanilla behaviour; the NOT component sets it to 0 when it forwards. Keep it for equality and mods. |
| strength | float | 1 | Wireless strength (§11.4). Read by sonar transducer links (sonar spec) and by the delay component's merge rule. |
| creation time | double | unpaused total time at creation | Read-only. Only exposed as "time since created" (not used by vanilla logic; keep for mods). |

The record is a **value** type: a component that changes the value and forwards it
(NOT, modulo, signal check …) changes its own copy; the caller's copy is unchanged.

**Equality** (used by mods and by the deferred set duplicate rule only partly, §8.3):
equal when value (ordinal string compare), step count, sender and source are equal and
power and strength are nearly equal (§2.1). Creation time is **not** compared by the
equality operator, but the deferred set uses the record's default structural equality,
which **does** include creation time (§8.3).

### 2.1 Near-equality

"Nearly equal(a, b)" (32-bit floats, tolerance ε = 10⁻⁴ unless stated) is used by signal
equality, the delay merge rule, the divide guard, the tan guard and the modulo guard
(`signal-components.md` §4, §5, §8, §12). Evaluated in this order:

1. a = b (exact float equality; equal infinities count) → true.
2. a = 0 or b = 0 → true iff |a − b| < ε (absolute test).
3. s = |a| + |b|; s < ε → true.
4. Otherwise true iff |a − b| ÷ s < ε (relative test).

NaN makes every comparison false, so NaN is never nearly equal to anything (step 4 yields
false). Consequences: "nearly 0" means b = 0 or |b| < 10⁻⁴; the tan test against π/2
(≈ 1.5707964) accepts |x − π/2| < about 3.1 × 10⁻⁴ (relative to |x| + π/2).
Source: `L/Utils/MathUtils.cs`.

## 3. Connections (signal side)

The data of a connection is in `power.md` §2.1 (direction, name, power flag, max wires,
wire set, recipients). The signal-relevant additions:

### 3.1 Definition (prefab `ConnectionPanel` children)

| XML | Default | Meaning |
|---|---|---|
| element name `input` / `output` (case-insensitive) | — | Direction. Any other child element is not a connection. |
| `name` | `input` / `output` | Connection name, case preserved. **All signal handling compares names case-sensitively and exactly** (component handlers, name lookup). |
| `displayname`, `fallbackdisplayname` | from prefab by name/alias | UI text tag only (texts spec). |
| `aliases` | none | Only used to find the display name when an instance (sub file) connection name differs from the prefab's (old names, e.g. memory `lock_state` has alias `signal_store`). Not used for signal routing. |
| `displayorderoverride` | next free per direction | UI order only. |
| `maxwires` | 5, raised to the number of `link` children | Total wire capacity. |
| `maxplayerconnectablewires` | = max wires | How many a player may attach in game (wiring UI spec). |
| `ispower` | name is `power_in`/`power`/`power_out` | Power vs signal (`power.md` §2.1). Signals are sent on power connections too if a component names them; nothing forbids it. |
| child `link` (`w` wire id, optional `i` wire end 0/1) | — | Instance wiring (§12.1). |
| child `StatusEffect` | none | **Connection effects** (§7.3). |

At most 256 connections per panel; more is a content error (the rest are ignored).

### 3.2 Name lookup

Each item builds, after its components are created, a lookup from connection name to
connection over its panel's connections in panel order; **the first connection with a
given name wins**, later duplicates are unreachable by name (they can still receive over
wires, and handlers see their name). Lookup is case-sensitive. An item without a panel
has no lookup; sending by name then does nothing.

### 3.3 Recipients and ordering

A connection's recipients are the far ends of its wires, in wire-set order
(`power.md` §2.1: insertion order with .NET hash-set slot reuse). Signals walk the wire
set itself, not a cached list, in the same order. Wires with an unconnected far end are
skipped. Circuit-box links (§10) come after all wires.

"Connected to something" = has at least one wire or at least one circuit-box link (used
by wifi §11.3 and the selector components).

## 4. Wires (as far as signals are concerned)

A wire is an item with a wire component holding **two ends**; each end is empty or one
connection. A signal entering a wire at one end leaves at the other; wires are
undirected: the direction (input/output) of the connections is **never** checked, so an
output wired to an output delivers into the other item's output connection, and a
component may send through an `input` if it names it. Handlers usually ignore names they
do not know, so such wiring is silent rather than an error.

- Joining: an end can take a connection only if the wire does not already hold that same
  connection, the end index is 0 or 1 and that end is empty. A connection takes a wire
  only if it does not already hold it and has fewer wires than its maximum. Loading uses
  the saved end index (`i`) when present, else the first free end.
- A wire whose both ends are on the **same item** never carries signals (§6 step 2).
- Joining or leaving marks both connections' recipients dirty and, for power
  connections, flags power grids (`power.md` §3.5); junction boxes at either end mark
  their pass-through cache dirty (§9).
- A wire removed while its connection is in the middle of sending (§6) is taken out of
  the wire set only after that send finishes (it still receives the signal if not yet
  visited) (`game-loop.md` §6.3).
- In game (not in the editor), a wire whose two ends are on items of **different
  submarines** is cleared in the wire's own update (both ends emptied); wires cannot cross
  between subs. (Docking ports bridge subs with power transfer, not wires.)
- Maximum wire length (`MaxLength`, default 5000 px, not saved), node placement, node
  cleaning, attaching and dragging, and who may rewire belong to the wiring interaction
  spec. The node list format is in §12.2.

## 5. Sending from an item

A component sends with a signal and either a **connection name** or a **connection
object**.

### 5.1 By name

1. No lookup on the item, or no connection with that name → nothing happens (no
   effects, recipient trail untouched).
2. If the signal has no source, the sending item becomes its source.
3. Continue as §5.2 with the found connection.

The common "send this text" form creates a fresh signal (step count 0, no sender, source
= this item, power 0, strength 1) and sends it by name.

### 5.2 By connection

1. The **sending item's own** recipient trail (§8.2) is cleared. This happens on every
   send by any item, including forwarding a signal whose source is another item.
2. No lookup on the item or no connection → stop.
3. Step count += 1.
4. **Duplicate guard**: if step count > 5 and the signal has a source, count how many
   entries of the **source item's** recipient trail are this sending connection; as soon
   as the count exceeds 2, drop the signal (stop; nothing is sent, no effects).
5. **Chain limit**: if step count > 10, reset the step count to 0 and defer (§8.3); stop.
6. Otherwise:
   - **Sender-side connection effects**: if the sending connection has status effects and
     the value is neither `"0"` nor empty, apply each of them as an `OnUse` effect on the
     sending item with delta time = the fixed step (1/60 s), skipping all of them while
     the item's condition ≤ 0 (an `OnBroken`-typed effect is let through by this check but
     then not applied, because only `OnUse` effects apply; derived). The status effect's own
     broken rule (`AllowWhenBroken`) is also checked (status effect spec).
   - If the signal still has no source, the sending item becomes its source.
   - Send over the connection's wires (§6).

Callers that send by connection object (custom interface buttons, controller aim
output) may pass a signal without source; step 4's check is then skipped for that first
send.

## 6. Walking the wires

Sending over a connection C (from §5.2, from the deferred queue §8.3, or from the
circuit-box bridge):

1. Remember the signal as C's last sent signal (exposed to mods/status effects only).
2. Mark C as "sending" (§4 deferred wire removal). For each wire of C in wire-set
   order:
   - R = the wire's other end; skip if none.
   - Skip if R belongs to **the same item** as C.
   - Skip if the source's recipient trail is non-empty and its **last** entry is R (this
     suppresses a second delivery over a parallel wire to the same connection, but only
     if nothing else was appended in between, §17.3).
   - Append R to the source's recipient trail.
   - (Client only, visual: register the signal on the wire for the "signal flash" view.)
   - Deliver into R (§7). This may recurse arbitrarily deep before the next wire is
     visited (depth-first).
3. For each circuit-box link of C, in list order: hand the signal to the link (§10).
4. Unmark; remove wires that were disconnected during the walk.

A signal with no source (only possible via a direct connection send by a non-item
caller) skips the trail rules.

## 7. Delivery into a connection

Delivering signal S into connection R of item I:

1. Remember S as R's last received signal (mods/status effects).
2. For **every component of I, in component order** (prefab order of the component
   elements, `map-entity-prefabs.md`), unless that component has `IgnoreSignals="true"`
   (XML attribute, default false, not saved): call its signal handler with S and R. The
   handler sees R's **name**; each component decides what the name means. Components get
   signals **regardless of being active, of the item being broken and of power**; each
   handler decides (§13).
3. **Receiver-side connection effects**: if R has status effects and S's value is not
   `"0"` (an **empty value does trigger them**, unlike §5.2), apply each as an `OnUse`
   effect on I with delta time = fixed step; the status effect's own broken check applies
   (condition 0 and not `AllowWhenBroken` → skipped).

### 7.1 Generic inputs every component understands

Unless a component replaces it, the default handler reacts to:

| Connection name | Reaction |
|---|---|
| `activate`, `use`, `trigger_in` | Value ≠ `"0"` → "use" the item once (strength 1, user = the signal's sender) (item use spec: fires `OnUse` effects, weapons, …). |
| `toggle` | Value ≠ `"0"` → flip the component's active flag. |
| `set_active`, `set_state` | Active := value ≠ `"0"`. |

Everything else is ignored. Note "≠ `"0"`" means any other text, including `"false"`,
`""` and `"0.0"`, counts as true. Components that override the handler (most signal
components) do **not** get these unless they forward to the default.

Which components get the generic inputs (from the overrides in the reference; each
component of the receiving item is asked separately, §7 step 2):

- **Keep the default handler entirely** (generic inputs only): `Powered` (plain),
  `OxygenGenerator`, `Fabricator`, `Deconstructor`, `SonarTransducer`, `Vent`,
  `Controller`, `ButtonTerminal`, `MotionSensor`, `WaterDetector`, `OxygenDetector`,
  `SmokeDetector`, `Pickable`, `Wearable`, `IdCard`, `RangedWeapon`, `Sprayer`,
  `RepairTool`, `Projectile`, `Propulsion`, `Rope`, `Scanner`, `Wire`, `Ladder`,
  `Growable`, `GeneticMaterial`, `LevelResource`, `NameTag`, `OutpostTerminal`,
  `Quality`, `RemoteController`, `SelectiveColliderComponent`, `StatusHUD`,
  `SwappableProsthetic`, `TurretAmmo`, `LinkedControllerCharacterComponent`. E.g. an
  oxygen generator turns on/off with `toggle`/`set_active`/`set_state` through its
  active flag; a ranged weapon with `trigger_in` is used once per non-`"0"` signal.
- **Run the default first, then their own names** (all names reach the default):
  `Engine`, `Sonar`, `TriggerComponent`.
- **Default only for names they do not handle**: `Steering` (everything except its own
  inputs, e.g. `velocity_in`, falls through to the default).
- **Replace it completely** (no generic inputs): `Reactor` (its base handler handles
  `shutdown` etc. only), `Pump`, `Door`, `Turret`, `PowerContainer`, `PowerTransfer`,
  `RelayComponent`, `PowerDistributor`, `LightComponent`, `DockingPort`, `ItemContainer`,
  `ItemLabel`, `Holdable` (and `MeleeWeapon`, `Throwable`), `Planter`, `MiniMap`,
  `ElectricalDischarger`, `EntitySpawnerComponent`, `Repairable`, `ConnectionPanel`,
  `CircuitBox`, and every signal component in `signal-components.md` except the
  sensors, button terminal and controller listed above.

Each machine's own inputs belong to its spec (`pumps-vents-oxygen.md`, `doors.md`, …).

### 7.2 Truthiness

There is no general boolean conversion. The overwhelming rule is **"true" ⇔ value is not
exactly `"0"`**; a few places also treat the empty string as false (NOT component,
sender-side effects, junction-box pass-through effects); the memory component's lock
input is true only for exactly `"1"`. Each component spec states its rule.

### 7.3 Connection effects in vanilla

Install data (connection elements with `StatusEffect` children): explosives' `activate`
(sets the detonator on, `OnUse`), alien items' `shutdown` and `signal_out2`, outpost
reactor `meltdown_warning`. Effects on an **output** connection fire on the sender side
when the item sends through it (§5.2); on an input, on delivery (§7 step 3). An effect on
an output is also applied on the receiver side if something sends **into** that output
over a wire.

## 8. Loop protection and deferral

### 8.1 Step count

The step count goes up by one on every item send (§5.2 step 3). Components that forward
the **same** signal record (relay, NOT, modulo, exponentiation, function, trigonometric,
signal check, multiplexer, demultiplexer, wifi) carry the count along; components that
emit a **fresh** signal from their update (logic gates, arithmetic, memory, oscillator,
sensors …) start at 0. So the count measures synchronous forwarding depth.
Exceptions: the motion sensor creates its signal with step count 1; wifi forwards with
count + 1 before its own send adds another (§11.4).

### 8.2 Recipient trail

Every item owns a list of connections ("recipient trail"). It is **cleared** whenever the
item itself sends (§5.2 step 1) and when it transmits chat over wifi (§11.5). Entries are
**appended** to the trail of the signal's **source** item by wire walks (§6), junction
box pass-through (§9) and wifi (§11.4). Consequences:

- While a chain is running, the source's trail grows with every receiving connection, in
  delivery order, across all nested branches.
- The trail persists after the chain ends until the source item sends again (possibly
  ticks later). A forwarding item clears **its own** trail, which matters only when that
  item is the source of another chain still on the call stack (e.g. a loop that passes
  back through the source item: the source forwards, clears its trail, and the duplicate
  guard starts over).
- Readers: the duplicate guard (§5.2 step 4), the parallel-wire skip (§6), wifi loop
  detection (§11.4) and the controller's focus search (aim target, controller spec), which
  scans the trail right after sending its aim value.
- The duplicate guard compares trail entries with the **sending** connection; trail
  entries are receiving ends. In ordinary wiring (outputs wired to inputs, sends on
  outputs) a sending connection never appears in the trail, so the guard only fires for
  unusual wiring (output-to-output wires, sends through a connection that also received
  in this chain, junction-box `signal_*` connections). Loops are in practice stopped by
  the chain limit (§8.3). Derived; reproduce exactly.

### 8.3 Deferred delivery (chain limit)

When a send's step count passes 10 (the 11th item send in one chain):

1. The step count is reset to 0.
2. Look in the **sending item's deferred set** for an entry with the same connection,
   the same source, the same value and the same sender (power, strength and step count
   not compared). If one exists, drop this signal.
3. Otherwise add (signal, connection) to the set and start a coroutine for it.

The coroutine (`game-loop.md` §1.6, §6.3): it yields once in the coroutine stage of the
current frame; on each later coroutine pass it checks the coroutine delta time and keeps
waiting while it is ≤ 0 (game paused); then it removes its entry from the set (structural
match on the stored record and connection) and **sends over the connection directly**
(§6), i.e.:

- no step increment (the record keeps step count 0; the next forwarding item makes it 1),
- no clearing of any trail,
- no sender-side connection effects (§5.2 step 6),
- no duplicate guard.

So it is delivered in the coroutine stage of the next frame, outside the world tick
(after the screen and network updates, `game-loop.md` §6.3), with whatever state the
world has then. Several deferred signals deliver in coroutine start order.

Removal in between: the coroutine is not tied to the item and still runs, but removing an
item detaches every wire from its connections (each wire's end on that item is emptied
and the wire leaves the connection's wire set) and clears its panel. So a deferred signal
of a **removed sender** walks an empty wire set and reaches nobody (only circuit-box links,
if any were left, would still be handed the signal); a deferred signal **towards** a
removed item finds the wire's far end empty and skips it (§6 step 2). Derived.

### 8.4 Effective behaviour of an endless loop

A closed loop of forwarding items (e.g. two relays wired output-to-input both ways)
advances 10 sends per frame: the 11th is deferred, delivered next frame, and so on. With
a fresh signal injected every tick (e.g. a memory or oscillator feeding the loop), the
deferred-set duplicate rule keeps at most one waiting copy per (item, connection, source,
value, sender). Worked example §17.2.

## 9. Junction-box signal pass-through

Applies to items with a power-transfer component (junction boxes, docking-port power
transfer; relays and power distributors override the handler, `power.md` §7–9).

### 9.1 Which connections

A connection takes part when its name starts with `signal` (case-sensitive, any
suffix: vanilla junction box `signal_0` … `signal_3`, all `output` elements). Power
connections never do.

### 9.2 Reachability cache

For each of its connections, the junction box keeps a set "everything a signal sent into
this connection reaches": the connection itself (always, even if nothing else), then, only
if the box's own condition > 0, a depth-first walk over recipients: a recipient whose item
is missing or has condition ≤ 0 is **skipped entirely** (not added and not walked
through, so a broken junction box cuts the chain behind it); a recipient already in the
set is skipped; otherwise it is added, and if that item has a
power-transfer component that can transfer and is active, the walk continues from that
recipient connection through **its** wires (the same connection on the next box; it
does not hop to other connections of that box). Insertion order is walk order. The cache
is refreshed lazily in the box's update when the connection is dirty (wire changes,
`CanTransfer` changes, condition crossing 0); when computed, every other box reached
gets a copy of the same set for its reached connection. Details of dirty marking:
`power.md` §3.5, §7.5. The refresh happens at the very start of the box's update (before
its "can transfer" check), so after a wiring change items earlier in the item list than
the box still use the old set in that tick; a connection that has never been refreshed
has no set and forwards nothing (§9.3 step 1). Derived.

Note: relays and distributors are power-transfer items, so the walk continues through a
relay connection's other wires too (it still does not cross from a relay's input to its
output).

### 9.3 Forwarding

When a signal is delivered into a junction box connection (§7 step 2, by the box's own
handler):

1. Ignore if the box's condition ≤ 0, the connection is a power connection, it has no
   cache entry yet, or its name is not a `signal…` name.
2. For each connection X in the cached set, in set order:
   - skip X if it belongs to the box itself or to the signal's **source** item (not the
     immediate sender: when a forwarding item such as a relay sends into a junction box,
     the relay's own output connection receives the signal back);
   - append X to the source's recipient trail;
   - hand the signal to every component of X's item, in component order, **except**
     plain power-transfer components (junction boxes; relays and distributors do get it)
     and components ignoring signals;
   - receiver-side connection effects on X if the value is neither `"0"` nor empty,
     delta time **1.0** (not the fixed step).
3. No step increment, no trail clearing, no deferral: a junction-box network adds no
   steps and is crossed in one hop.

Because the box's own delivery (§7) has already happened for the connection the wire
reached, and the other boxes in the chain are skipped as components, each item reachable
through the box network gets the signal once per box-network entry (unless reachable
twice through different cached connections).

## 10. Circuit-box bridge (interface)

A connection can carry circuit-box links in addition to wires (the circuit box spec owns
how they are created and saved). After the wire walk (§6 step 3) the signal is handed to
each link:

- a link that is a pin **inside** the box connected to inner components: deliver (§7)
  into each inner component connection linked from it; if the linked thing is a box
  output pin, the box item sends the signal through its own outer connection (§5.2, with
  step increment and guards);
- a link that is an inner component's pin: deliver (§7) into that connection.

Links do not count as wires for recipients, power grids or the parallel-wire skip, and
do not append to the recipient trail (derived).

## 11. Wireless (wifi components)

The wifi component (vanilla item `wificomponent`, headsets and some talent items) is a
signal component that transmits to other wifi components without wires. It is specified
here because it is part of the delivery mechanism.

### 11.1 Attributes and state

| Attribute | Default | Saved | Meaning |
|---|---|---|---|
| `TeamID` | `None` | yes (instance value) | Only same-team components talk unless cross-team is allowed. Set from the sub's team on spawn (team spec). |
| `Range` | 20000 (px) | written always (editable) | Transmission radius of **this** component as a sender. Clamped ≥ 0. |
| `Channel` | 0 | yes | Clamped 0…10000. |
| `AllowCrossTeamCommunication` | false | yes | Needed on **both** ends to talk across teams (each side's check). |
| `LinkToChat` | false | written always (its editor attribute counts as editable even though it is shown only under a server setting); read back as instance value | Chat link (§11.5). |
| `MinChatMessageInterval` | 1.0 s | yes | Chat cooldown. |
| `DiscardDuplicateChatMessages` | false | yes | Skip chat when the value repeats. |
| `channelmemory` | `0,1,…,9` | always written | Ten remembered channel presets (UI). A saved list of a different length is resized to 10 (warning). All zeros → reset to 0…9 on item load. Values clamped 0…10000 when set via UI. |
| jam timer | 0 | no | Set by jammers (status effects); while > 0 the component neither sends nor receives. Setting it > 0 activates the component. |

Vanilla: `wificomponent` (`signalitems.xml`): `MinChatMessageInterval="1.0"`
`DiscardDuplicateChatMessages="true"`, range default 20000; headsets (`misc.xml`):
`range="35000"` `LinkToChat="true"` `MinChatMessageInterval="0.0"`.

Connections it uses: `signal_in` (transmit), `signal_out` (received signals leave here),
`set_channel`, `set_range`. Found by exact name after the item loads.

### 11.2 Global list

All wifi components of the game live in one global list in **creation order** (items in
other subs, inventories and outposts included); removal takes them out. Receivers are
visited in this order.

### 11.3 Who receives

Receiver W accepts a transmission from sender T (W ≠ T) when all hold:

1. same channel;
2. same team, or **W** allows cross-team communication. Only the receiver's flag is
   checked on this path, although the attribute's description says both ends need it
   (derived; verify with two subs of different teams);
3. W's jam timer is 0;
4. W is linked to chat, or W's `signal_out` exists and is connected to something;
5. squared distance between the items' world positions ≤ T's range squared (the
   **sender's** range);
6. W's required contained items are present (e.g. a battery in a headset; item
   container spec).

On this path (a wired signal into `signal_in`) the **sender** is not checked for jamming
or required items: a jammed or battery-less wifi component still transmits what it is
wired to; only receivers are filtered. (The chat path, §11.5, does check the speaker's
radio.) Derived.

### 11.4 Transmitting a received signal (`signal_in`)

For each accepted receiver W, in list order:

1. If the transmission came from chat and W is not chat-linked, skip W.
2. Strength = incoming strength × clamp(1 − distance ÷ **W's** range, 0, 1) (note: the
   receiver's range here, the sender's range in §11.3).
3. Build a new signal: same value, step count = incoming + 1, same sender and source,
   power 0, that strength.
4. If W has a `signal_out` connection:
   - if the incoming signal has a source and W has a `signal_in` connection: if the
     source's trail already contains W's `signal_in`, skip **everything else for W**,
     i.e. no send, no trail merge (step 5) and no chat line (step 6), and continue with
     the next receiver (loop); else
     append W's `signal_in` to the source's trail;
   - W's item sends the new signal through `signal_out` (§5.2: clears W's trail, steps
     +1, guards, effects, walk).
5. Copy every entry of W's trail that is not yet in the source's trail onto the source's
   trail (so later receivers see where this branch went).
6. Chat: if duplicate discarding is on (on the **sender**) and the value equals the
   sender's previously transmitted value, skip; otherwise if both sender and W are
   chat-linked, the sender's chat cooldown ≤ 0, the transmission did not come from chat
   and W is in some inventory with an owner: make a radio chat line from the value
   (garbled by 1 − strength if strength ≤ 1, using the unsynced generator; truncated to
   200 characters; skipped if empty) for the owner if that owner is the local player in
   single player, or as a direct radio message to that owner's client on a server.
   Remember that a chat line was made.

After all receivers: if a chat line was made, the sender's cooldown := its
`MinChatMessageInterval` and it becomes active (its update counts the cooldown down and
deactivates when both cooldown and jam timer are ≤ 0). The sender remembers the value as
its previous transmitted value.

Since W sends from inside the sender's handler, wifi delivery is synchronous and nests
like a wire; one wifi hop costs two step counts (+1 in step 3, +1 in W's send).

### 11.5 Chat into wifi

When a character speaks on the radio, the speaker's **radio** is chosen among the
items in the character's inventory that are equipped and have a chat-linked wifi
component that can transmit (not jammed, required contained items present); the one
with the largest range wins. That radio transmits the chat text as a signal (sender =
character, source = radio item, step count 0) with "from chat" set: the radio's and every
receiver's trails are cleared first, only chat-linked receivers are used, and no new
chat lines are produced (§11.4 step 6). Where it runs (derived):

- **Single player**: locally when the player sends a radio message (the text after the
  player's own distance garbling, if any), and for radio lines of bot characters.
- **Server**: when it accepts a radio chat message from a client (the text as received,
  before per-listener garbling), and for orders given over the radio (the order text).
- **Clients**: each client that receives a radio chat line from the server transmits it
  locally through the sender character's radio as seen on that client (the text as that
  client received it, i.e. possibly garbled for that listener).

So the same chat line is transmitted on the server and again on each client that hears
it, each with its own text; the resulting wired signals are computed independently per
machine, like every other signal.

### 11.6 Other inputs

- `set_channel`: integer parse (§15.3); if it parses, channel := clamp(value, 0, 10000);
  on a server a change creates a network event (§14).
- `set_range`: float parse (§15.1); if it parses, range := max(value, 0). Not
  synchronised.

## 12. Saved state

### 12.1 Connection panel element (sub and save files)

Written by the panel component (`submarine-format.md` §3.3.3), after the component's own
attributes (`Locked` always, instance value):

- one child per connection **in panel order**: `input` or `output` element with
  `name`; inside, one `link` per wire, **sorted by wire item id ascending**, with `w` =
  wire item id and `i` = which end of the wire holds this connection (0 or 1);
- attribute `disconnectedwires` = comma-separated ids of wires hanging on the panel but
  connected at neither end here (only if any).

Loading matches saved connections to the prefab's by **index**, not by name (renamed
connections keep their wires); extra saved connections are ignored, missing ones get no
wires. Wire ids get the id remap of the load (`submarine-format.md` §4.4). Negative ids
read as 0. At most max-wires links per connection are taken. Links are resolved when the
map has loaded (after all items exist): a link to a missing or non-wire item is dropped
silently; the wire is attached at the saved end (or the first free end), its physics
body is disabled and its end nodes are fixed.

### 12.2 Wire element

The wire component writes its node list as attribute `nodes` =
`x1;y1;x2;y2;…`, each coordinate formatted as invariant float (§15.2), relative to the
submarine; nothing if there are no nodes. Loading splits on `;`, pairs entries, parses
each as invariant float (failed entries read 0; an odd trailing entry is ignored).
`NoAutoLock` and `UseSpriteDepth` are saved (saveable, written when not default), and so
is `Width`: it is editable, and editable properties are **always** written, so every wire
element carries `Width` (observed `Width="0.3"` throughout vanilla subs). `MaxLength` and
`HiddenInGame` are not written. `DropOnConnect` is neither saveable nor editable in
1.15.40.0, so the current writer omits it; vanilla files saved by earlier builds (up to at
least 1.15.12.0, e.g. Dugong, Hissihiss) still carry `DropOnConnect="False"` on circuit-box
wires, and loading reads it like any serialized property. Attribute order:
`sub-editor/06-saving.md` Appendix A.

### 12.3 Component state

Signal component attributes and what is saved: `signal-components.md` (per component)
and §11.1. Generic save rules (saveable properties when ≠ default, editable properties
always, instance values on load): `submarine-format.md` §3.3.2. Not saved anywhere: step
counts, trails, deferred sets, last sent/received signals, signals in flight.

## 13. Broken, inactive and unpowered items

- **Receiving** never checks activity, condition or power (§7 step 2). Each handler
  decides. Relays and junction boxes ignore signals at condition ≤ 0; most pure logic
  components do not check at all, so a broken NOT/modulo/function/trigonometric/signal
  check/multiplexer forwards immediately as if intact, and a broken gate still records
  its inputs (derived: their handlers contain no condition test; a game check with a NOT
  component at condition 0 is in the test plan).
- **Sending from the update** happens only if the component updates: inactive components
  do not update; at condition ≤ 0 the broken update runs instead (no sends) unless the
  component has `UpdateWhenBroken="true"` (XML, default false) or overrides the broken
  update (custom interface does, `signal-components.md`).
- Power: signal components have no power input in vanilla; powered machines decide
  themselves whether signals act while unpowered.
- Sender-side connection effects are skipped at condition ≤ 0 (§5.2).

## 14. Multiplayer

Signals and their timing are computed on every machine; nothing about a signal is on
the wire. Differences between machines come only from state that is local (e.g. clients
ignore relay toggles, §below) or from timing of network events. Synchronised signal state
(server → clients unless noted; encodings are byte-parity items for the networking spec):

| What | Trigger | Payload |
|---|---|---|
| Connection panel (rewiring) | a client rewires (client → server), server echoes; also when a wire is cleared or a panel user changes | server→client: user id (u16, 0 none), then as the client format: connection count (byte); per connection: wire count (variable-length u32) and wire item ids (u16 each, 0 for a missing wire); disconnected-wire count (u16) and ids. Client→server: the same without the user id. Wiring rules for accepting it: wiring spec. |
| Wire | node edits, connect events | wiring spec (`V/Items/Components/Signal/Wire.cs`). |
| Relay on/off | every state change on the server | 1 bit. **Clients ignore `toggle`/`set_state` signals** and only take the server's state. |
| Memory value | value changed by a signal | after a 0.5 s quiet period (timer restarted by each change), if the value differs from the last sent one: the string. Clients set it (with the usual length cap). |
| Multiplexer / demultiplexer selection | selection changed | same 0.5 s debounce; ranged integer 0…255. |
| Wifi channel | `set_channel` change (server), UI change (client → server) | channel as ranged int 0…10000, then 10 channel-memory entries as ranged ints 0…10000. |
| Terminal text | a client types (client → server, if the client may access the item and the terminal is not read-only); history on join | client→server: string; server applies, sends the signal, echoes; clients receiving the echo show it **and send the signal locally**. |
| Button terminal | client presses (client → server) | ranged int button index 0…(count − 1); server sends if activated and echoes; clients send on receipt without the activation check. |
| Custom interface | client changes elements (client → server); server echoes | per element in order: number/text → string; tick box → bool; button → (server→client: clicker id u16 + clicked bool; client→server: clicked bool). Clients apply the echoed values and press echoed buttons locally (emitting signals). |
| Controller toggle state | server only flips it | controller spec. |

## 15. Numbers in signal text

Barotrauma runs on .NET 8 with **invariant globalization** (install runtime config), so
"current culture" is the invariant culture everywhere. Rules (exact; derived from the
runtime sources):

### 15.1 Reading a float ("float parse")

Used by arithmetic, comparison, oscillator frequency, colour, trigonometry, wifi range,
etc. Accepted after trimming leading/trailing white space: optional `+`/`-` sign, digits
with at most one `.` (leading `.5` and trailing `5.` allowed), optional exponent `e`/`E`
with optional sign and digits. **No** thousands separators (`1,5` fails), no hex, no
currency, no parentheses, no inner spaces. Trailing NUL characters are tolerated. The
result is rounded correctly (IEEE nearest-even) to 32-bit float; overflow gives ±∞ (and
counts as success); underflow gives ±0. If the numeric parse fails, the trimmed text is
compared **case-insensitively** with `Infinity`, `-Infinity`, `NaN`, `+Infinity`,
`+NaN`, `-NaN` (invariant symbols) → ±∞ / NaN. Anything else (including empty) fails
with result **0**. Components differ in what they do on failure: many use the 0, some
ignore the signal (stated per component).

Details of the float rule: white space is space, tab, LF, VT, FF, CR (no Unicode
spaces); white space may precede the sign but not follow it (`" -5"` parses, `"- 5"`
fails); an exponent marker not followed by digits makes the text fail (`"5e"`, `"5e+"`);
exponents beyond 1000 digits' worth saturate (→ ±∞ or ±0); more significant digits than
the buffer holds are still rounded correctly; `"-0"` gives negative zero (printed `"-0"`
again); at least one digit is required (`"."`, `"-"`, `"e5"` fail). The special-value
fallback compares the text with leading/trailing white space removed.

**Delay `set_delay`** and **custom interface float inputs** use the permissive "any"
style instead, which adds to the rules above:

- thousands separators `,`: accepted any number of times between digits of the integer
  part after the first digit and before the `.` (`"1,000"` = 1000, `"1,,0"` = 10, `",5"`
  and `"1.0,5"` fail);
- the invariant currency symbol `¤` once, before or after the sign or after the number,
  with white space around it allowed;
- parentheses around the number for negative (`"(5)"` = −5; a sign inside is not
  allowed);
- a trailing sign (`"5-"` = −5) if there was no leading sign.

Integers (`int` properties in XML, selectors, wifi channel) use the integer rule (§15.3).
XML attribute values of properties are read as follows: booleans are true only for
`true` (case-insensitive), anything else false; enumerations by name, case-insensitive
(and decimal numbers); numbers with the rules above, a failing value leaves the property
unchanged without error.

### 15.2 Writing a float ("float text")

32-bit floats are written with the shortest digit string that reads back to the same
float ("G"/round-trip):

- Fixed notation unless the decimal exponent position is **greater than 9** or the
  value is **below 0.0001** in magnitude (more precisely: let p be the number of digits
  before the decimal point in scientific terms, i.e. value = 0.d₁d₂… × 10ᵖ; scientific when
  p > max(9, digit count) or p < −3).
- Scientific form: first digit, `.` and the remaining digits if any, then `E`, sign `+`
  or `-`, at least two exponent digits: `1E+09`, `1E-05`, `3.4028235E+38`. Nine-digit
  integers stay fixed: 123456789 (stored as 123456792) prints `123456790`.
- Negative zero prints `-0`. NaN prints `NaN`, infinities `Infinity` / `-Infinity`.
- No trailing zeros, no `+` on positives, `.` as decimal separator, no group separators.

Confirmed in the .NET 8 runtime source (dotnet/runtime v8.0.0, number formatting):
for "G" without precision the float path sets the digit limit to max(digit count, 9)
(double: max(digit count, 17)) and switches to scientific when the scale p (digits
before the decimal point) is greater than that limit or p < −3. 1e8 has one digit and
p = 9; 9 > 9 is false, so it prints **`100000000`**; 1e9 has p = 10 → `1E+09`.

Examples (float): 1/3 → `0.33333334`; 0.1 + 0.2 → `0.3`; 1e8 → `100000000`;
1e9 → `1E+09`; 16777216 → `16777216`; 0.0001 → `0.0001`; 0.00001 → `1E-05`;
20! as float → `2.432902E+18`; 999999 → `999999`.

64-bit doubles (only the oscillator's sine output, `signal-components.md`) use the same
rule with threshold **17** instead of 9.

### 15.3 Reading an integer

Plain integer parse (selector inputs, wifi channel): optional white space, optional
leading sign, decimal digits only; anything else (including `1.0`, `1e3`, empty) fails;
values outside 32-bit range fail.

### 15.4 Writing an integer

Invariant decimal, `-` prefix for negatives, no separators.

### 15.5 Enumerations

Where a component parses an enum name from a signal (oscillator wave type), the .NET
rules apply: case-**sensitive** names, surrounding white space allowed, a decimal
integer is accepted as the raw value even if no named value has it, comma-separated lists
are OR-ed. Failure leaves the old value.

## 16. Constants

| Name | Value | Where |
|---|---|---|
| Default max wires per connection | 5 | §3.1 |
| Max connections per panel | 256 | §3.1 |
| Duplicate guard threshold | step count > 5, more than 2 trail hits | §5.2 |
| Chain limit | step count > 10 → defer, count := 0 | §5.2, §8.3 |
| Fixed step (effect delta time) | 1/60 s (double; effects take it as float) | §5.2, §7 |
| Junction-box effect delta time | 1.0 | §9.3 |
| Wifi channel range | 0 … 10000 | §11.1 |
| Wifi default range | 20000 px | §11.1 |
| Wifi channel memory size | 10 | §11.1 |
| Chat message max length | 200 | §11.4 |
| Memory / selector sync debounce | 0.5 s | §14 |
| Float scientific threshold | exponent position > 9 (double 17) or < −3 | §15.2 |
| Wire default max length | 5000 px | §4 |

## 17. Worked examples

All in one tick, items updating in list order, unless stated.

### 17.1 Synchronous chain and step counts

Oscillator O (pulse) → relay R1 `signal_in1`; R1 `signal_out1` → relay R2 `signal_in1`;
R2 `signal_out1` → lamp L `toggle`. Both relays on.

1. O's update creates `"1"` (steps 0, source O) and sends on `signal_out`: O's trail
   cleared; steps 1; walk: R1.`signal_in1` appended to O's trail; delivered.
2. R1's handler (inside step 1) forwards the same record on `signal_out1`: R1's trail
   cleared; steps 2; walk: R2.`signal_in1` appended to O's trail; delivered.
3. R2 forwards: steps 3; L.`toggle` appended; L's light handler flips on.
4. Calls return; O's trail = [R1.in1, R2.in1, L.toggle]. L changed state during O's
   update, before L's own update this tick.

### 17.2 Endless loop

R1.`signal_out1` → R2.`signal_in1`, R2.`signal_out1` → R1.`signal_in1`, and a button B
(source) → R1.`signal_in1`, pressed once.

| Send # (steps after +1) | Sending item | Result |
|---|---|---|
| 1 | B | delivered to R1 |
| 2 | R1 | to R2 |
| 3 … 10 | R2, R1, … alternating | delivered |
| 11 | R2 | deferred (R2's set), count := 0 |

Next frame, coroutine stage: R2.`signal_out1` walks directly (steps stay 0) → R1
forwards with steps 1 → … → send #11 of this frame is by R1 → deferred. The loop runs
forever at 10 sends per frame. The duplicate guard never fires (trail holds only input
connections).

### 17.3 Parallel wires

B.`signal_out` has two wires to R1.`signal_in1`; R1.`signal_out1` → L.`toggle`.

- First wire: R1.in1 appended, R1 forwards, L.toggle appended, L toggles.
- Second wire: the trail's last entry is L.toggle ≠ R1.in1 → delivered again, L toggles
  back. Net effect: no visible change.
- If R1.`signal_out1` had no wire, nothing would be appended by R1's send, the last entry
  would still be R1.in1, and the second wire would be skipped.

### 17.4 Junction box

Button B.`signal_out` → JB1.`signal_0`; JB1.`signal_0` → JB2.`signal_0` (both junction
boxes transferring); JB2.`signal_0` → lamp L.`toggle`; JB1.`signal_0` → lamp M.`toggle`.

- B sends (steps 1); walk delivers into JB1.`signal_0` (trail [JB1.s0]); JB1's handler uses
  its cached set for `signal_0`: {JB1.s0, B.out, JB2.s0, L.toggle, M.toggle} in walk order
  (exact order depends on wire-set order). JB1.s0 skipped (own), B.out skipped (source),
  JB2.s0: JB2's components skipped (plain junction box), L.toggle and M.toggle delivered.
- Steps stay 1. Both lamps toggle once.

## 18. Test plan

Fixtures are hand-written item XML (minimal panels, components) and hand-built wiring;
no install content.

1. **Name lookup**: duplicate connection names → first wins; case mismatch → no send.
2. **Walk order**: three wires from one output, recipients record arrival order; remove
   and re-add a wire → slot reuse order (`power.md` §2.1 rule).
3. **Same-item wire** never delivers.
4. **Parallel-wire skip** (§17.3) both variants.
5. **Step count / deferral** (§17.2): count sends per tick = 10; the 11th is delivered in
   the deferred stage of the next tick; paused game holds it; dedup keeps one copy when the
   loop is fed every tick.
6. **Duplicate guard**: construct an output-to-output wiring where a sending connection
   is in the source trail three times after step 5 → dropped.
7. **Connection effects**: sender side not on `"0"`/empty, skipped when broken; receiver
   side fires on empty, not on `"0"`; junction box path uses delta time 1.
8. **Default inputs** (§7.1) with values `"0"`, `""`, `"false"`.
9. **Junction-box pass-through** (§17.4), broken box, box not transferring in the middle
   of a chain, relay in the chain.
10. **Wifi**: channel/team/range/jam/required items/unconnected output; strength formula
    with different sender and receiver ranges; loop of two wifi pairs stops via the trail;
    chat dedup and cooldown.
11. **Number text**: table-driven parse/format tests for every row of §15 (including
    `1,5`, ` 2 `, `.5`, `5.`, `1e39`, `nan`, `-0`, `1E-05`, `123456790`).
12. **Save round trip** of panel links (sorted by id, `i` attribute), disconnected wires,
    wire nodes; load by index after a connection rename.
13. **Parity** (`crates/abyssal-parity`, install needed, `#[ignore]`): load vanilla subs,
    run N ticks with recorded inputs and compare per-tick signal logs (connection, value,
    steps) against a trace from the original with a logging mod (ordering and deferral).

## Open questions / UNVERIFIED

Everything below was settled by reading the reference and the .NET runtime sources;
what remains is confirmation in the running game (traces), not open design:

- Wifi: one-sided cross-team check and no sender jamming check on the wired path (§11.3).
  Confirm with a jammer and two teams' subs in a combat mission.
- Broken logic components forwarding (§13). Confirm with a NOT component at condition 0.
- Deferral and removal (§8.3). Confirm by deleting a looping relay in test mode.

Open decisions (for the implementer / an ADR, not for more reading):

- Null signal values from code mods are mapped to empty text (§2).

## Ledger notes (to apply)

- `S/Items/Components/Signal/Signal.cs` — studying: signal record, equality (spec: docs/specs/signals.md §2)
- `S/Items/Components/Signal/Connection.cs` — studying: connection definition, wire walk, delivery, link save/load (spec: docs/specs/signals.md §3, §6, §7, §12.1)
- `C/Items/Components/Signal/Connection.cs` — studying: visual signal registration only (spec: docs/specs/signals.md §6)
- `S/Items/Components/Signal/ConnectionPanel.cs` — studying: load by index, disconnected wires, panel save (spec: docs/specs/signals.md §12.1)
- `V/Items/Components/Signal/ConnectionPanel.cs` — studying: panel network event (spec: docs/specs/signals.md §14)
- `C/Items/Components/Signal/ConnectionPanel.cs` — studying: client panel event (spec: docs/specs/signals.md §14)
- `S/Items/Components/Signal/Wire.cs` — studying: wire ends, connect rules, cross-sub clearing, nodes format (spec: docs/specs/signals.md §4, §12.2)
- `V/Items/Components/Signal/Wire.cs`, `C/Items/Components/Signal/Wire.cs` — todo: wire network/visuals belong to the wiring interaction spec (named in docs/specs/signals.md §14)
- `S/Items/Item.cs` — studying: connection lookup, send by name/connection, step guard, recipient trail, deferred delivery (spec: docs/specs/signals.md §3.2, §5, §8)
- `S/Items/Components/ItemComponent.cs` — studying: generic signal inputs, IgnoreSignals, broken update (spec: docs/specs/signals.md §7.1, §13)
- `S/Items/Components/Power/PowerTransfer.cs` — studying: junction-box signal pass-through (spec: docs/specs/signals.md §9)
- `S/CircuitBox/CircuitBoxConnection.cs` — studying: bridge interface only (spec: docs/specs/signals.md §10)
- `S/Items/Components/Signal/WifiComponent.cs`, `V/…/WifiComponent.cs`, `C/…/WifiComponent.cs` — studying: wireless transmission, channels, chat link, sync (spec: docs/specs/signals.md §11, §14)
- `S/Networking/ChatMessage.cs` — studying: radio text length/garbling as used by wifi (spec: docs/specs/signals.md §11.4)
- .NET runtime number formatting (dotnet/runtime v8.0.0, MIT) — reference only, no code ported (spec: docs/specs/signals.md §15)

## Implementation status (Abyssal)

Implemented from this spec only in `crates/abyssal-sim/src/sim/signals/` (`mod.rs`
record, bus, send/walk, deferral, junction boxes; `text.rs` §15; `wifi.rs` §11;
`api.rs` entry points) and `crates/abyssal-sim/src/sim/items.rs` (the unified item
loop and delivery into an item's components, `game-loop.md` §3.3). Tests:
`crates/abyssal-sim/tests/signals.rs` (hand-written fixtures), unit tests in
`text.rs`, `generic.rs` and `logic.rs`, and the ignored install test
`every_install_sub_runs_signals` in `tests/real_subs.rs` (301 subs × 300 ticks:
25 709 signal components, on average 68 walks and 22 deliveries per sub and tick,
no deferrals or drops; R-29 288 walks/tick, Azimuth 227, Humpback 187, Dugong 168).

- §2 record (`Signal`: value, step, sender as a character entity, source as the
  item's index in the power net, power, strength, creation time filled on the first
  send; `Signal::equals` is the §2 equality, `==` the structural one of §8.3).
  §2.1 near-equality exactly as specified (divide, modulo and tan guards, delay
  merge, signal equality). §3.2 lookup (first exact name). §3.3/§6 walk in wire-set order with the
  same-item skip and the parallel-wire skip. §5 send by name and by connection with
  trail clearing, step count, duplicate guard and chain limit. §7 delivery to every
  modelled component in component order with `IgnoreSignals`. §7.1 the full table
  (`signals/generic.rs`): each component's rule is fixed when the item is built and
  the generic input is applied once per component, on its first slot, before its
  own handlers, to that component's active flag (powered part, vent, or signal
  component); Steering's own `velocity_in` skips the default; Engine/Sonar
  handlers plug in after their powered slot ("default first"). `use`/`activate`/
  `trigger_in` reach a no-op hook until item use exists. §8.2 trails and §8.3
  deferred sets in the `SignalBus` resource; the deferred stage runs in
  `TickSet::Deferred` (yield in the stage of the tick that deferred, delivery in the
  next tick's stage; a deferral made inside the stage counts as having yielded).
  §9 junction-box pass-through (reachability computed on demand, never stale, as in
  `power.md` §16 assumption 7; broken or missing recipients skipped entirely, the
  start connection always in the set, a walk only from a box with condition > 0). §11 wifi (channels, same team "None", receiver's
  cross-team flag, `signal_out` connected or chat-linked, sender's range, strength
  with the receiver's range, trail loop check that skips the receiver completely
  including the trail merge, trail merge, `set_channel`, `set_range`). §13 receiving ignores activity/condition; updates do not run at
  condition ≤ 0 unless `UpdateWhenBroken`. §15 float/double text (digit limit
  max(digits, 9) / max(digits, 17): `1e8` → `100000000`, `1e9` → `1E+09`), float parse,
  integer parse, the "any" style shared with the pump. Power signals (§12 of
  `power.md`) are recorded in `PowerNet::signals` and sent for real right after each
  powered component's update.
- API (`Simulation`): `send_signal`, `deliver_signal`, `set_signal_log` /
  `take_signal_log` (every walk with tick, item, connection, value, step, source),
  `signal_stats`, `signal_components`, `light`, `press_controller`,
  `enter_terminal_text`, `press_terminal_button`, `press_interface_button`.

Not implemented: connection status effects (§5.2 step 6, §7 step 3, §9.3; status
effects do not exist), last sent/received signals, circuit-box links (§10), chat
(§11.4 step 6, §11.5), teams, jamming and required items of wifi, wire removal during a
walk (§4; wires are not removed during the item stage), cross-sub wire clearing, saving
(§12) and network state (§14).

Assumptions:

1. Send by connection object (custom interface, controller) is done by name (differs
   only for duplicate connection names).
2. Wifi receivers are wifi components of items in the power net (items with
   connections); headsets without a panel never receive (only chat would use them).
3. Components without any model in Abyssal (pickables, weapons, …) have no slot, so
   their generic inputs (active flag, item use) do nothing.
4. The deferred-set duplicate rule compares the value, connection, source and sender;
   the removal at delivery compares the whole record including creation time.

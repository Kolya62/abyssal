# Pumps, vents and oxygen generators (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the three item
components that move water and oxygen inside submarines: the **pump** (moves water into
or out of the hull it stands in), the **oxygen generator** (turns power into an oxygen
flow and divides it among the vents linked to it) and the **vent** (adds that flow to its
hull, and can pull oxygen from linked intake vents). Also the round-start **ballast
neutralisation**, which picks ballast pumps and sets ballast hull water, and the two hull
graph walks these components use. The per-tick **order** comes from `game-loop.md`
(§3.3 item update, §6 power and signals); the hull setters and units come from
`hull-water.md`; power consumption, voltage and the generic consumer rules come from
`power.md` and are referenced, not repeated.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§13 says how).

Related: `hull-water.md` (§1 units, §2.2 water setter, §2.3 pressure, §2.4 lethal
pressure, §2.8 oxygen setter, §4.3 hull lookups, §10 hooks, §12 hull status events),
`power.md` (§2.2 powered fields, §4.2 voltage, §5.1–5.2 consumer rules, §11 repair
adjustment and tinkering, §13 saves), `game-loop.md` (§3.3 item update, §3.4 condition,
§6.3 signals, §8.1 random streams), `submarine-format.md` (§3.1 `linked`, §3.3.2
component elements, item load steps), `random.md` (§3.1 unsynced stream),
`xml-reading.md` (case-insensitive attribute names).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Items/Components/Machines/Pump.cs` (state, properties, update, power draw, signal
  inputs, AI operation, ballast flora infection entry)
- `C/Items/Components/Machines/Pump.cs` (particles, HUD state, client event read/write,
  delayed correction)
- `V/Items/Components/Machines/Pump.cs` (periodic server event, server event read/write)
- `S/Items/Components/Machines/Vent.cs` (state, automatic linking, update, smoothed flow)
- `S/Items/Components/Machines/OxygenGenerator.cs` (output, power draw, vent list,
  distribution, broken update)
- `S/Items/Components/Power/Powered.cs` (overvoltage cap, `HasPower`, OnActive rule,
  `IsActive` side effect — only as used here)
- `S/Items/Components/ItemComponent.cs` (`IsActive`, generic signal inputs, broken
  update, `UpdateWhenInactive` / `UpdateWhenBroken`)
- `S/Items/Components/Repairable.cs` (power adjustment below the repair threshold,
  tinkering strength, stress hooks, `condition_out` — only as hooks)
- `S/Items/Item.cs` (`FindHull`, `OnMapLoaded`, `InWater`, `HasIdentifierOrTags`,
  component update loop)
- `S/Map/Hull.cs` (`GetLinkedHulls`, `GetConnectedHulls`, oxygen setter, `MaxCompress`,
  `PressureBuildUpSpeed`)
- `S/Map/Submarine.cs` (`NeutralizeBallast`, `GetItems`, ballast flora infection)
- `S/Map/MapEntity.cs` (`linkedTo` list, `IsHidden`)
- `S/Items/Components/Machines/Steering.cs` (`NeutralBallastLevel` property)
- `S/GameSession/GameSession.cs`, `C/GameSession/GameModes/TestGameMode.cs`,
  `S/Events/Missions/CombatMission.cs`, `S/Events/Missions/SubmarineEncounterMission.cs`,
  `V/Networking/RespawnManager.cs` (callers of ballast neutralisation)
- `S/Map/Creatures/State/DefendWithPumpState.cs`,
  `S/Characters/AI/Objectives/AIObjectivePumpWater.cs` (pump writers, hooks only)
- `C/Map/Submarine.cs` (editor oxygen-output warning, hook only)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (default values, then
  attributes in element order)
- `S/Timing.cs` (fixed update rate), `L/Utils/MathUtils.cs` (`NearlyEqual`,
  `InverseLerp`, `IsValid`)
- Install data: `Content/Items/Pump/pump.xml`, `Content/Items/OxygenGenerator/oxygengenerator.xml`,
  `Content/Items/Containers/containers.xml`, `Content/Items/Alien/alienitems.xml`,
  `Content/Items/Jobgear/Mechanic/mechanic_talent_items.xml`,
  `Content/Items/Legacy/legacypump.xml`, `Content/Items/Legacy/legacyoxygengenerator.xml`,
  `Content/Map/Outposts/OutpostItems.xml`, `Content/Items/Assemblies/*.xml`,
  `Content/Upgrades/UpgradeModules.xml`, `Content/Talents/**`, the 301 `.sub` files

## 1. Units, time, where it runs

- **Water and oxygen** are areas in px², as in `hull-water.md` §1 (a hull full of air
  holds oxygen = volume).
- **Pump flow** (`MaxFlow`, current flow) is in **px² per tick** at the nominal 60 ticks
  per second: the amount added per update is `flow × dt × 60`, so with dt = 1/60 s one
  update moves exactly `flow` px²; per second that is `flow × 60`.
- **Oxygen flows** (generator output, vent flow) are in **px² per second**; vents add
  `flow × dt` per update.
- **Flow percentage**: −100 (full speed out) … +100 (full speed in).
- **Time**: every component here updates in the item loop with dt = the fixed step
  (1/60 s, `game-loop.md` §1.1). Timers count down by dt.
- **Arithmetic**: 32-bit floats, evaluated left to right as written in the formulas
  (`power.md` §1.2 for helper semantics). The pump amount is `((flow × dt) × 60)`; in f32
  `0.016666668 × 60` rounds to exactly 1.0, but the product is formed with the flow first.
- `lerp(a, b, t) = a + (b − a)·t` (no clamp); `inverse_lerp(lo, hi, v)` =
  clamp((v − lo)/(hi − lo), 0, 1) (returns 1 if v ≥ hi when hi = lo); clamp with NaN
  leaves NaN (`xclamp`, `power.md` §1.2).

### 1.1 Where in the tick

All three components update in **`TickSet::Items`** (`crates/abyssal-sim/src/sim/schedule.rs`,
`game-loop.md` §3 item 6, §3.3), i.e. after `Hulls`, `Gaps` and `Power` of the same tick:

- the voltage a pump or generator reads is **this tick's** solve (`power.md` §1.3);
- the power they **draw** was computed in this tick's solve from their state at the end
  of the previous item loop (flow percentage, active flag), so a change made during the
  item loop affects consumption from the next tick on;
- water a pump moves is seen by hulls and gaps from the **next** tick on (gaps already
  ran); oxygen a vent adds likewise;
- items update in **item-list order**; the generator writes a vent's flow and the vent
  reads it, so if the vent comes **earlier** in the list it uses the value written one
  tick before (one-tick latency, no other effect, §6.3);
- signals arrive synchronously during the sender's update (`game-loop.md` §6.3): a pump
  that already updated this tick acts on a new speed next tick, one that updates later
  acts on it this tick.

All of this is shared code: server, single player **and every client** run it
(clients simulate pumps, vents and generators themselves; §9 lists what is corrected
over the network).

## 2. Common machinery

### 2.1 Which hull an item acts on

A pump or vent acts on its item's **current hull**; the generator only needs to have one.
The current hull is:

- for an item in an inventory: the owner's current hull (the character's, or the
  containing item's);
- otherwise the result of the `FindHull` lookup (`hull-water.md` §4.3, last paragraph) at
  the item's **world position** — the centre of its rect for an item without a body —
  with the previous current hull as the first guess.

It is (re)computed: in the item's map-loaded step (after the whole map is loaded, before
the components' own map-loaded steps), whenever the item is moved or its body moves
(`game-loop.md` §3.3 step 7), and for every item when hulls change at run time
(`hull-water.md` §4.4, §14). Vanilla pumps, vents and generators are fixed in place, so
in practice the lookup runs once after loading. No current hull → the component does
nothing (details per component).

For non-overlapping hulls the result is simply the hull whose rect contains the item's
centre (edges inclusive). With overlapping hulls the entity-grid order decides
(UNVERIFIED in `hull-water.md`).

### 2.2 Linked hulls (pump target level)

The **linked-hull set** of hull H: the hulls reachable from H through editor links
(`linked` attribute of hulls, `submarine-format.md` §3.1 — one room made of several hull
rects), followed recursively, each added once, in depth-first order; **hidden** hulls
(hidden in game, disabled or hidden by a linked entity) are included for the pump. H
itself can appear in the set (a link back to it); the pump skips it explicitly (§3.3).
Install data: 156 of the 420 hulls in `Content/Submarines` carry `linked`.

Links are used **as stored**: loading a submarine fills each entity's link list from its
own `linked` attribute only, so a link written on one hull alone is one-directional
(the walk from the other hull does not see it). Only links that had to be resolved
through an id remap of a linked (docked) submarine are made mutual, and only toward
linkable entities. The editor normally writes the link on both hulls, so saved rooms
are usually symmetric anyway.

### 2.3 Connected hulls (generator vent shares)

`connected(H, budget = 3, skip closed)`: the hulls reached from H through **gaps**.

1. Start with an empty ordered set S and a counter c = 0; **visit** H.
2. Visiting a hull K: add K to S; if c > budget, stop here (K is in S but not expanded).
   Otherwise, for each gap in K's connected-gap list (list order, `hull-water.md` §4.3
   step 7): skip it if its `Open` ≤ 0 (a disabled gap reads 0); for each of its first two
   links, if that hull is not yet in S: c += 1, then visit it.
3. Remove H from the result. The order of the result is the visiting order.

The counter is shared by the whole walk, so the "depth" is really an **expansion
budget**: H and the next three visited hulls expand their gaps; every hull visited after
that is added but not expanded. In a straight chain H–A–B–C–D–E the result is A, B, C, D
(E is never reached). Gap links are those of `hull-water.md` §4.3 (a room-to-outside gap
has one link). Only open gaps count, so a closed door separates rooms.

### 2.4 The power factor

Pumps and generators scale with the device's **voltage** (`power.md` §4.2), capped at
**2** (the overvoltage cap of `power.md` §5.2). Their exact rules differ (§3.3 step 8,
§5.2 step 4); in particular the pump does **not** require the minimum voltage.

## 3. Pump

### 3.1 Attributes, state, defaults

Component element `Pump` (a powered component: all of `power.md` §2.2 applies).

| Field | XML attribute | Default | Saved | Notes |
|---|---|---|---|---|
| flow percentage | `FlowPercentage` | 0 | yes | Setter (§3.2). Intended as a read-out; the prefab value is used as the start value (vanilla weak points use it). |
| max flow | `MaxFlow` | 80 | written (editable) | px² per tick at 100 %. Instance values from subs win over the prefab ("always use instance values"). |
| on | `IsOn` | true | yes (editable) | Same field as `IsActive` (`power.md` §2.2). Always uses instance values. |
| disabled | `Disabled` | false | yes | Pump cannot pump and draws nothing. Always uses instance values. |
| can cause lethal pressure | `CanCauseLethalPressure` | false | no (prefab only) | §3.3 step 12. No vanilla prefab sets it to true. |
| target level | — | none | **no** | Optional 0–100 (% of water), set by signal (§3.4) or by ballast flora (§10). |
| hijacked | — | false | no | Ignores all signals while set (ballast flora, §10). |
| current flow | — | 0 | no | Last computed flow (px²/tick, signed). |
| speed lock timer, active lock timer | — | 0 | no | Set to 0.1 s by signals (§3.4). |
| network timer **[server]** | — | 0 | no | §9.1. |

Read-only values used by status-effect conditionals, sounds and AI:
- `CurrFlow` = |current flow| while active, else 0 (pump sound volume, weak point
  trigger conditionals `currflow gt 0`).
- `IsHullFull` = has a current hull and its water ≥ 1.05 × volume (`hull-water.md` §2.2).
- `HasPower` = active **and** voltage ≥ min voltage (`power.md` §5.2: "pumps add and
  active").
- `IsAutoControlled` = either lock timer > 0 (HUD indicator, AI orders).
- `CurrentBrokenVolume` = 0 if condition % > 10, inactive or disabled; else
  (1 − condition % / 10) × 100 (looping "broken pump" sound volume).
- Deterioration hooks (repair spec): "in use" = |flow %| > 1 and active and `HasPower`;
  stress = |flow %| / 100 while active, else 0; deterioration delay multiplier
  |flow %| / 100.

The component updates **even when inactive** (`UpdateWhenInactive`). It does **not**
update when broken (condition ≤ 0) unless the prefab sets `updatewhenbroken="true"`
(vanilla weak points do); a broken pump runs the default broken update, which only stops
its active sounds **[client]** — timers stop, and the current flow keeps its last value
(so `CurrFlow` and the sound volume read a stale value while broken and active).

**Initial on/off.** Property defaults are applied first, then the element's attributes in
element order (`SerializableProperty`). `IsOn` (default true) and the powered `IsActive`
(default false) write the same field, so a prefab with neither attribute starts in the
state of whichever default is applied **last**. Defaults are applied in the order the
runtime lists the component's public properties: those declared on the most derived
type (the pump's `IsOn`) come before inherited ones (the powered `IsActive` override),
and the property table keeps that order. So such a pump starts **off** (derived from
runtime behaviour that is consistent but not a documented contract; §15). Vanilla
prefabs set `IsOn` explicitly except `alienpump` and the legacy pumps; saved instances
carry both `IsOn` and `IsActive` (same value; the later attribute wins).

### 3.2 Flow percentage setter

1. A NaN or infinite value is **ignored** (old value stays).
2. Clamp to [−100, 100].
3. **Round** to an integer, ties to even (0.5 → 0, 1.5 → 2, −2.5 → −2).

Writers through the setter: load (`FlowPercentage` attribute), target-level control
(§3.3 step 4), "no hull with a target level" (§3.3 step 3), ballast neutralisation (§8),
AI operation (§10), network reads (§9), the HUD slider **[client]**, status effects.
The `set_speed` signal writes the field **without** the setter (§3.4), so it can leave a
fractional value.

### 3.3 Update (item loop, every tick while the item updates)

1. Both lock timers −= dt (no lower clamp).
2. Current flow := 0.
3. **No current hull**: if a target level is set, flow % := 0 (setter). Stop (no network
   timer, no pumping, no effects).
4. **Target level** set: let `w` = current hull water, `v` = current hull volume; for
   every hull of the current hull's linked-hull set (§2.2, hidden ones included) other
   than the current hull itself, add its water to `w` and its volume to `v`. Then
   flow % := (target − w / v × 100) × 10 (setter: clamp ±100, round). The control is
   proportional: full speed beyond 10 points away, zero within 0.05 points (rounding).
   This runs even while the pump is off or disabled. Only the current hull receives the
   water (§3.3 step 11), although the level is measured over the whole linked room.
5. **[server]** network timer (§9.1).
6. If not active, or disabled: stop.
7. If flow % ≤ 0 **and** the current hull's water ≤ 0: stop (nothing to pump out; no
   effects).
8. **Power factor** `p`: 1 if power consumption ≤ 0 or the stored min voltage ≤ 0;
   otherwise the voltage (§2.4); then `p := min(p, 2)`. Note: there is **no** check of
   `HasPower` here — below the min voltage the pump still runs at `voltage ×` speed
   (derived; UNVERIFIED in game, §14). A dead grid (voltage 0) gives flow 0 through
   step 10.
9. **Flow**: `f = flow % / 100 × MaxFlow × p`; if the item is being tinkered with
   (repair spec), `f ×= 1 + tinkering strength × 4`; `f` is multiplied by the item's
   **PumpSpeed** stat (talents; multiplicative, default 1); then
   `f ×= lerp(0.5, 1, condition / max condition)` (50 % flow at condition 0 — reachable
   only with `updatewhenbroken`, 100 % at full).
10. If |f| < 0.01: current flow := 0; stop (no water change, no effects).
11. Current flow := f. **Hull water += f × dt × 60** through the water setter
    (`hull-water.md` §2.2: clamped to [0, 1.05 × volume], so pumping out of a nearly
    empty hull removes only what is there and pumping into a full hull loses the excess;
    the setter also updates pressure and raises the update flag).
12. If flow % > 0 and the hull's water is now **> volume** (overfull): hull pressure +=
    **30 × dt** (raw write, no clamp; `hull-water.md` §2.3); and if
    can-cause-lethal-pressure: lethal pressure += **15 × dt** (the hull's pressure
    build-up speed; setter clamps to 0..100, `hull-water.md` §2.4). The pressure rise
    repeats every tick while the hull stays overfull and the pump keeps pushing, even when
    the setter clamped the water at 1.05 × volume, so the pressure height grows without
    bound until the water drops to the volume (then the setter resets it to the level).
13. Apply the component's **OnActive** status effects with dt.
14. **[client]** Particles: while the current flow is negative, every "pump out" emitter
    whose position (item rect top-left + emitter offset, local coordinates) is **at or
    below** the hull's surface emits; while positive, every "pump in" emitter emits;
    velocity scaled by lerp(0.5, 1, current flow / max flow), rotated and mirrored with
    the item. Emitters draw from the unsynced stream (`random.md` §3.1).
    Code: `crates/abyssal/src/view/machine_particles.rs` (2026-12-22).

The pump does not read the gap data and moves water only in its own hull; the gaps carry
it on (`hull-water.md` §7). Pumping **in** draws from an unlimited outside reservoir, and
pumping **out** destroys water: there is no outside connection check and no depth term.

### 3.4 Signal inputs

Connection names are compared exactly (case-sensitive). The pump replaces the generic
input handling entirely: `set_state`, `activate`, `use`, `trigger_in` do nothing on a
pump. While **hijacked**, every input is ignored.

| Input | Effect |
|---|---|
| `toggle` | active := not active, for **any** value, including "0" (unlike the generic `toggle`, which needs a non-"0" value); active lock := 0.1 s. |
| `set_active` | active := (value ≠ "0"); active lock := 0.1 s. |
| `set_speed` | If the value parses as a number (§3.5): flow % := clamp(value, −100, 100) **without rounding** (field write, not the setter; a NaN passes the clamp); target level := none; speed lock := 0.1 s. Unparsable → ignored. |
| `set_targetlevel` | If the value parses: target level := inverse_lerp(−100, 100, value) × 100 (so −100 → 0 %, 0 → 50 %, 100 → 100 %, clamped); speed lock := 0.1 s. Does **not** change the active state. Unparsable → ignored. |
| `power_in` | Power only (`power.md`). |

Effects happen at once (the field changes during the sender's update); the pump uses
them at its next update (same tick if it comes later in the item list). Setting the
active flag false also zeroes the current power consumption (`power.md` §2.2).

Vanilla senders: the nav terminal's `velocity_y_out` to ballast pumps' `set_speed`
(steering spec), water detectors and logic circuits (`set_active`, `set_targetlevel`),
buttons (`toggle`). Outputs: the pump component sends none; `condition_out` is sent by
the item's repairable component (repair spec: `(int)(condition / (max condition ÷
max-repair multiplier) × 100)` as a string, every repairable update).

### 3.5 Number parsing of signal values

Signal values are strings. "Parses as a number" = .NET single-precision parse with the
**invariant culture** and the "any" number style: optional leading/trailing white space,
leading or trailing sign, parentheses for negative, decimal point `.`, group separator
`,` (ignored: "1,000" = 1000), exponent (`1e2`), currency symbol `¤`; also the invariant
symbols `NaN`, `Infinity`, `-Infinity` (case-insensitive in current .NET). Values out of
range saturate to ±infinity (then clamp to ±100). The exact accepted set belongs to the
signal spec; UNVERIFIED in detail (§14). Consequences here: "NaN" on `set_speed` makes
the flow NaN: the water setter ignores the NaN amount, and the draw rule (§3.6) stores a
NaN current consumption; NaN is not ≥ 0, so the classification pass (`power.md` §4.3)
registers the pump's power-in as a source of its grid (output 0) instead of adding a
load, and leaves the stored NaN in place. Without other loads the grid then reads
voltage 1000 (`power.md` §4.6; the pump's own factor still caps at 2). "NaN" on
`set_targetlevel` sets a NaN target, which the setter then
ignores every tick (flow stays where it was).

### 3.6 Power draw

Replaces the default rule of `power.md` §5.1. For the pump's power-in connection: 0 if
inactive or disabled; otherwise `power consumption × |flow %| / 100`, then × the repair
adjustment `lerp(1.5, 1, condition / max condition)` while the item is below its repair
threshold (`power.md` §11; vanilla threshold 80 % for `pump`, `smallpump`). The rule
itself stores the result as the current power consumption before returning it (so the
store happens whatever the classification does next: a NaN stays, §3.5; tinkering
overwrites it with 0 afterwards). For any other connection, or while inactive or
disabled: 0, and nothing is stored by the rule.

**Repair threshold** (shared by §3.6 and §5.4): the item's **first** `Repairable`
component decides. Its `RepairThreshold` defaults to **80** when the prefab element lacks
the attribute; a legacy `showrepairuithreshold` attribute (or, failing that,
`airepairthreshold`) on the prefab element overrides it; a saved instance's
`RepairThreshold` overrides both. "Below" is strict: condition percentage **relative to
the default max condition** < threshold, where that percentage is condition ÷
(max condition ÷ the item's `MaxRepairConditionMultiplier`) × 100 (multiplier default
1, raised by talents; a repaired-beyond-maximum item can read above 100 %). The lerp
itself uses condition ÷ max condition. No `Repairable` → no adjustment. Install data: no
install sub saves `MaxRepairConditionMultiplier` or a legacy threshold attribute; 49
`Repairable` elements in `Content/Items` omit `RepairThreshold` (default 80). Tinkering makes
the input load 0 and the voltage 1 (`power.md` §11). A broken pump has no grid
(`power.md` §4.9), so its draw is not counted and its voltage decays.

So power draw follows the **requested** speed (even when the pump moves nothing because
the hull is empty or full, or because the voltage is low), while the flow follows the
**voltage** too.

### 3.7 Vanilla data

| Identifier | File | MaxFlow | Power (kW) | MinVoltage | Other |
|---|---|---|---|---|---|
| `pump` | pump.xml | 600 | 300 | 0.3 | `IsOn="true"`; repair threshold 80 |
| `smallpump` | pump.xml | 100 | 60 | 0.3 | `IsOn="true"`; repair threshold 80 |
| `pipeweakpoint1_water` (+ variant `pipeweakpoint2_water`) | pump.xml | 500 | 0 | (0) | `FlowPercentage="100"`, `updatewhenbroken`, `VulnerableToEMP="false"`, `cancauselethalpressure="false"`; active while condition < 20 **and** `IsHullFull` = false (activity conditionals, `game-loop.md` §3.3 step 5.1); no connection panel |
| `wallpipeweakpoint` (variant of the above) | pump.xml | 300 | 0 | (0) | inherits the weak point setup |
| `portablepump` | mechanic_talent_items.xml | 500 | 60 | 0.3 | `IsOn="false"`; no `power_in`; voltage 1 set by an effect while it holds a battery (stored voltage, `power.md` §4.2 rule 5) |
| `skyholderartifact` | alienitems.xml | 400 | 10 | (0.5) | `IsOn="False"`, `FlowPercentage="-100"`; switched by InWater/NotInWater effects |
| `alienpump` | alienitems.xml | 6000 | 300 | 0.3 | not selectable |
| legacy `pump` / `smallpump` | legacypump.xml | 500 / 100 | 300 / 60 | 0.3 | no `IsOn` attribute |

`(0)`: min voltage reads 0 because consumption is 0 (`power.md` §2.2). Upgrade
`increasemaxpumpflow` (3 levels): MaxFlow +10 %, power consumption −5 % per level
(upgrade spec). Talents give `PumpSpeed` ×1.2 (captain, to items tagged `pump`) and ×1.1
(mechanic) (talent spec).

Saved instances in the 301 install subs override MaxFlow freely: `smallpump` 100 (490
instances), 200 (39), 150, 250, 300, 500, 50, 0.1, up to 2000; `pump` 600 (39), 300 (18,
e.g. Humpback), 450 (15), 400, 375, 200; weak points 300/500. `FlowPercentage` is saved on
477 of 779 pumps: −100 on 442 (bilge and airlock pump assemblies), 100 on 27, 10 on 8.
Every saved pump carries `IsOn`; 582 also `IsActive`; 251 a `Voltage`. 47 pumps in
`Content/Submarines` carry the `ballast` tag (36 `pump`, 11 `smallpump`).

## 4. Vent

### 4.1 Attributes and state

Component element `Vent` (a plain item component, **not** powered; no power draw).

| Field | XML attribute | Default | Saved | Notes |
|---|---|---|---|---|
| max flow to other vents | `MaxOxygenFlowToOtherVents` | 0 | no | > 0 makes this an **intake**: linked vents may pull from its hull (§4.3 step 5). |
| flows to hull | `ShouldOxygenFlowToHull` | true | no | false: the vent's flow is not added to its hull (tank lockers). |
| fixed pull | `FixedOxygenConsumptionFromOtherVents` | 0 | no | > 0: pull this fixed rate from linked intakes regardless of oxygen levels. |
| auto-link spec | `LinkWithOtherVentsIdOrTag` | "" | yes (editable) | Comma list of identifiers or tags; §4.2. |
| oxygen flow | — | 0 | no | px²/s, written by the generator; setter clamps below at 0; decays 1000/s (§4.3 step 8). |
| flow from other vents | — | 0 | no | Recomputed every update. |
| blocked time | — | 0 | no | Seconds; while > 0 the total flow reads 0. Written by status effects. |
| smoothed total flow | — | 0 | no | Sound and animation only (§4.3 step 6). |
| last flow time | — | 0 | no | Game clock (seconds) of the last update with flow. |
| auto-linked | — | false | no | §4.2. |

**Total flow** = 0 while blocked time > 0, else oxygen flow + flow from other vents.
`OxygenFlow` and `TotalOxygenFlow` are readable by conditionals.

The vent is made **active** at construction; the generic signal inputs of item
components (`toggle` with a non-"0" value, `set_active`, `set_state`) can switch it, and an
oxygen generator sets it active again every time it feeds it (§5.3). It does not update
while inactive or broken (default broken update).

### 4.2 Automatic linking

Runs once per vent, in the vent's map-loaded step, or at its first update if it could not
run then. Skipped (and retried at the next update) while the editor screen is selected
(sub editor **test mode** is not the editor and does link) or while the item has no
submarine; skipped permanently when the spec is empty. Steps:

1. Mark the vent auto-linked.
2. Remove **every** existing link of the vent (both directions) except links to vents that
   are themselves already auto-linked (so the result does not depend on which of two
   auto-linking vents loads first).
3. For every item of the vent's submarine (the call also asks for connected submarines of
   the same type, but a submarine's items run their map-loaded step before its linked
   submarines are loaded and docked, and a shuttle's before it docks, so no submarine is
   connected yet; only a vent created in play could find some, and no vanilla item with
   the spec can be mounted in play), in global
   item-list order, other than the vent itself, whose prefab identifier or any tag is in
   the spec: append it to the vent's link list and the vent to its link list. (Link lists
   are plain lists; a pair can end up linked twice when two auto-linking vents match each
   other — no vanilla case, §11.)

Install data: plain `vent` instances carry an empty spec (650) or none (497); tank
lockers and shelves (`divingsuitlocker`, `oxygentankshelf2`, 266) use `oxygengenerator`;
`intakevent` (14) uses `vent,oxygentankrefiller`. Ordinary vents are linked to the
generator by the sub's `linked` attributes instead (e.g. Humpback: one generator linked
to nine vents).

Appending changes the **generator's** link order: links made here come after the links
loaded from the sub, which decides the order of the generator's vent list (§5.3; only
float summation order depends on it).

### 4.3 Update (item loop, while active)

1. Blocked time −= dt.
2. If the item has no current hull, or the item is **in water**: stop. (No decay of the
   oxygen flow in this case.) In water = for an item without an enabled body and without
   in-water effects (vanilla vents): its hull has water > 0 and the item's centre Y lies
   **below** the hull's simulation surface (`hull-water.md` §2.5) — a submerged vent
   delivers nothing, and the generator's share for it is lost.
3. If not auto-linked yet: try automatic linking (§4.2).
4. If the total flow (blocked time, current oxygen flow and **last tick's** flow from
   other vents) > 0: apply the OnActive status effects with dt.
5. **Pull from intakes.** Flow from other vents := 0. For each linked entity in link-list
   order that is an item with a current hull and a vent component whose max flow to other
   vents > 0 (an intake): the wanted rate `r` is
   - if this vent's fixed pull > 0: the fixed pull, but only if the intake hull's oxygen
     > fixed pull × dt (else 0);
   - else, if this vent flows to its hull: the intake hull's **whole oxygen amount**
     (px², used as a rate) if the intake hull's oxygen % > this hull's oxygen %
     (`hull-water.md` §2.1: 100 % for a zero-volume hull), else 0;
   - else 0;
   then `r := min(intake's max flow to other vents, r)`; if r > 0: intake hull oxygen −=
   r × dt (setter) and flow from other vents += r. Neither the intake's blocked state nor
   whether the intake is submerged is checked.
6. **Smoothed total flow** (sound/animation): if the total flow (now with the new pull)
   > 0: smoothed := total, last flow time := now; otherwise, once more than 1 s of game
   time has passed since the last flow: if smoothed > 1, smoothed := lerp(smoothed, 0,
   10 × dt), else smoothed := max(smoothed − dt, 0).
7. If this vent flows to its hull: **hull oxygen += total flow × dt** (setter: clamped to
   the volume, `hull-water.md` §2.8).
8. Oxygen flow := max(oxygen flow − 1000 × dt, 0).

Pulled oxygen is removed from the intake hull even when this vent is blocked or does not
flow to its hull (then it is simply lost; lockers use it only as the trigger for their
refill effects). A vent with no generator and no intake does nothing but count down.

### 4.4 Vanilla data

| Identifier | File | Vent attributes | Notes |
|---|---|---|---|
| `vent` | oxygengenerator.xml | none | `allowedlinks="oxygenerator"`; sound volume and fan animation from the smoothed flow (fan spins while smoothed > 10) |
| `loosevent` | oxygengenerator.xml | none | tags `vent,hidden` |
| `intakevent` | oxygengenerator.xml | max to others 10 000, auto-link `vent,oxygentankrefiller` | intake |
| `divingsuitlocker`, `oxygentankshelf2` | containers.xml | auto-link `oxygengenerator`, flows to hull false, fixed pull 10 | OnActive effects refill contained tanks (+1 condition per second while the total flow > 0) |
| `toxinsvent` | alienitems.xml | none | alien ruin device; its own effects, no generator |

## 5. Oxygen generator

### 5.1 Attributes and state

Component element `OxygenGenerator` (powered; `power.md` §2.2 applies).

| Field | XML attribute | Default | Saved | Notes |
|---|---|---|---|---|
| generated amount | `GeneratedAmount` | 400 | yes (editable) | Setter clamps to [−10 000, 10 000]. Always uses instance values. Output = amount × 100 px²/s at full power and condition. |
| current flow | — | 0 | no | px²/s produced this tick (`CurrFlow`: sound volume, conditionals). |
| vent list | — | none (not built) | no | (vent, share volume) pairs, §5.3. |
| total volume | — | 0 | no | Sum of share volumes. |
| vent refresh timer | — | uniform [0, 5) s | no | Drawn from the **unsynced** stream at construction (`random.md` §3.1); consumes one draw per generator. |

Made active at construction (after defaults and prefab attributes are applied); a saved
`IsActive` attribute is applied later by the sub load. "In use" for deterioration: current
flow > 0.1.

### 5.2 Update (item loop, while active and not broken)

1. Apply OnActive effects by the generic powered rule (`power.md` §5.2: every tick if
   both current and nominal consumption ≤ 0, else only while voltage > the stored min
   voltage). This happens before any other check.
2. Current flow := 0.
3. No current hull: stop.
4. If power consumption > 0 and not `HasPower` (voltage < min voltage): stop.
5. Current flow := min(voltage if power consumption > 0 else 1, 2) × generated amount ×
   100, then × (condition / max condition)² (e.g. condition 80 % → 64 % output, 30 % →
   9 %). The voltage factor is **absolute**, not relative to the min voltage:
   with the vanilla min voltage 0.5 the output jumps from 0 to 50 % at voltage 0.5,
   rises linearly to 100 % at 1, and to 200 % at voltage ≥ 2.
6. Distribute (§5.3) with the current flow.

**Broken** (condition ≤ 0): the broken update sets the current flow to 0 (and stops the
sounds **[client]**); vents are not written, so their flow decays at 1000/s. **Inactive**
(a status effect or a generic `set_active`/`set_state`/`toggle` input wired by a mod; the
vanilla generator has only `power_in` and `condition_out`): no update at all, the
current flow keeps its last value, the power draw is 0, vents decay.

### 5.3 Vent list and distribution

**Building the list** (`GetVents`):

1. Total := 0; list cleared.
2. For each entity in the generator item's link list (list order) that is an item with a
   **vent component** whose item has a current hull: total += that hull's volume; append
   (vent, hull volume). Any vent component counts: plain vents, intakes, tank lockers
   and shelves (which then take a share they do not put into their hull, §4.3 step 7).
3. For each list entry i in order: for each hull X of `connected(vent hull, 3, skip
   closed)` (§2.3) in order: if **another entry** (a different vent object) has X as its
   current hull, skip X; else total += X's volume and entry i's volume += X's volume.
   A room without a vent but connected to two vent rooms is counted for both (and twice
   in the total); two vents in the same room each count that room.

**Distributing** (each generator update with power):

1. If the list was never built, or the refresh timer < 0: build it and set the timer to
   **5 s**. Then timer −= dt. Because the list does not exist at the first update, the
   first build happens at the first powered update and resets the timer to 5 s, so the
   random start value is discarded (unless something built the list earlier, §10);
   afterwards the list is rebuilt every 5 s of **powered** updates (the timer only runs
   in this step).
2. If the list is empty or the total ≤ 0: stop.
3. For each entry whose vent item currently has a hull: vent oxygen flow := current flow
   × entry volume / total (setter: negative → 0); vent active := true. Entries whose vent
   lost its hull keep their share in the total (that share is not delivered).

The shares are **by hull volume** (the vent's own room plus the vent-less rooms reachable
through open gaps within the budget), recomputed every 5 s, so opening or closing doors
changes the distribution with up to 5 s delay. Shares are written as **rates**; the vent
turns them into oxygen with its own dt (§4.3 step 7) and decays them by 1000/s between
writes.

A helper used by the editor (§10) returns, for a given vent, generated amount × 100 ×
entry volume / total (nominal output, ignoring voltage and condition), building the list
first if it does not exist.

### 5.4 Power draw

Replaces `power.md` §5.1 for the generator's power-in: 0 if inactive; otherwise power
consumption × the repair adjustment (`lerp(1.5, 1, condition / max condition)` below the
repair threshold, §3.6; vanilla 80 %). It does **not** depend on the output, the voltage or the
vents. Other connections: 0.

### 5.5 Vanilla data

| Identifier | File | Power (kW) | MinVoltage | GeneratedAmount | Notes |
|---|---|---|---|---|---|
| `oxygenerator` | oxygengenerator.xml | 1000 | 0.5 | (400) | tags `oxygengenerator,oxygentankrefiller,…`; repair threshold 80; OnContaining effect refills tanks while voltage > 0.1 |
| `shuttleoxygenerator` | oxygengenerator.xml | 1000 | 0.5 | (400) | same model |
| `outpostoxygenerator` | OutpostItems.xml | 1000 | 0.5 | 5000 | outposts |
| legacy `oxygenerator` | legacyoxygengenerator.xml | 1000 | 0.5 | (400) | |

Saved instances: `oxygenerator` 400 (29), 1750 (2), 500 (2); `outpostoxygenerator`
5000 (22), 400 (3); `shuttleoxygenerator` 400/300/600; wrecked variants 400/600.

Because the generator carries the tag `oxygentankrefiller`, an intake vent auto-links to
it (§4.2), and the generator then lists the intake vent as one of its vents.

## 6. Interplay and order

### 6.1 Water

- Pumps write hull water through the setter during the item loop; the next tick's hull
  update eases the surface, and the next gap runs move the water on (`hull-water.md` §3,
  §7). Overfull pressure (+30/s) is what lets a ballast pump push water up through a
  vertical gap into an upper tank (`hull-water.md` §7.3 step 1).
- Ballast trim: the nav terminal sends `set_speed` to ballast pumps every tick (steering
  spec); buoyancy reads the total hull water (`hull-water.md` §9).

### 6.2 Oxygen budget of a hull per second

oxygen change ≈ Σ(vent total flows into it) − 0.3 (deterioration) − 700 × breathing
characters − fire use − intake pulls − exchange through gaps (`hull-water.md` §6,
§10). All through the clamped setter.

### 6.3 Generator → vent latency

Generator before the vent in the item list: the vent adds this tick's share, then decays
it by 1000 × dt; the generator overwrites it next tick before the vent runs. Vent before
the generator: the vent adds the share written last tick. Either way a steady output
reaches the hull in full; only start/stop is shifted by one tick.

## 7. Network and save state

### 7.1 Pump network events

Pumps are server-serialisable and client-serialisable entities.

**Server → client** (`ServerEventWrite`): flow % as a ranged integer in [−10, 10] =
**(int)(flow % / 10)** (truncation toward zero: 37.5 → 3 → client gets 30), active bit,
hijacked bit, disabled bit, target-level-present bit, then the target level as a 32-bit
float if present. (Wire encoding of ranged integers: networking spec.) Sent:
- every **5 s** from the pump update step 5, on the server only, while the pump has a
  hull and is not broken (timer −= dt; when ≤ 0, send and reset to 5);
- when `Disabled` changes (timer := min(timer, 0.5));
- when `Hijacked` changes (unless submarines are unloading);
- on AI operation that changes the state, on ballast flora infection;
- after every client event (echo).

**Client → server** (`ClientEventWrite`, after the player clicks the power button or
moves the slider): flow % as (int)(flow % / 10) in [−10, 10], active bit. The server, if
the client may access the item: logs changes, clears the target level unless the speed
lock is running, applies flow % (× 10, setter) and the active flag; always echoes an
event.

**Client receive**: if the client changed the pump within the last **1 s** (correction
delay), the message is stored and applied later (delayed correction); otherwise flow %
(setter), active, hijacked, disabled and target level are applied at once.

HUD **[client]**: the slider maps 0…1 to −100…100 in steps of 0.05 (= 10 %), is disabled
while the speed lock runs or the pump is off; the power button is disabled while the
active lock runs and clears the target level; the power light flashes once per second
while active without power or while disabled. Layout and texts: UI spec.

### 7.2 Vents and generators

**Not** network entities. Their state is computed locally on every machine from the
same links, voltages and hulls; hull oxygen is corrected through hull status events
(`hull-water.md` §12). The generator's refresh timer starts from an unsynced draw, but is
discarded at the first build (§5.3), so machines normally agree; vent share timing can
still differ by a tick.

### 7.3 Saved attributes

Saveable properties are written when they differ from the default, editable ones always
(`power.md` §13.1, `submarine-format.md` §3.3.2):

| Element | Attributes (as written by the game) |
|---|---|
| `Pump` | `FlowPercentage` (if ≠ 0), `MaxFlow`, `IsOn`, `Disabled` (if true), plus the powered set: `MinVoltage`, `PowerConsumption`, `VulnerableToEMP`, `IsActive`/`CurrPowerConsumption`/`Voltage` if ≠ default |
| `Vent` | `LinkWithOtherVentsIdOrTag` (always, may be "") |
| `OxygenGenerator` | `GeneratedAmount`, plus the powered set |

Not saved: target level, hijacked, lock timers, current flows, vent oxygen flow and flow
from other vents, blocked time, generator vent list and timer. A loaded pump therefore
loses its target level (keeps the last flow %) and generators rebuild their lists at the
first powered update. Example, Humpback: `<Pump MaxFlow="300" IsOn="True" MinVoltage="0.3"
PowerConsumption="300" IsActive="True" VulnerableToEMP="True" … />`,
`<OxygenGenerator GeneratedAmount="400" MinVoltage="0.5" PowerConsumption="1000"
IsActive="True" … />`.

## 8. Ballast neutralisation (round start)

`NeutralizeBallast` sets the ballast tanks so a submarine starts roughly neutrally
buoyant. Called once per submarine after it is positioned: at round start in
`GameSession` (all start-position paths), by the sub editor's **test mode** for every
loaded submarine, by combat and submarine-encounter missions for their subs, and by the
respawn manager for the respawn shuttle **[server]**. Not called per tick.

1. Skip unless the submarine's physics body is **dynamic** (outposts, wrecks and other
   static subs are skipped).
2. **Neutral level** `n`: start at 0.5; for every item of this submarine (item-list
   order) with a steering component, `n` := its `NeutralBallastLevel` (setter clamps to
   0..1, default 0.5). The original counts the engines and pumps wired to each terminal
   to prefer the main one, but the comparison never updates its running best, so **the
   last steering item in the item list wins** (derived quirk; reproduce: last wins).
3. **Ballast hulls**: for every item of this submarine with a pump component, a current
   hull and a **connection panel** (weak points have none): if the item has the tag
   `ballast` or its current hull's room name contains "ballast" (case-insensitive, raw
   room-name string, e.g. `roomname.ballasttank1`): flow % := 0 (setter; the target
   level is not cleared), add its hull to the ballast set (each hull once).
4. Over all hulls of this submarine (hull list): `V` = total volume, `E` = water in hulls
   that are **not** in the ballast set.
5. `n := (n − E / V) × 0.9`.
6. Each ballast hull: water := its volume × n (setter: a negative `n` gives 0; NaN when
   V = 0 is ignored).

The ballast hulls are found from the **pumps**, so a ballast tank without a pump keeps its
water. Install data: Steering `NeutralBallastLevel` in subs ranges 0.31…0.65 (0.5 on 23
terminals, Humpback 0.386); room names containing "ballast": `roomname.ballast`,
`roomname.ballasttank1…4`, `roomname.frontballast`, `roomname.rearballast`,
`roomname.droneballast`, `RoomName.Ballast`.

Abyssal hook: the submarine view (test-mode equivalent, `hull-water.md` §8.5) calls this
once after loading when it runs the simulation with a dynamic body; full round start
belongs to the game-session spec.

## 9. Edge cases

| Case | Behaviour |
|---|---|
| Pump without hull | Does nothing; with a target level its flow is forced to 0. |
| Pump inactive | Still updates (timers, target-level flow); no pumping, no draw. |
| Pump disabled | Same as inactive for pumping and draw; HUD light flashes. |
| Pump broken (no `updatewhenbroken`) | No update; current flow frozen; no grid → no draw. |
| Pump below min voltage | Pumps at voltage × speed (§3.3 step 8); `HasPower` false (no deterioration, HUD light flashes, no ballast flora infection). |
| Pump overvoltage | Flow × up to 2; draw unchanged (`power.md` §5.2). |
| Pump with consumption 0 or stored min voltage ≤ 0 | Power factor 1 regardless of voltage. |
| Pumping out of an empty hull | Step 7 stops; no effects; a hull with a little water is emptied exactly to 0 by the clamp. |
| Pumping into a hull at 1.05 V | Water unchanged (clamp); pressure +30/s every tick (unbounded); lethal +15/s only if can-cause-lethal (never in vanilla). |
| Target level on a hull with volume 0 | Percentage NaN → flow setter ignores it. Not present in vanilla. |
| `set_speed` "NaN" / "Infinity" | NaN flow (§3.5) / clamped to ±100. |
| Fractional flow from `set_speed` | Kept until a setter write; network sends the truncated tens. |
| Vent in water | Delivers nothing; its flow does not decay; generator share lost. |
| Vent without hull | Nothing; the generator skips it when distributing but still counts its share if it had a hull at the last build. |
| Vent blocked | Total 0 → nothing added, no OnActive effects, but intake pulls still remove oxygen. |
| Hull oxygen full | Vent additions are clamped away. |
| Generator with negative generated amount | Vent flows clamp to 0; nothing is removed. |
| Generator linked to nothing | Builds an empty list every 5 s; no effect. |
| Vents linked twice (duplicate link) | Counted twice in the list (double share, double volume). Only when two auto-linking vents match each other (§4.2); no vanilla case. |
| Vent linked to vents of a docked sub | Possible through auto-linking (connected subs of the same type); the generator in one sub can feed vents in the other if linked. |
| Generator powered by tinkering | Voltage reads 1 (`power.md` §11). Vanilla tinkering does not apply to generators. |

## 10. Other writers and readers (hooks)

- **AI** (`AIObjectivePumpWater`, crew orders): operates pumps with the options
  `pumpout` (active, flow % −100), `pumpin` (active, +100), `stoppumping` (inactive,
  0), creating server events when the state changes (AI spec). Clients never run it.
- **Ballast flora** (`ballast-flora.md` §3, §11): infection picks a random pump of the sub (unsynced
  stream; only pumps tagged `ballast` if any exist) once per second with a probability,
  and infects only if it is on, has power, flow % > 0 and condition > 0. Its defence state hijacks the pumps among its **claimed** items whose hull is the damaged
  branch's hull, and every update sets them to target level 100 if they have a target level,
  else flow % 100 (on/off untouched); exit clears the hijack.
- **Status effects** may write any serialisable property (`FlowPercentage`, `IsOn`,
  `Disabled`, `GeneratedAmount`, …) and the vent's blocked time; conditionals read
  `CurrFlow`, `FlowPercentage`, `IsHullFull`, `CurrentBrokenVolume`, `OxygenFlow`,
  `TotalOxygenFlow`, `SmoothedTotalOxygenFlow`.
- **Repair** (repair spec): power adjustment below the threshold, tinkering speed ×(1 +
  4 × strength) for pumps, stress deterioration from the pump's stress, `condition_out`.
- **Sub editor** **[client]**: a save warning when a vent without auto-link spec has no
  links, and when the nominal oxygen flow into some hull (summed per hull over the
  generator's vents, §5.3 helper) is below 700 (one breathing character). Building the
  list there is the only way the random refresh timer survives (editor only).
- **Sounds/animation** **[client]**: pump loop volume from `CurrFlow`, broken loop from
  `CurrentBrokenVolume`, generator loop from its current flow, vent loop and fan from
  the smoothed total flow.

## 11. What Abyssal must reproduce exactly vs. may change

Exact: every formula and constant of §3.3, §4.3, §5.2–5.4, §8 (including the quirks:
no min-voltage check for pumps, `toggle` on "0", unrounded `set_speed`, pressure +30/s
without bound, last steering wins, lockers and intakes taking generator shares, intake
pull of the whole oxygen amount as a rate, no decay while submerged, first vent-list
build resets the timer), the setter rules, the hull walks of §2.2–§2.3 with their order
and expansion budget, link-list order, the network field encoding of §7.1.
Free: data layout (ECS components for pump, vent, generator state; the vent list may be
cached any way that gives the same shares and float summation order), the client-side
particles and HUD internals, the game clock source for the smoothed vent flow (sound
only).

## 12. Constants

| Name | Value | Where | Meaning |
|---|---|---|---|
| Fixed update rate | 60 | Timing | pump amount = flow × dt × 60 |
| Flow % range | −100 … 100 | Pump | setter clamp; rounds half to even |
| Default max flow | 80 px²/tick | Pump | when the element has none |
| Overvoltage cap | 2 | Powered | pump power factor, generator voltage factor |
| Condition flow factor | lerp(0.5, 1, condition ratio) | Pump | |
| Near-zero flow | 0.01 px²/tick | Pump | below → no pumping, no effects |
| Overfull pressure rise | 30 /s | Pump | pressure height while pumping into an overfull hull |
| Lethal build-up | 15 /s | Hull (`PressureBuildUpSpeed`) | only with can-cause-lethal-pressure |
| Full hull | water ≥ 1.05 × volume | Hull (`MaxCompress`) | `IsHullFull` |
| Tinkering speed | × (1 + 4 × strength) | Pump | |
| Target gain | × 10 per % | Pump | flow % = (target − level) × 10 |
| Target mapping | −100…100 → 0…100 % | Pump | `set_targetlevel` |
| Lock timers | 0.1 s | Pump | after a signal |
| Server event interval | 5 s | V/Pump | periodic state |
| Disabled-change send delay | ≤ 0.5 s | Pump | |
| Network flow quantum | 10 % (truncated) | C/V Pump | ranged integer −10…10 |
| Client correction delay | 1 s | ItemComponent | delayed correction after own input |
| Broken sound threshold | condition 10 % | Pump | `CurrentBrokenVolume` |
| Repair power factor | lerp(1.5, 1, condition ratio) | Repairable | below threshold (vanilla 80 %) |
| Vent flow decay | 1000 /s | Vent | per update, after use |
| Smoothed flow hold | 1 s | Vent | before decaying |
| Smoothed flow decay | lerp × 10 dt above 1, −1/s below | Vent | sound/animation |
| Generated amount default | 400 | OxygenGenerator | |
| Generated amount clamp | ±10 000 | OxygenGenerator | |
| Output scale | × 100 px²/s | OxygenGenerator | per unit of generated amount |
| Condition output factor | (condition ratio)² | OxygenGenerator | |
| Vent list refresh | 5 s | OxygenGenerator | |
| Initial refresh timer | uniform [0, 5) s, unsynced | OxygenGenerator | discarded at first build |
| Connected-hull budget | 3 expansions, open gaps only | OxygenGenerator → Hull | §2.3 |
| Neutral ballast default | 0.5 | Steering / Submarine | |
| Neutral ballast safety factor | × 0.9 | Submarine | |
| Low-oxygen editor warning | < 700 /s per hull | C/Submarine | one breathing character |

All "Matches original behaviour"; Abyssal reproduces them exactly.

## 13. Worked examples

### 13.1 Pump out, full power

`pump` with instance MaxFlow 600, active, flow % −100, voltage 1.0 (consumption 300 > 0,
min voltage 0.3 > 0 → p = min(1, 2) = 1), condition 100/100. Hull 1000 × 300
(V = 300 000) with W = 150 000.
f = −100/100 × 600 × 1 = −600; × lerp(0.5, 1, 1) = 1 → −600. Per tick W −= 600 →
36 000 px²/s; the hull is empty after 250 ticks (4.17 s); on tick 251 step 7 stops (flow
≤ 0 and W = 0). Draw (solve): 300 × 100/100 = 300 kW (condition 100 % ≥ threshold, no
adjustment).

### 13.2 Pump at low voltage and poor condition

Same pump, flow % −50, voltage 0.2 (< min 0.3), condition 60 %.
p = 0.2; f = −0.5 × 600 × 0.2 = −60; × lerp(0.5, 1, 0.6) = 0.8 → −48 px²/tick
(−2880 px²/s). Draw: 300 × 0.5 = 150, × lerp(1.5, 1, 0.6) = 1.2 → 180 kW. `HasPower` is
false (0.2 < 0.3), yet the pump moves water.

### 13.3 Target level over linked hulls

`smallpump` (MaxFlow 100) in bilge hull A (400 × 200, V 80 000, W 20 000) linked to hull
B (400 × 100, V 40 000, W 4 000). Signal `set_targetlevel` = "-20" → target =
inverse_lerp(−100, 100, −20) × 100 = 40 %. Level = 24 000 / 120 000 = 20 %. Flow % =
(40 − 20) × 10 = 200 → clamp 100. Voltage 1, full condition: A gains 100 px²/tick (into A
only). When the combined level reaches 39 %, flow % = 10 → 10 px²/tick; at 39.96 % the
product 0.4 rounds to 0 (step 10 stops pumping; draw 0 kW).

### 13.4 Pumping into an overfull hull

Hull V = 100 000, W = 104 000 (pressure already above the level), `pump` MaxFlow 600,
flow % 100, full power. Tick 1: W := min(104 600, 105 000) = 104 600 > V → pressure +=
30/60 = 0.5. Tick 2: W := 105 000 (clamped), pressure += 0.5. Every later tick: W stays
105 000, pressure += 0.5 (30 per second, unbounded); lethal pressure unchanged
(can-cause-lethal false).

### 13.5 Generator distribution

Hulls (all 200 high): H1 500 wide (V 100 000), H4 250 (V 50 000), H2 250 (50 000),
H3 250 (50 000). Gaps: H1–H4 open door, H2–H3 open door, H4–H2 closed door. Vents v1 in
H1, v2 in H2, v3 in H3; the generator's links in order v1, v2, v3. Generator: generated
amount 400, voltage 1, condition 100 %.

- Build: entries (v1, 100 000), (v2, 50 000), (v3, 50 000), total 200 000.
  v1: connected(H1) = {H4} (H4–H2 closed); H4 hosts no listed vent → v1 = 150 000,
  total 250 000. v2: connected(H2) = {H3}; H3 hosts v3 → skipped. v3: {H2} hosts v2 →
  skipped. Shares 0.6 / 0.2 / 0.2.
- Output: min(1, 2) × 400 × 100 × 1² = 40 000 px²/s → v1 24 000, v2 8 000, v3 8 000
  px²/s → H1 +400, H2 +133.33, H3 +133.33 per tick (generator before the vents in the
  item list).
- Condition 50 %: × 0.25 → 10 000 px²/s total. Voltage 1.5: 60 000. Voltage 0.45
  (< 0.5): 0, vents decay.
- Power lost: v1 decays from 24 000 by 1000/s → zero after 24 s, delivering
  ½ × 24 000 × 24 = 288 000 px² meanwhile (≈ 2.9 × H1's volume, clamped at full).

### 13.6 Intake vent

Intake vent (max to others 10 000) in hull I (V 50 000, O 40 000 → 80 %); vent V in hull
H (V 100 000, O 50 000 → 50 %), linked to the intake, generator share 8 000 px²/s.
V's update: 80 % > 50 % → r = min(10 000, 40 000) = 10 000 → I −= 166.67 this tick,
flow from others = 10 000; H += (8 000 + 10 000) / 60 = 300; V's oxygen flow decays to
8 000 − 16.67 = 7 983.33 (overwritten by the generator). A tank locker linked to the same
intake (fixed pull 10): I −= 10/60 per tick while I holds more than 10/60; the locker's
total flow ≥ 10 > 0 keeps its refill effects running.

### 13.7 Ballast neutralisation

Dynamic sub, last steering item has `NeutralBallastLevel` 0.386. Hull volumes total
V = 2 000 000; non-ballast water E = 40 000; ballast hulls B1 (V 120 000), B2 (V 80 000)
found through ballast-tagged pumps. n = (0.386 − 40 000 / 2 000 000) × 0.9 = 0.366 ×
0.9 = 0.3294. B1 water := 39 528; B2 := 26 352 (f32 rounding aside). The ballast pumps'
flow % := 0.

### 13.8 Wear and output over a round (repair spec §4, §15.5)

Humpback `oxygenerator` (generated amount 400, power 1000 kW, min voltage 0.5, wear
0.125/s after a 120–750 s delay, threshold 80 %, no stress reporter), voltage 1, in a
hull, never repaired. With a delay of 120 s (ticks from the first item update):
- ticks 1–7210: output 40 000 px²/s, draw 1000 kW (the delay runs while the current
  flow > 0.1);
- first wear on tick 7220; condition < 80 % on tick 16 810 (960th step, f32 79.99756):
  output × 0.64 ≈ 25 600, draw 1000 × lerp(1.5, 1, 0.7999756) ≈ 1100 kW;
- < 40 % on tick 36 010 (39.997074): output × 0.16 ≈ 6 400, draw ≈ 1300 kW;
- broken on tick 55 210 (4800 wear steps = 800 s): output 0 (broken update), draw 0
  (broken items leave the grid).

Humpback ballast `pump` (MaxFlow 300, power 300 kW) held at flow % −100 with voltage 1
and a 120 s delay: stress 1 ≥ 0.9 → the multiplier reaches 6 at 100 s; first wear tick
7220; < 80 % on tick 8820 (c 79.875: flow × lerp(0.5, 1, 0.79875) = 0.89937496 → 269.8 px²/tick, draw
300 × lerp(1.5, 1, 0.79875) = 330.1875 kW); broken on tick 15 210 (253.5 s). The same pump at |flow %| 50
runs its delay at half speed and never builds stress (0.5 < 0.9): first wear tick 14 410,
broken on tick 62 400 (1040 s).

## 14. Test plan

Hand-written fixtures (minimal hulls, items with pump/vent/generator components, wires
or direct voltage injection), run one item order at a time:

1. **Flow setter**: −150 → −100; 37.4 → 37; 2.5 → 2; NaN ignored; `set_speed` "37.5"
   keeps 37.5; "NaN" → NaN flow, water unchanged, draw NaN.
2. **Signals**: `toggle` with "0" toggles; `set_active` "0"/"1"; `set_targetlevel`
   "−100"/"0"/"100" → 0/50/100; hijacked ignores all; `set_state` ignored by pumps but
   switches vents.
3. **§13.1–13.4** numbers (amount per tick, fill/empty times, pressure +0.5 per tick
   while overfull, no lethal pressure unless the flag is set; with the flag +0.25 per
   tick).
4. **Power factor**: consumption 0 → factor 1 at any voltage; voltage 3 → factor 2;
   voltage below min still pumps; voltage 0 → no flow, no effects.
5. **Condition**: lerp factor at 0/50/100 (0 only with `updatewhenbroken`); broken pump
   without the flag freezes its current flow.
6. **Target level**: §13.3 including linked and hidden hulls, the self-link skip and the
   0.05 % dead band; no hull → flow 0.
7. **Draw**: pump 300 × |flow|/100 × repair factor; inactive/disabled 0; generator
   constant draw with repair factor.
8. **Connected hulls**: chain of six hulls (budget stops at the fourth), closed door
   blocks, room-to-outside gaps, visiting order.
9. **Generator**: §13.5 shares, output by voltage (0.45/0.5/1/1.5/3) and condition,
   refresh every 5 s (door opened at t = 1 s changes shares at the next build), first
   build at the first powered update, broken → vents decay 1000/s, inactive → frozen
   `CurrFlow`.
10. **Vent**: §13.6; submerged vent (centre below surface) delivers nothing and keeps its
    flow; blocked vent pulls but adds nothing; locker (flows-to-hull false) refill trigger;
    full hull clamps.
11. **Auto-link**: vent with spec matches by identifier and by tag, removes old links
    except to auto-linked vents, appends to the generator's list end; editor skip; docked
    sub of the same type included.
12. **Ballast neutralisation**: §13.7; static sub skipped; last steering wins; pump
    without connection panel ignored; ballast room name without tag; negative level → 0.
13. **Network**: server write truncation (37.5 → 3, −95 → −9), client receive with and
    without the 1 s correction delay, server echo; byte parity in the networking crate.

Parity against the original (Windows build under Wine with a Lua/C# probe or the debug
console; sub editor **test mode**):
- Humpback: log every hull's water and oxygen and each pump's flow/voltage once per
  second for 60 s after start (ballast neutralisation values, ballast trim under the nav
  terminal), compare with Abyssal.
- Drop reactor output so the pump grid sits at voltage ≈ 0.2: check whether ballast
  pumps still move water (confirms §3.3 step 8).
- Oxygen: kill the generator's power, measure how long vents keep adding oxygen (24 s for
  a 24 000/s vent); measure the share of a hull with and without a tank locker linked.

## 15. Open questions / UNVERIFIED

- **UNVERIFIED** pumps work below their min voltage (§3.3 step 8): derived from the
  absence of a power check in the update; verify as in §14 (low-voltage parity run).
- Initial on/off of a pump prefab without `IsOn`/`IsActive` (legacy pumps, `alienpump`):
  **off**, derived from the order in which the runtime lists properties (derived type
  first) and the property table keeps (§3.1). Both are consistent runtime behaviour, not
  documented guarantees; confirm once by spawning a legacy `pump` in the editor.
- **UNVERIFIED** exact set of strings accepted by the signal number parse (§3.5): .NET
  invariant "any" style; verify against the .NET runtime documentation for
  `float.TryParse` and with signal tests in game ("1,5", " 10 ", "(5)", "1e2").
- **UNVERIFIED** tank lockers and shelves take a volume share of the generator output
  (§5.3): derived (no filter on flows-to-hull); verify by measuring vent flow (debug HUD
  / `TotalOxygenFlow` probe) in a room with and without a linked locker.
- **UNVERIFIED** the random refresh offset is discarded at the first build (§5.3):
  derived; verify with a probe printing the generators' refresh times.
- **UNVERIFIED** shipped 1.15.40.0 build identical to the reference commit for these
  files: compare the §14 parity runs.
- Steering's `velocity_y_out` values and the ballast trim loop: steering spec.
- Tinkering strength, repair thresholds, stress deterioration: repair spec.
- Ballast flora infection and defence: `ballast-flora.md`.
- Wire encoding of ranged integers and floats: networking spec.

Corrections for other specs (not applied here): `game-loop.md` §3.5 attributes the
"every 5 s with a random start offset" timer to vents; it belongs to the oxygen
generator's vent-list refresh, and the offset is discarded at the first build (§5.3).
`hull-water.md` §10 says pumps "may add lethal pressure 15 × dt into a full hull": that
needs the prefab flag (never set in vanilla) and the hull overfull (> volume), while the
always-present effect is the +30/s pressure-height rise (§3.3 step 12).

## Ledger notes (to apply)

One line per original file, in the style of `ledger/items.toml` (status `studying`,
`source = "reference"`):

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/Pump.cs` —
  "Pump: flow % setter (clamp, round to even), target level over linked hulls (×10
  gain), flow = %·MaxFlow·min(voltage,2)·talent·lerp(0.5,1,cond), no min-voltage check,
  water += flow·dt·60, overfull pressure +30/s, optional lethal +15/s, draw ∝ |flow|,
  signals toggle/set_active/set_speed/set_targetlevel. (spec: docs/specs/pumps-vents-oxygen.md §3)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Pump.cs` —
  "Pump particles (pump-in/out emitters), HUD slider/power button rules, client event
  (flow/10 truncated + active), delayed correction 1 s. (spec: docs/specs/pumps-vents-oxygen.md §3.3, §7.1)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/Machines/Pump.cs` —
  "Pump server events every 5 s and on change (flow/10 truncated, active, hijacked,
  disabled, optional target level); client event read with access check. (spec: docs/specs/pumps-vents-oxygen.md §7.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/Vent.cs` —
  "Vent: auto-link by id/tag at map load, intake pulls (fixed or whole intake oxygen as
  rate, capped), adds total flow to hull, flow decays 1000/s, no decay when submerged,
  smoothed flow for sound. (spec: docs/specs/pumps-vents-oxygen.md §4)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/OxygenGenerator.cs` —
  "Oxygen generator: output = min(voltage,2)·amount·100·cond², needs min voltage,
  vent shares by hull volume incl. vent-less connected hulls (budget 3, open gaps),
  refresh 5 s (random start discarded), constant draw with repair factor. (spec: docs/specs/pumps-vents-oxygen.md §5)"
- For `ledger/map.toml`, `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs`
  (append to its notes) — "NeutralizeBallast: dynamic subs only, last steering's neutral
  level, ballast hulls from ballast pumps with connection panels, (n − dry-water
  fraction)·0.9. (spec: docs/specs/pumps-vents-oxygen.md §8)"
- For `ledger/map.toml`, `Barotrauma/BarotraumaShared/SharedSource/Map/Hull.cs` (append)
  — "GetLinkedHulls (recursive editor links) and GetConnectedHulls (gap walk with shared
  expansion budget) as used by pumps and oxygen generators. (spec: docs/specs/pumps-vents-oxygen.md §2.2–2.3)"

## Implementation status (Abyssal)

Implemented in `crates/abyssal-sim/src/sim/machines/` (`mod.rs`: building, `ItemLinks`
and `BallastInfo` resources, systems, signal entry, ballast neutralisation, snapshots;
`pump.rs`; `oxygen.rs`: vents and generators; `hulls.rs`: §2.1–2.3) and in the power
consumer rules (`power/device.rs` `MachineDraw`, `power/build.rs` repair threshold).
Tests: `crates/abyssal-sim/tests/machines.rs` (hand-written fixtures), unit tests in the
modules, and the ignored install test `every_install_sub_runs_pumps_vents_and_oxygen`
in `tests/real_subs.rs`.

- §2.1 current hull at load (see assumption 3); §2.2 linked-hull walk; §2.3 connected
  walk with the shared budget.
- §3.1 attributes and load order (prefab element, then saved element, through the
  setters; `IsOn` is the powered `IsActive`), §3.2 setter, §3.3 steps 1–4 and 6–13
  (OnActive as a flag, `PumpState::on_active`, also written to the powered component's
  `on_active`), §3.4 inputs (`Simulation::machine_signal`), §3.5 number parsing, §3.6
  draw (pump rule in `Device::consumption`, flow and disabled copied into the powered
  component before every solve by a system in `TickSet::Power`).
- §4.1–4.3 vents (auto-linking at build, intake pulls, smoothed flow, decay), generic
  vent inputs `toggle`/`set_active`/`set_state`.
- §5.1–5.4 oxygen generators (unsynced refresh-timer draw at build, list build and
  5 s refresh, distribution, broken and inactive behaviour, constant draw with the
  repair factor; made active at construction). §5.3 editor helper:
  `OxygenGeneratorState::nominal_vent_flow`.
- §8 as `Simulation::neutralize_ballast(sub)`; nothing calls it yet (the submarine view
  hook of §8 belongs to the binary).
- Client extraction: `SimSnapshot::pumps` (id, flow %, current flow, on) and
  `SimSnapshot::oxygen_generators` (id, output).
- Order: the machine system runs in `TickSet::Items` after the power components' item
  update and after the doors, items in list order, an item's machine components in
  prefab component order. The original runs every component of an item before the
  next item; a later unification of the item stage must reproduce that.

Worked examples reproduced: §13.1 (per tick −600, empty after 250 ticks, stop on tick
251, draw 300 kW, voltage 1), §13.2 (−48 px²/tick, 180 kW, `HasPower` false), §13.3
(including a back link and a hidden linked hull, 10 % at 39 %, dead band at 39.96 %),
§13.4 (+0.5 per tick, water clamped at 1.05 V, lethal only with the flag: +0.25), §13.5
(shares 0.6/0.2/0.2, first build at the first powered update with the timer reset to 5 s,
rebuild after a door opens, voltage 0.45/0.5/1.5, condition 50 %, broken and inactive),
§13.6 (intake and locker), §13.7 (last steering wins, tag and room name, no panel,
negative level, static sub skipped); §14 items 1–12 except the network (13). Install: all
301 subs run 300 ticks without NaN in hull water, oxygen or lethal pressure; 779 pumps,
2156 vents, 100 oxygen generators (15 producing at tick 300: vanilla reactors are cold
until the reactor model exists, `power.md` §16).

Not implemented: network events and the server timer (§3.3 step 5, §7.1), particles,
HUD and sounds, status effects (OnActive is a flag; blocked time and properties are
plain fields), activity conditionals (see assumption 2), AI operation and ballast flora
(hooks: `PumpState::hijacked`, `target_level`), tinkering and talents (hooks:
`PumpState::tinkering`, `speed_multiplier`, both inactive), docked submarines in
auto-linking, re-running the hull lookup when items move or hulls change, the editor
warnings, saving.

Assumptions (Abyssal choices where the spec is silent or UNVERIFIED):

1. A pump prefab without `IsOn`/`IsActive` starts **off** (§3.1).
2. Pumps whose prefab `Pump` element has `IsActiveConditional` children are kept off,
   because conditionals are not evaluated yet. Vanilla weak points are off at full
   condition, so this matches them until items take damage.
3. Item hull lookup: the item's rect centre (bodies ignored; vanilla machines have none
   or static ones), or the centre of its outermost container; the first hull of the
   **same submarine** in hull-list order containing it (edges inclusive). The original's
   entity-grid order only differs for overlapping hulls.
4. Repair threshold as in §3.6 (first `Repairable`, default 80, legacy prefab
   attributes, saved value last, strict comparison). `MaxRepairConditionMultiplier` is
   not modelled yet (taken as 1; no install sub saves another value).
5. Auto-link: the spec is split at commas, trimmed, empty entries dropped; identifiers
   and tags compare case-insensitively; only the vent's own submarine is searched.
6. Machine signals need an input of that exact name on the item's connection panel.
7. Items with `IsDisabled` do not run machine updates (as for power, `power.md` §16
   assumption 4).
8. The refresh-timer draw happens in `Simulation::new` after the power net is built,
   one per generator in item-list order (no other construction-time unsynced draws exist
   yet).
9. Game time for the vent's smoothed flow: (ticks + 1) × step.
10. Vent oxygen-flow setter: NaN → 0. Steering `NeutralBallastLevel`: NaN ignored.
11. Ballast neutralisation: an item belongs to the submarine it was loaded with.

Questions found while implementing (answered from the reference, spec updated):

- Q1 (§3.5, `power.md` §4.3): a NaN pump draw takes the "negative" branch (not ≥ 0): the
  power-in is registered as a source with output 0. The pump's draw rule has already
  stored NaN as its current consumption, and the classification does not overwrite it
  (§3.5, §3.6). Abyssal now stores it the same way.
- Q2 (§3.6, §5.4): default `RepairThreshold` 80; legacy `showrepairuithreshold` /
  `airepairthreshold` prefab attributes; strict "<" on the condition percentage relative
  to the default max condition (§3.6).
- Q3 (§2.2): no; links are used as stored, one-directional unless written on both hulls
  (only linked-submarine id remapping makes them mutual).
- Q4 (§3.7): the spec's count was wrong; the install has 779 saved pumps (582 with
  `IsActive`), as Abyssal found.

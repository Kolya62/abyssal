# Nuclear reactor (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the **reactor item
component** and the shared reactor base: its state and saved attributes, fuel (the
"available fuel" sum fed by contained fuel rods and the rods' condition loss), the
per-tick model (fission rate, turbine output, heat, temperature), the "correct turbine
output" that follows the grid load, the optimal/allowed ranges and their dependence on
the operator's skill, automatic temperature control, signal control, the temperature
boost buttons, overheating fires, meltdown, the broken update, the signals, the network
events, the AI helper queries and the round-start helpers. The **grid side** (min/max
output, load sharing, stored load) is `power.md` §10 and is only referenced here.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§14 says how).

Related: `power.md` (§1 units, §2.2 powered fields, §4 per-tick solve, §10 reactor
output side, §11 hooks, §13 saves/sync), `game-loop.md` (§3.3 item update and component
order, §3.4 condition setter and OnBroken, §6 power phase before items),
`signals.md` (§5 sending, §13 broken items, §15 number text), `fire.md` (§3.2 reactor
fire row), `attacks-and-explosions.md` (explosions, EMP), `xml-reading.md`
(case-insensitive attribute names), `submarine-format.md` (component elements in saves).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Items/Components/Machines/Reactor.cs` (state, properties, update, ranges, heat,
  temperature, failures, auto control, broken update, meltdown, signal inputs, AI fuel
  queries)
- `S/Items/Components/Machines/ReactorBase.cs` (power-on, auto temp, last user and
  skill, max output and fuel consumption with talents, base update, fuel loop, grid
  output side, network timer, shutdown input, AI operation, power-up helper)
- `C/Items/Components/Machines/Reactor.cs` (HUD sliders and keyboard control, power and
  auto-temp switches, temperature boost buttons, client event read/write — only as far
  as they change simulation state)
- `V/Items/Components/Machines/Reactor.cs` (server event read/write, blame, server log)
- `S/Items/Components/ItemContainer.cs` (OnContaining effects of contained items, broken
  update, exclusion of broken contained items)
- `S/Items/RelatedItem.cs` (`excludebroken` default)
- `S/Items/Components/ItemComponent.cs` (`DegreeOfSuccess`)
- `S/Items/Components/Power/Powered.cs` (`PowerRange`, priority — only as used here)
- `S/Map/Outposts/OutpostGenerator.cs` (`PowerUpOutpost`), `S/Map/Levels/Level.cs`
  (`PowerUpImmediately` on spawned wreck/beacon reactors),
  `S/Events/Missions/SubmarineEncounterMission.cs`, `S/DebugConsole.cs` (callers of the
  power-up helper), `S/GameSession/GameModes/CampaignMode.cs` (auto temp at round end)
- `S/Characters/AI/Objectives/AIObjectiveOperateItem.cs`,
  `S/Characters/AI/ShipCommand/ShipCommandManager.cs` (AI callers, hooks only)
- `L/Utils/MathUtils.cs` (`NearlyEqual`, `IsValid`), `S/Timing.cs` (step 1/60 s)
- Install data: `Content/Items/Reactor/reactor.xml`, `Content/Map/Outposts/OutpostItems.xml`
  (`outpostreactor`), `Content/Items/Tools/tools.xml` (fuel rods),
  `Content/Items/Jobgear/Engineer/engineer_talent_items.xml` (volatile fulgurium rod),
  `Content/Upgrades/UpgradeModules.xml`, `Content/Talents/Engineer/TalentsEngineer.xml`

## 1. Units, time, where it runs

- All percentages (fission rate, turbine output, temperature, their targets, correct
  turbine output, available fuel) are plain floats, nominally 0…100; available fuel can
  exceed 100 (several rods). Power and load are in kW (`power.md` §1.1). Timers in s.
- dt is the item update step (1/60 s, `game-loop.md`). All rates below are "per second"
  and multiplied by dt unless stated.
- **Order in a tick** (derived, matters for parity):
  1. Power phase (`game-loop.md` §6): the grid asks the reactor for its range and output
     (`power.md` §10.2). This reads turbine output, temperature and the optimal ranges
     **left by the previous tick's item update**, and stores the reactor's **load** and
     current consumption (= −output).
  2. Item phase: the reactor item's components update in XML order. In vanilla
     `reactor1` the reactor component comes **before** the item container, so the
     reactor update (§4) runs first and ends by zeroing available fuel; the container
     update then re-adds the fuel of the rods it holds (§3.1). Available fuel during the
     reactor update is therefore the sum computed in the previous tick.
- Only the authority (single player or server) decides meltdown (§8.2). Clients run the
  rest of the model locally and are corrected by server events (§10).

## 2. State and attributes

### 2.1 Attributes and saved state

Names are the data-format names (case-insensitive when read, `xml-reading.md`). "Saved"
= written into the item's component element in sub and save files
(`submarine-format.md` §3.3.2) and read back on load. The writer emits a saveable
property only when its value differs from the default, and an **editable** property
always (editable here: `MaxPowerOutput`, `FuelConsumptionRate`, `MeltdownDelay`,
`FireDelay`, `ExplosionDamagesOtherSubs`). Attributes are written in the order the
component declares its properties; on load every attribute that names a property is
applied in element order, through the property setters (private setters included,
e.g. `LastUserWasPlayer`), unless the item uses prefab values (`submarine-format.md`).

| Name | Type | Default | Saved | Clamp / setter | Meaning |
|---|---|---|---|---|---|
| `PowerOn` | bool | false | yes | — | Main switch. |
| `AutoTemp` | bool | false | yes | — | Automatic control on. |
| `LastUserWasPlayer` | bool | false | yes | private setter, still applied on load | Whether the last user was a player character. |
| `MaxPowerOutput` | float | 10000 | yes (instance values always used) | ≥ 0 | Full-capacity output P₀ (kW). |
| `FuelConsumptionRate` | float | 0.2 | yes | ≥ 0, invalid (NaN/∞) ignored | Rod condition loss per second at fission 100 %. |
| `AvailableFuel` | float | 0 | yes | none | Sum of the fuel values of the contained rods this tick (§3.1). |
| `Load` | float | 0 | yes | none (written by the grid, `power.md` §10.2) | The reactor's share of the grid load. |
| `MeltdownDelay` | float | 120 | yes | ≥ 0 | Seconds the temperature may stay critical before meltdown. |
| `FireDelay` | float | 30 | yes | ≥ 0 | Seconds of overheating before a fire starts. |
| `Temperature` | float | 0 | yes | clamp 0…100; invalid ignored | Current temperature T. |
| `FissionRate` | float | 0 | yes | clamp 0…100; invalid ignored | Current fission rate F. |
| `TurbineOutput` | float | 0 | yes | clamp 0…100; invalid ignored | Current turbine output t. |
| `TemperatureCritical` | bool | false | yes (written) | setter ignores the value | Reads T > allowed temperature max (§5). Written to saves; loading it has no effect. |
| `TargetFissionRate` | float | 0 | yes | **no clamp in the setter** | Target F*. |
| `TargetTurbineOutput` | float | 0 | yes | **no clamp in the setter** | Target t*. |
| `CorrectTurbineOutput` | float | 0 | yes | none | Smoothed turbine output the load needs, C (§4.2). |
| `ExplosionDamagesOtherSubs` | bool | true | yes | — | If false, the meltdown explosions ignore every other loaded sub (§8.2). |

Plus the generic powered fields (`power.md` §2.2, §13.1) and item-level state.

### 2.2 Runtime state (not saved)

| State | Initial | Meaning |
|---|---|---|
| previous available fuel A | 0, set to available fuel on map load | Available fuel captured at the start of each update (§4.1). |
| meltdown timer | 0 | §8.1. |
| fire timer | 0 | §8.1. |
| temperature boost b | 0 | −25…25 (§6). |
| signal target fission, signal target turbine | none | §7.2, each with the time it was last received. |
| last user, last AI user | none | Characters. |
| degree of success s | 0 | Operator skill factor 0…1 (§2.3). |
| optimal / allowed ranges | see §5 | Recomputed every update. |
| min / max update output | 0 | Written by the grid (`power.md` §10.2). |
| current consumption | 0 | −output, written by the grid; 0 in the broken update. |
| melted down this round | false | Set by meltdown. |
| unsent changes, send timer | false, 0 | §10. |
| "last AI user wanted to blow it up" | false | §11. |

### 2.3 Last user and skill

- Setting the **last user** to a different character (ignored while in the editor):
  if none → s := 0 and last-user-was-player := false; otherwise s := min(degree of
  success of that character for this component, 1) and last-user-was-player := whether
  the character is a player.
- **Degree of success** (generic, item components): with no required skills → 1;
  otherwise the mean over the component's required skills of (character skill level −
  required level), mapped as (mean + 100) ÷ 200. Vanilla reactor: one required skill,
  `electrical` 50, so skill 50 → 0.5, skill 100 → 0.75, skill 0 → 0.25. (The value is
  only capped at 1; a skill below required − 100 would give a negative s and the
  interpolations of §5 would extrapolate — not reachable with vanilla skills.)
- Who sets it: a local player touching the HUD (client), the server when it applies a
  client event (§10.2), and the AI operation (§11).
- At the end of a campaign round, every reactor in a player sub (team 1 or 2) whose
  last user is its last AI user gets `AutoTemp` := true.

### 2.4 Effective maximum output and fuel consumption

- P := `MaxPowerOutput` × the item's multiplicative talent stat "reactor max output"
  (engineer talent: × 1.1). Upgrade module `increasereactoroutput`: +3 % per level on the
  attribute (upgrade spec).
- r := `FuelConsumptionRate` × talent stat "reactor fuel consumption" (engineer talent:
  × 0.8). Upgrade `decreasefuelconsumption`: −20 % rate and +20 % meltdown delay per
  level.

## 3. Fuel

### 3.1 Available fuel

Available fuel is **not** computed by the reactor. It is a plain property that the
reactor zeroes at the end of every non-broken update (§4.3) and that **status effects**
add to:

- Vanilla `reactor1` (and `outpostreactor`) item containers declare, per containable
  item kind, an **OnContaining** effect with target "this item" that adds a fixed value
  with delta time disabled (so the value is added once per tick, not × dt):

  | Contained item (identifier) | Adds |
  |---|---|
  | `fuelrod` | 80 |
  | `thoriumfuelrod` | 100 |
  | `fulguriumfuelrod` | 150 |
  | `fulguriumfuelrodvolatile` | 150 |
  | `huskfigurine` | 0 |
  | tag `reactorfuel` / `reactoritem` (generic) | nothing (mods add their own, e.g. an OnContained effect on the rod targeting its parent) |

- OnContaining effects are applied by the container's own update for every contained
  item, and are **skipped for contained items at condition ≤ 0** (the containable's
  `excludebroken`, default true). A spent rod therefore adds nothing.
- The container keeps updating when the item is broken (its broken update runs its
  normal update while active), but the reactor's broken update does **not** zero
  available fuel (§9). Derived edge case: rods inserted into a broken reactor make
  available fuel grow by their value every tick until the reactor is repaired; the
  first repaired update then sees a very large A for one tick (heat for that tick only,
  temperature moves at most 10 × dt anyway). Settled from the source: a container stays
  active while it holds any item that has containable status effects (its active-item
  list keeps spent rods too; they are only skipped when the effects are applied), so a
  reactor container with rods always updates, broken or not. Reproduce as described.
- Component order is generic (`game-loop.md` §3.3, XML order): a mod that places the
  item container **before** the reactor component makes the reactor see the fuel added
  in the same tick; nothing else changes.

### 3.2 Rod condition loss

In every non-broken update, after the fission rate has been updated (§4.1 step 6), for
each item in the reactor's own inventory that has the tag `reactorfuel`:

- if F > 0 and the reactor is **not** "connected to a friendly outpost": rod condition
  −= F ÷ 100 × r × dt (the same absolute amount for every rod, independent of the number
  of rods and of their fuel value). "Connected to a friendly outpost" = the loaded level
  is an outpost level, the reactor's sub belongs to team 1, and one of the subs
  connected (docked) to it is an outpost owned by the friendly NPC team.
- every `reactorfuel` item (consumed or not) adds its **condition percentage** to the
  "fuel left" sum (sent on `fuel_percentage_left`, §12).

Rod health: `fuelrod` 100 (default), `fulguriumfuelrod` 150, `thoriumfuelrod` 200,
`fulguriumfuelrodvolatile` 400. A `fuelrod` at constant F = 50, r = 0.2 lasts 100 ÷ (0.5
× 0.2) = 1000 s. Condition changes go through the item condition setter (`game-loop.md`
§3.4), so a rod reaching 0 fires its own OnBroken effects.

## 4. Per-tick update (item phase, reactor not broken)

### 4.1 Base update (shared reactor part)

1. A := available fuel (as left by the previous tick's container update).
2. **AI user left**: if there is a last AI user, and that character no longer has this
   item selected but can still interact with it: unless that AI was trying to blow the
   reactor up, `AutoTemp` := true; (server) unsent changes := true; clear the "blow up"
   flag and the last AI user.
3. **Round-start rapid adjustment**: if a game session exists, its round duration is
   < 5 s, the last user is not a player character, `PowerOn`, `AutoTemp`, and the
   reactor is **not** currently signal-controlled (§7.2): run automatic control (§4.4)
   with speed 100 and dt' = 10 × (1/60) s. (Runs in addition to step 5 below.)
4. Apply the component's **OnActive** status effects (no voltage check; vanilla reactor
   has none of its own).
5. If not `PowerOn`: F* := 0, t* := 0. Else if `AutoTemp`: automatic control (§4.4)
   with speed 2, this dt, operator = last AI user (may be none).
6. **Rates follow targets** (linear interpolation with factor dt, i.e. exponential
   approach with time constant ≈ 1 s):
   - F := F + (min(F*, available fuel) − F) × dt, then the setter clamps to 0…100.
   - t := t + (t* − t) × dt, clamped 0…100.
   Note: the targets themselves are not clamped here; an out-of-range target (e.g. a
   mod writing 150) is approached and then clamped by the setter.
7. **Fuel loop** (§3.2).
8. **AI sound range** (hook): if F > 0, P > 0 and the item has an AI target: its sound
   range := lerp(min sound range, max sound range, |current consumption| ÷ P); if the
   item is in a hull with an AI target, that hull target's sound range := max(own,
   item's). (Vanilla `reactor1`: sound range 4000, outpost 7500.)
9. **Signals** (§12): `power_value_out`, `load_value_out`, `fuel_out`,
   `fuel_percentage_left`, in this order.
10. **[client]** graphs (HUD). Network timer (§10.1).

### 4.2 Reactor update (continues after 4.1)

1. **[client]** hint "out of fuel" if `PowerOn` and available fuel < 1 (hook).
2. **Signal control** (§7.2): for each of fission and turbine: if a signal target exists
   and was received within the last 1 s (total game time), move the corresponding
   **target** towards it by at most 5 × dt without overshooting (and on the client move
   the slider); otherwise forget the signal target.
3. **Correct turbine output**: if P is not nearly 0 (the default nearly-equal test against
   0: |P| < 1e-4 counts as 0; checked independently 2026-12-21):
   C := C + clamp(Load ÷ P × 100 − C, −20, 20) × dt. (So C approaches the load
   percentage exponentially, but never faster than 20 points per second.)
4. **Ranges** (§5) from s, C and available fuel.
5. **Heat** H := heat(F) (§4.3), using the F just updated and A.
6. **Temperature**: d := (H − t) − T; T := T + clamp(sign(d) × 10 × dt, −|d|, |d|),
   then the setter clamps to 0…100. I.e. T moves towards the equilibrium H − t at
   **10 points per second** without overshooting.
7. **Boost decay**: b moves towards 0 by at most dt (1 point per second) without
   overshooting. **[client]** the boost buttons are enabled while |b| < 22.5.
8. Signal `temperature_out` (§12).
9. **Failures** (§8.1).
10. Available fuel := 0.

### 4.3 Heat

heat(f) := f × (A ÷ 100) × 2 + min(b, f × (A ÷ 100) × 2).

- With one `fuelrod` (A = 80): heat = 1.6 f. With two (A = 160): 3.2 f.
- A positive boost adds at most the fission heat itself (doubling at most); a negative
  boost subtracts up to 25 regardless (min of a negative b and a non-negative heat is
  b).
- Equilibrium temperature: T∞ = clamp(heat − t, 0, 100).

### 4.4 Automatic control

Inputs: speed v, step dt, optional operating character.

1. If an operating character is given: v := v × lerp(0.5, 2, s). (s is the reactor's
   stored skill factor, not recomputed from that character here.)
2. Desired turbine := midpoint of the optimal turbine range (= C, §5).
   t* := t* + clamp(desired − t*, −v, v) × dt, then clamp t* to 0…100.
3. Desired fission := midpoint of the optimal fission range.
   F* := F* + clamp(desired − F*, −v, v) × dt.
4. If T > midpoint of the optimal temperature range: F* := min(F* − 2v × dt, allowed
   fission max). Else if the reactor's output (−current consumption) < `Load`:
   F* := min(F* + 2v × dt, 100). (Comparison strict in both cases; neither applies at
   exactly the midpoint / exactly matching output.)
5. Clamp F* to 0…100, then to [F − 5, F + 5] (F = current fission rate; this keeps the
   target close to the slowly following actual rate).

The ranges used are those computed by the **previous** reactor update (§4.2 step 4 runs
after the base update). The round-start variant (§4.1 step 3) and the power-up helper
(§13) call the same procedure with speed 100 and a 1/6 s step.

## 5. Optimal and allowed ranges

Recomputed in every reactor update (§4.2 step 4), with s = degree of success (§2.3) and
AF = available fuel (the previous tick's sum, before this update zeroes it). Ranges are
pairs (low, high); "inside" checks are strict where used.

| Range | Formula | s = 0 | s = 0.5 | s = 1 |
|---|---|---|---|---|
| optimal turbine | C ± lerp(2.5, 10, s) | C ± 2.5 | C ± 6.25 | C ± 10 |
| allowed turbine | C ± lerp(5, 20, s) | C ± 5 | C ± 12.5 | C ± 20 |
| optimal temperature | lerp((40, 60), (30, 70), s) | 40…60 | 35…65 | 30…70 |
| allowed temperature | lerp((30, 70), (10, 90), s) | 30…70 | 20…80 | 10…90 |
| optimal fission | lerp((30, AF − 20), (20, AF − 10), s), then low := min(low, high − 10) | 30…AF−20 | 25…AF−15 | 20…AF−10 |
| allowed fission | lerp((20, AF), (10, AF), s), then low := min(low, high − 10) | 20…AF | 15…AF | 10…AF |

Examples (s = 0): one `fuelrod` (AF 80): optimal fission 30…60 (desired 45), allowed
20…80. Empty reactor (AF 0): optimal fission −30…−20 (desired −25, so auto control drives
F* down), allowed −10…0.

Users of the ranges: auto control (§4.4), failures (§8.1: allowed temperature max,
optimal temperature max), `TemperatureCritical`, the grid tolerance (`power.md` §10.2:
optimal turbine and optimal temperature, both strict), the AI "too much fuel" query
(§11), and the HUD meters and warning lights **[client]** (hooks).

## 6. Temperature boost (client buttons)

- Two HUD buttons set b := +25 or −25 (constant boost amount 25). A client sets it
  locally, marks unsent changes and forces an immediate send; it plays the boost-up /
  boost-down sound when |b| was ≤ 22.5 and the new |b| > 22.5 (hooks).
- The server accepts a client's boost value only while |b| < 22.5 (i.e. the previous
  boost has mostly decayed); see §10.2.
- b decays by 1 per second (§4.2 step 7) and enters heat as in §4.3. A +25 boost at
  fission heat ≥ 25 adds 25 heat points for the first second, falling linearly to 0 over
  25 s; temperature follows at ≤ 10 points/s.

## 7. Manual and signal control

### 7.1 HUD (client) — only the state changes

- Fission and turbine sliders (step 1/255) set F* / t* := slider × 100 and make the
  local character the last user, unsent changes := true. Keyboard while the HUD has
  focus, `PowerOn` and not `AutoTemp`: left/right change F*, up/down change t*, by 50 %
  per second (200 with the run key, 20 with the crouch key), clamped 0…100.
- While `PowerOn` is false the sliders show the actual F and t.
- Auto-temp switch toggles `AutoTemp`; power button toggles `PowerOn`; both set the last
  user and unsent changes.

### 7.2 Signal inputs

| Connection | Accepts when | Effect |
|---|---|---|
| `set_fissionrate` | `PowerOn` and the value parses as a float (`signals.md` §15.1, invariant culture; failure → ignored) | signal target fission := clamp(value, 0, 100); remember the receive time; (server) unsent changes := true. |
| `set_turbineoutput` | same | signal target turbine := clamp(value, 0, 100); same. |
| `shutdown` | F* > 0 or t* > 0 (any value) | `PowerOn` := false, `AutoTemp` := false, F* := 0, t* := 0; (server) unsent changes := true. |

The reactor replaces the base component's handler: it reacts only to the three inputs
above, so the generic `toggle` / `set_active` / `set_state` inputs (`signals.md` §7.1) do
nothing on a reactor.

**Signal controlled** := a fission signal target exists and was received within the last
1 s, **or** the same for turbine. While signal-controlled the round-start rapid
adjustment (§4.1 step 3) is skipped; the ordinary auto control (§4.1 step 5) still runs
when `AutoTemp` is on, so with auto temp on the two controllers both move the targets
in the same tick (auto control first, then the signal adjustment). A signal must
therefore be re-sent at least once per second to keep control; signals sent while
`PowerOn` is false are ignored.

## 8. Overheating, fire and meltdown

### 8.1 Failure timers (end of every non-broken update)

Let cf := item condition ÷ max condition, and the timer step := lerp(2 × dt, dt, cf)
evaluated in f32 as `2dt + (dt − 2dt) × cf` (2 × dt at condition 0, dt at full condition;
"k × dt" below means this step; computing lerp(2, 1, cf) × dt instead differs by one ulp
at about a third of conditions and can move fire and meltdown ticks; checked
independently 2026-12-21).

1. If T > allowed temperature max: send `1` on `meltdown_warning`; unless the item is
   invulnerable to damage: meltdown timer += k × dt; if meltdown timer > meltdown delay
   → **meltdown** (§8.2) and stop (skip step 2).
   Else: send `0` on `meltdown_warning`; meltdown timer := max(0, timer − dt).
2. If T > optimal temperature max: fire timer += k × dt; **[server]** once fire timer >
   min(5, fire delay ÷ 2) and someone is blamed (§10.2): karma hook "reactor
   overheating" every tick; if fire timer ≥ fire delay → create a **fire source** at
   the item's world position (`fire.md` §3.2) and fire timer := 0.
   Else: fire timer := max(0, fire timer − dt).

The meltdown warning signal is sent **every** update (1 or 0).

### 8.2 Meltdown

Skipped if the item's condition is already ≤ 0, and on multiplayer clients (authority
only). Otherwise:

1. If `ExplosionDamagesOtherSubs` is false: for every explosion inside every OnBroken
   status effect of this component, add every loaded submarine other than the reactor's
   own to that explosion's ignored-submarines list (persistent on the effect).
2. Item condition := 0. The condition setter runs the OnBroken effects **synchronously,
   inside this write** (`game-loop.md` §3.4), so their conditionals are evaluated now:
   before step 4 breaks the fuel rods and before the end-of-update reset of available
   fuel (§4 step 10). The `AvailableFuel > 1` conditional of the vanilla explosion
   therefore sees the fuel the contained rods added since the last reset (Humpback: 80).
   An implementation that defers OnBroken to a later point of the tick (after the rods
   are broken or the fuel is reset) reads 0 and **never explodes on meltdown**, while
   breaks by damage still explode — keep the order.
3. Fire timer := 0, meltdown timer := 0, melted down this round := true.
4. Every item in the reactor's inventory: condition := 0.
5. **[server]** a server log entry (item interaction category) and the karma hook with
   the blamed client.

Vanilla `reactor1` OnBroken effects (hooks into the status-effect and explosion specs):
- conditional available fuel > 1: F := 0 (delta time disabled); Steam timeline event;
  explosion range 750, structure damage 300, item damage 500, ballast flora damage 1000,
  force 25, flash, debris, decal, afflictions `explosiondamage` 500, `burn` 500,
  `stun` 15; second explosion range 2000, no force, EMP strength 1.25, `radiationsickness`
  75, `emp` 50 × max vitality, ignores cover, no fire effects; particles.
- debris sounds; contained items' condition := 0 (setvalue).
The OnBroken effects fire on **any** break (damage to 0 too), not only meltdown; the
conditional on available fuel means an empty reactor breaking does not explode.

**Fire and the reactor.** A fire never damages, heats or breaks the reactor directly:
`reactor1` has no `OnFire` effects (fires only run items' own `OnFire` effects,
`fire.md` §9.2), and its fuel rods have none either. The chain players see as "the
reactor exploded from a fire" is the reverse one: temperature above the optimal range →
a fire at the reactor every `FireDelay` (§8.1) → temperature above the allowed range for
`MeltdownDelay` → meltdown → OnBroken explosion. Other paths to the explosion: any
explosion with item damage (× `explosiondamagemultiplier` 0.2 for `reactor1`, so ≥ 500
item damage at the centre breaks a full reactor in one blast); gas-tank explosions set
off by fires have **no** item damage (`itemdamage` defaults to 0) and cannot break it.

Worked example (Humpback, instance values `MeltdownDelay` 30, `FireDelay` 10, fuel 80,
condition 100): powered up, then manual control with target fission 100 and target
turbine 0. The temperature passes the optimal and allowed ranges within the first
seconds; the fire timer grows by dt per tick (condition 100) and starts a fire at the
reactor every 10 s; the meltdown timer reaches 30 s about 30 s after the temperature
left the allowed range (≈ 32–38 s after the switch). Then: condition 0, OnBroken with
available fuel 80 > 1 → F := 0, both explosions (750 px blast: items within it lose up to
500 × their explosion multiplier, walls 300; 2000 px EMP/radiation), rods broken,
temperature falls by 1000/s in the broken update. With an empty reactor the same
meltdown breaks it silently (debris sounds only).

### 8.3 Condition: what it changes, wear and repair (hooks into `repair.md`)

- The reactor's own condition scales **only** the two failure timers of §8.1 (k =
  lerp(2, 1, c ÷ M)). Heat, fission, turbine output, maximum output, fuel use and the
  power it supplies do not depend on its condition; there is no repair power adjustment
  (that applies to consumers only). Broken = §9.
- Wear (`repair.md` §4): "in use" while temperature T > 0.1; the deterioration delay
  runs down at (F + t) ÷ 200 per second, F and t being the current (interpolated)
  fission rate and turbine output, not their targets; `reactor1` wears 0.125/s and
  stops once its condition percentage is ≤ 10 (`MinDeteriorationCondition` 10), so wear
  alone never breaks it: from 100 it settles at **9.997165** (f32) after 4320 wear steps
  (720 s). Example: at the §17.1 equilibrium (F ≈ 43.75, t ≈ 20) the multiplier is
  0.31875, so a delay draw of 120 s lasts ≈ 376.5 s of running (720 s → ≈ 2259 s).
- Repair threshold 50 % (icon at 25 %), electrical 55, screwdriver, fix 25 / 5 s. A
  repair attempt never fails (no shock) while |current consumption| < 0.1, i.e. while
  the reactor supplies no power (`repair.md` §7.2 step 3.3). Minimum sabotage condition
  10 %. AI: the reactor operator objective repairs first only at condition ≤ 0 (§11).
- Beacon-station reactors spawned by the level have `DeteriorationSpeed` 0 (and fuel
  consumption 0).

## 9. Broken update (condition ≤ 0)

Instead of §4:
1. Generic broken update of the component.
2. Current consumption := 0; F* := max(F* − 10 dt, 0); t* := max(t* − 10 dt, 0).
3. **[client]** sliders follow the rates; graphs. Network timer (§10.1).
4. Signal `temperature_out` with the temperature **before** step 5.
5. Temperature −= 1000 × dt (→ 0 within one tick from any value, clamp at 0).

F and t are not interpolated while broken (they keep their values; the vanilla OnBroken
effect sets F to 0 when there was fuel). Available fuel is not zeroed (§3.1). No other
signals are sent. The grid still treats the reactor's output connection as a source
(`power.md` §10.2) but a broken item has no grid.

## 10. Network

### 10.1 Event timer (both sides, every update incl. broken)

send timer −= dt. **Server**: create a server event if send timer < −10 (periodic, about
every 10.5 s after the last send) or (unsent changes and send timer ≤ 0). **Client**:
create a client event if unsent changes and send timer ≤ 0. After sending: send timer :=
0.5, unsent changes := false. (A client boost press zeroes the send timer to send at
once.)

### 10.2 Messages

Ranged floats use 8 bits over the stated range (`power.md` §13.2 style encoding, network
spec).

| Direction | Fields in order |
|---|---|
| server → client | auto temp (bit), power on (bit), temperature 0…100, F* 0…100, t* 0…100, s 0…1, b −25…25 |
| client → server | auto temp (bit), power on (bit), F* 0…100, t* 0…100, b −25…25 |

- **Server applies a client event** only if the client may access the item (fields are
  read first in any case). Then: active := true; **blame** the client (for meltdown
  karma) if it turns auto temp off, lowers t* below the current t*, raises F* above the
  current F*, or turns power on; apply auto temp, power on, F*, t*; b := received value
  only while |b| < 22.5; last user := the client's character (recomputes s); schedule a
  server log entry (user, temperature, targets, auto temp) at max(last log + 1 s, now) (written from
  the update when due, then cleared); unsent changes := true.
- **Client applies a server event**: if it is within its own correction delay after a
  local change, the message is stored and applied later (generic delayed correction,
  network spec); else sets auto temp, power on, temperature, F*, t*, s directly and b
  via the boost routine (which also plays the boost sound on a large change).

## 11. AI operation (hooks) and AI helper queries

The crew AI behaviour belongs to the AI spec; the numbers it reads from the reactor are
deterministic and listed here.

- **Need more fuel**(minimum output ratio m, minimum condition c): if the sum of the
  conditions of all contained items ≤ c and `Load` > 0 → yes. Else with Fmax := min(A,
  100): if Fmax ≥ 100 → no. Else theoretical max output := min(1, min(heat(Fmax) ÷ 50,
  1)) × P; yes iff it is < `Load` × m.
- **Too much fuel**: no if the inventory holds ≤ 1 item. Else yes iff heat(optimal
  fission low) > min(C × 1.5, 90).
- AI operation summary (AI spec): a bot with s > 0.3 refuels when "need more fuel"(0.5,
  r × ((s − 0.3) × 2)²), drops a rod when "too much fuel", repairs first when condition
  ≤ the AI repair threshold (0 for this reactor); options `shutdown` (power off, targets
  0), `blowup` (power on, F* 100, t* 0, auto temp off), else power on and, when ordered
  or auto temp is off, auto temp on for s < 0.5, otherwise auto temp off and one auto
  control step (speed 1, dt 1, operator = the bot); sets last user and last AI user;
  defers to a player of the same team who used it last. Every `blowup` sets the flag
  that stops §4.1 step 2 from re-enabling auto temp.

## 12. Signals (outputs)

All are sent from the update in the order given in §4; numbers are formatted as
invariant integers after **truncation toward zero** (not rounding).

| Connection | Value | When |
|---|---|---|
| `power_value_out` | trunc(−current consumption) = output kW | every non-broken update |
| `load_value_out` | trunc(`Load`) | same |
| `fuel_out` | trunc(available fuel) (previous tick's sum) | same |
| `fuel_percentage_left` | trunc(sum of condition percentages of contained `reactorfuel` items) | same |
| `temperature_out` | trunc(T × 100) — i.e. **hundredths** of a percent (T = 50 → `5000`) | every update, broken included |
| `meltdown_warning` | `1` if T > allowed max, else `0` | every non-broken update |
| `condition_out` | generic (repair spec) | — |

Inputs: §7.2. Output `power_out` is the power connection (priority 1, max 1 wire in
vanilla).

## 13. Power-up helpers (round start and generated content)

- **Power up immediately** (used for wreck/beacon reactors spawned by the level, the
  submarine-encounter mission sub and a debug command): `PowerOn` := true, `AutoTemp` :=
  true, A := available fuel; then 100 times: run the full reactor update (§4) with dt =
  1/6 s, then one automatic control step with speed 100 and dt = 1/6 s, then restore
  available fuel to A (so the zeroing in §4.2 does not starve the next iteration). No
  power phase runs in between, so `Load` and current consumption keep their values.
  **Consequence at round start** (before the first power phase `Load` = 0 and current
  consumption = 0): C stays 0, so the optimal turbine range is about 0 and auto control
  drives t* and t to ≈ 0; F settles where T ≈ 50 (§14 "Load 0"). The reactor ends the
  power-up hot but with its turbine closed, and its grid is dark for the first ticks of
  the round: the grid range is P × (t ± tolerance)/100 (`power.md` §10.2), while C rises
  by at most 20/s × dt, the round-start rapid adjustment (§4.1 step 3) pulls t* to C,
  and t follows t* with time constant 1 s. Worked example (Humpback, load share
  C → 48 %, T ≈ 50, tolerance 1 because t lags C by more than 2.5): voltage = (t + 1)/48
  passes 0.1 once t > 3.8, which takes ≈ 45 ticks (≈ 0.75 s); Abyssal measures 44.
  Junction boxes are therefore not "in use" (voltage ≤ 0.1, `repair.md` §4.1) for those
  ticks, and their deterioration delays start ≈ 4–5 steps late. This is the original's
  behaviour, not a bug. Used mid-round (the debug command), `Load` already holds the real
  load and the reactor comes up matched to it.
- **Power up outpost** (outpost generation): every reactor in the outpost: `PowerOn`,
  `AutoTemp` := true; then 600 iterations of (power phase with dt 1/60, then update of
  every item of that outpost that has a powered component). See also
  `level-resources.md` notes; no synced random draws.
- **Round-start rapid adjustment**: §4.1 step 3 (first 5 s of a round).

## 14. Edge cases

- **Cold reactor**: T = 0 → grid range (0, 0) → output 0 (`power.md` §10.2); the grid
  load still gives `Load` = left, so C rises towards the load percentage even before any
  heat exists, and auto control raises F* because output < load.
- **No fuel**: A = 0 → F target min(F*, 0) = 0 → F decays to 0; heat 0; T falls 10/s;
  auto control drives F* down (desired fission negative).
- **Power off with auto temp on**: targets forced to 0 every tick; F and t decay with
  time constant 1 s; T falls towards heat − t.
- **Load 0**: C decays to 0; optimal turbine −2.5…2.5 (s = 0); auto control drives t*
  to ~0 and lowers F* only while T > 50 — a reactor with nothing to supply settles where
  T ≈ 50 with t ≈ 0 when fuel allows (heat ≈ 50).
- **P = 0** (mod): C is not updated; output 0.
- **Invalid values** (NaN/∞) written to `Temperature`, `FissionRate`, `TurbineOutput`,
  `FuelConsumptionRate` are ignored by the setters. Targets and C have no guard.
- **Multiple reactors**: load sharing is in `power.md` §10.2; each reactor's C follows
  its own stored share.
- **Invulnerable item** (`InvulnerableToDamage`): no meltdown timer, but the fire timer
  still runs.
- The meltdown timer runs only while T > allowed max and decays at 1/s otherwise; the
  fire timer likewise. Both are not saved: loading a save resets them.

## 15. What Abyssal must reproduce exactly vs. may change

Exact: everything in §3–§10 and §12 (state that is saved, synced or visible through
signals and the grid), the update order of §1 and §4, the strict/non-strict comparisons,
the truncation of signal values, the 8-bit network encodings, the timers. May differ:
HUD layout details beyond the UI parity rules, server log wording (our own text), AI internals (AI spec), sounds and particles.

## 16. Constants

| Constant | Value | Where |
|---|---|---|
| temperature boost amount | 25 | §6 |
| boost "allowed" threshold | 0.9 × 25 = 22.5 | §6, §10.2 |
| boost decay | 1 /s | §4.2 |
| signal-controlled adjustment speed | 5 /s | §4.2 |
| signal control hold time | 1 s | §7.2 |
| correct-turbine max change | 20 /s (×dt) | §4.2 |
| temperature change speed | 10 /s | §4.2 |
| heat factor | 2 × fission × fuel ÷ 100 | §4.3 |
| auto control speed (normal / AI / round start / power-up) | 2 / × lerp(0.5, 2, s) / 100 / 100 | §4.4 |
| auto fission push | 2 × speed | §4.4 |
| fission target window | ± 5 of current fission | §4.4 |
| round-start window | round duration < 5 s, step 10 × 1/60 | §4.1 |
| broken target decay | 10 /s | §9 |
| broken temperature decay | 1000 /s | §9 |
| network intervals | 0.5 s high, 10 s low | §10.1 |
| defaults | max output 10000, fuel rate 0.2, meltdown 120, fire 30 | §2.1 |
| vanilla `reactor1` | max output 5000 (outpost sub type override 8000 and fuel rate 0.15), fuel rate 0.2, meltdown 120, fire 20, container 4 slots | data |
| vanilla `outpostreactor` | max output 20000, fuel rate 0.2, meltdown 120, fire 20 | data |
| fuel values | 80 / 100 / 150 / 150 (fuel rod / thorium / fulgurium / volatile fulgurium) | §3.1 |
| skill ranges | §5 table | §5 |
| required skill | `electrical` 50 | data |

## 17. Worked examples

### 17.1 Warming up with default settings

Scene: one `reactor1` (P = 5000), condition 100 %, one full `fuelrod` already inside (A
= 80 from the start), no operator (s = 0), switched on mid-round (round time ≥ 5 s, so
no rapid adjustment) with `PowerOn` = `AutoTemp` = true, all other state 0. Its
`power_out` feeds a grid with a constant consumer load of 1000 kW and no other source,
so `Load` = 1000 from the first power phase. Values below were computed with our own
32-bit float script following this spec, ticks of 1/60 s (to be checked in the game, §19).
"All other state 0" here means the stale ranges of the first tick are the ones computed
from A = 80 and C = 0 (optimal fission 30…60, optimal turbine ±2.5 around 0); literal zero
ranges give tick 1 F* = 0.0667. A reactor that stood powered off on a loaded grid
already has C ≈ 20 (`power.md` §10.2 step 4). An independent derivation from the
reference with its own f32 script (2026-12-21) reproduced every digit of this table, and
§17.2 and §17.3:

| tick | time s | F* | F | t* | t | C | heat | T | output kW | rod cond. |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 0.017 | 0.1000 | 0.0017 | 0.0000 | 0.0000 | 0.3333 | 0.0027 | 0.0027 | 0 | 100.0000 |
| 2 | 0.033 | 0.2000 | 0.0050 | 0.0056 | 0.0001 | 0.6611 | 0.0080 | 0.0079 | 0.267 | 100.0000 |
| 60 | 1 | 6.0000 | 2.2523 | 1.8770 | 0.6741 | 12.7042 | 3.6036 | 2.9296 | 82.7 | 99.9983 |
| 300 | 5 | 26.7768 | 21.8601 | 9.8770 | 7.9239 | 19.8708 | 34.9762 | 27.0523 | 444.5 | 99.9029 |
| 600 | 10 | 42.3850 | 42.6984 | 19.2230 | 17.7316 | 19.9992 | 68.3175 | 50.5858 | 1000 | 99.5628 |
| 1200 | 20 | 43.7548 | 43.7412 | 19.9999 | 19.9995 | 19.9999 | 69.9859 | 49.9863 | 1000 | 98.6924 |
| 5400 | 90 | 43.7397 | 43.7509 | 19.9999 | 19.9998 | 19.9999 | 70.0015 | 50.0016 | 1000 | 92.5721 |

Walk-through of tick 1: power phase: T = 0 → range (0, 0) → output 0, `Load` = 1000.
Auto control: desired turbine = C = 0 → t* stays 0; desired fission 45 → F* += 2/60;
T ≤ 50 and output 0 < 1000 → F* += 4/60 → 0.1; window [−5, 5] keeps it. F := 0 + (0.1 −
0) / 60. C := 0 + 20/60 (clamped step). Heat = 1.6 × F. T moves to heat − t (less than
the 10/60 step). Output tracks the load from ≈ 10 s on (T ≥ 50 gives temperature factor
1, turbine ≈ C = 20 gives max ≈ 5000 × 0.21 or × 0.23 with the wider tolerance). The
equilibrium is F ≈ 43.75 where 1.6 F − 20 ≈ 50.

### 17.2 Meltdown and fire timing

`reactor1`, s = 0 (allowed max 70, optimal max 60), condition 100 %: with T held at 75,
the fire timer (≥ 20) fires on tick 1201 → one fire, timer restarts (so 5 fires, on ticks
1201, 2402, 3603, 4804 and 6005, come before the meltdown); the meltdown timer
(> 120) triggers on tick 7200 (32-bit accumulation of 1/60 overshoots 120 by then) →
meltdown. At condition 50 %, k = 1.5 (step 0.025): fire on tick 801 (13.35 s), meltdown
on tick 4800 (80 s). Tick counts from our 32-bit script. With s = 0.5 (allowed max 80), T = 75 is not critical:
only fires.

### 17.3 Fuel exhaustion

One `fuelrod` at constant F = 43.75, r = 0.2: condition loss 0.0875/s → empty after
≈ 1143 s; at that tick the rod's condition reaches 0, the next container update adds 0
fuel, A = 0 from the following reactor update, F decays, T falls at ≤ 10/s, output drops
with the temperature factor once T < 50.

## 18. Test plan

Unit tests (hand-written fixtures, no install):
1. Heat and temperature: table-driven ticks for d > 0, d < 0, |d| < 10 dt (no
   overshoot), clamp at 0/100.
2. Rate interpolation with fuel cap: F* 100, available fuel 40 → F approaches 40.
3. Correct turbine output: step of 20/s max; P = 0 leaves C unchanged.
4. Ranges table of §5 for s ∈ {0, 0.5, 1} and AF ∈ {0, 80, 160} (incl. the low :=
   min(low, high − 10) rule).
5. Auto control: each branch of §4.4 (temperature above midpoint; output below load;
   neither; window clamp; operator speed scaling).
6. Signal control: hold for 1 s, expiry, rate 5/s without overshoot, ignored while
   power off, `shutdown` only when a target > 0.
7. Failure timers: meltdown/fire with condition factors; invulnerable item; warning
   signal 1/0 each tick; meltdown does nothing at condition 0.
8. Broken update: temperature signal value before the drop; targets decay 10/s;
   consumption 0; available fuel not zeroed.
9. Fuel: rods lose condition only when F > 0; friendly-outpost exemption; `fuel_percentage_left`
   sums percentages of `reactorfuel` items only; spent rods add no fuel
   (container exclusion).
10. Signals: truncation (e.g. output 999.9 → `999`, T 49.996 → `4999`), order per tick.
11. Save round trip of every saved attribute in §2.1 (including `TemperatureCritical`
    written but ignored on load; unknown attributes kept).
12. Network encodings: 8-bit ranged floats for both directions; server acceptance rules
    (access, boost threshold, blame conditions).
13. Worked example §17.1 reproduced tick by tick (golden table).

Parity (install, `#[ignore]`, `crates/abyssal-parity`):
- Record from the original (single player, debug trace or save sampling) a reactor
  warm-up with one fuel rod and a fixed lamp load; compare F, t, T, C, output and `Load`
  per tick.
- Compare `temperature_out` / `power_value_out` signal text via a wired memory/display.
- Save made after N seconds in the original loads in Abyssal with identical reactor
  attributes, and vice versa.

## 19. UNVERIFIED (needs the running game) and decisions

Everything the reference source, the install data and the .NET runtime source can
answer is settled above. Remaining checks need the running game:

- **Worked examples** (§17.1 table, §17.2 tick counts): computed with our own 32-bit
  script that follows this spec. Check: in the original (single player, debug build or
  a Lua/C# probe mod), place `reactor1` with one fresh `fuelrod`, wire `power_out` to a
  fixed 1000 kW load, set power on + auto temp after round time ≥ 5 s, and log F, t, T,
  C, `Load` and output every tick for 90 s; compare with §17.1 within float tolerance
  (exact bits expected).

**Decisions for the user**: none.

## Ledger notes (to apply)

For `ledger/items.toml` (status `studying`, `source = "reference"`):

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/Reactor.cs` —
  "Full reactor model: heat = 2·F·fuel/100 + boost, temperature → heat − turbine at
  10/s, correct turbine output follows load (±20/s), skill-dependent optimal/allowed
  ranges, auto control (speed 2, ±5 window), signal control (5/s, 1 s hold),
  boost ±25 decaying 1/s, fire and meltdown timers (condition factor), meltdown,
  broken update, temperature_out in hundredths, AI fuel queries. (spec: docs/specs/reactor.md)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/ReactorBase.cs` —
  "Base update order, AI-user auto temp, round-start rapid adjustment, rate lerps with
  fuel cap, rod condition loss (friendly-outpost exemption), sound range, base signals,
  network timer (0.5/10 s), shutdown input, last user and skill, power-up helper, AI
  operation summary. (spec: docs/specs/reactor.md §4, §10–§13; grid side power.md §10)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Reactor.cs` —
  "HUD state changes (sliders, keyboard rates 50/200/20, switches), boost buttons and
  sounds, client event write/read with delayed correction. (spec: docs/specs/reactor.md §6, §7.1, §10)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/Machines/Reactor.cs`
  (replace notes) — "Server event read (access, blame rules, boost threshold, log
  scheduling) and write (auto, power, temperature, targets, skill, boost).
  (spec: docs/specs/reactor.md §10.2)"
- For `ledger/items.toml`, `.../Items/Components/ItemContainer.cs` (append) —
  "OnContaining effects skip broken contained items (excludebroken default true); runs
  in the broken update. (spec: docs/specs/reactor.md §3.1)"

## Implementation status (Abyssal)

§5 fuel (2026-12-22): "connected to a friendly outpost" is implemented (`devices.rs`
`connected_to_friendly_outpost`: outpost level from `NpcState`, the reactor's sub in team 1, a connected
docked sub that is an outpost of the FriendlyNPC team or of no team) — rods do not burn while docked.

Implemented from this spec only in `crates/abyssal-sim/src/sim/machines/reactor.rs`
(the model, `ReactorState`) and `machines/devices.rs` (item-loop update, signals,
fuel slot, meltdown, power sync, snapshot, API). The power side stays in
`sim/power/device.rs` (`power.md` §10.2); before each solve `devices::sync_power`
copies P, `PowerOn`, T, t and the optimal ranges into it, and the reactor update reads
the grid's `Load` and current consumption back. Tests: unit tests in `reactor.rs`
(ranges table §5, heat and boost, temperature step, rate cap, C step and P = 0, every
auto-control branch, signal control hold/rate/expiry/power-off/shutdown, §17.2 failure
timers incl. condition 50 %, invulnerable and s = 0.5, broken update, saved attributes
through the setters), `crates/abyssal-sim/tests/reactor_engine_sonar.rs` (§17.1 worked
example tick by tick at ticks 1, 2, 60, 300, 600, 1200, 5400 — F*, F, t*, t, C, T,
output and rod condition within max(2·10⁻³, 2·10⁻⁴ relative) —, signal text and order, power
switch and `shutdown`, overheating fire then meltdown with contents broken) and the
ignored install test `every_install_sub_runs_reactors_engines_and_sonar`.

Done: §2.1 attributes through their setters in element order (prefab element, then the
saved element); §2.2 runtime state; §2.3 `set_last_user` (degree of success supplied by
the caller); §3.1 fuel as the container's OnContaining effects (`Containable` children
of the item's `ItemContainer` with an `OnContaining` effect targeting `This` and an
`AvailableFuel` value, first matching containable by identifier or tag, `excludebroken`),
run in the container's slot of the item loop, so the XML component order decides what
the reactor sees; §3.2 rod condition loss through the condition setter and
`fuel_percentage_left`; §4.1–4.4 in order, with the signals sent between the phases;
§5; §6 boost (`press_boost`, decay); §7.2 signal inputs; §8.1 timers, the fire through
`PowerNet::fires` (started by the fire system in the spawn stage, size 10 at the item);
§8.2 meltdown (item and contents to condition 0, hook event); §9 broken update; §12
signals; §14 edge cases.

Hooks (outbox `MachineEvents`, cleared before each solve): `ReactorMeltdown` (a record for
the client and tests; the OnBroken effects themselves run inside the condition write, see
below). §8.2 step 1 is applied (2026-12-21): with `ExplosionDamagesOtherSubs` false every
explosion of the reactor component's OnBroken effects gets every other loaded submarine
added to its ignored list, kept per item and effect (`ExplosionIgnoredSubs` in
`sim/weapons/explosion.rs`), before the condition write runs them; the ignored subs skip
the explosion's wall damage (`attacks-and-explosions.md` §9.5, `wall-damage.md` §4.4).
Tests: `tests/misc_items.rs` `meltdown_ignores_other_subs_when_asked`, install
`tests/misc_items_install.rs` `reactor_meltdown_spares_other_subs`. Not implemented: §2.3 the campaign
round-end rule, §2.4 talents and upgrades (multipliers 1), §4.1
step 8 (AI sound range), §4.2 step 1 hint, §10 network,
the outpost `ParameterOverride`, the friendly-outpost exemption (no levels: never
connected), the karma hook. §4.1 step 2 and §11 (2026-12-22): `devices::operate_reactor` and
`reactor_success`; the bots' objective does not call them yet (`ai-objectives.md` §5.3). Rod condition loss and the meltdown's direct condition changes are executed
(they are reactor code in §3.2/§8.2, not status effects); the OnBroken effects run
through the item's condition setter (`repair::set_condition`) at the meltdown's write.

Assumptions:
1. The ranges are computed once at map load from the loaded state (§17.1's first tick
   needs the optimal fission midpoint 45 before any update ran).
2. "Received within the last 1 s" is `now − time < 1`; game time is (tick + 1) × step.
3. Rapid adjustment: "a game session exists" always; "last user not a player" asks whether a
   player has operated the reactor in this round; the saved `LastUserWasPlayer` does not count.
4. After a meltdown the update still zeroes available fuel (only the fire step is
   skipped).
5. Approaches "by at most x without overshooting" snap to the target when the
   difference is ≤ x.

Spec questions: §9 says the 1000 × dt temperature drop reaches 0 "within one tick from
any value", but 1000/60 ≈ 16.7 per tick (6 ticks from 100); implemented as the formula.

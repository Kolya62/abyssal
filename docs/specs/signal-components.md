# Signal item components (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes every item component
whose main job is to produce, transform or consume signals: logic gates, NOT, arithmetic,
modulo, exponentiation, rounding/function, trigonometry, equals/greater, memory, delay,
oscillator, signal check, concatenation, regular-expression find, colour, multiplexer and
demultiplexer, the signal side of relays and lights, the motion/water/oxygen/smoke
sensors, terminals, button terminals, custom interfaces and the controller's signal
outputs: attributes and defaults, saved state, inputs and outputs, per-tick behaviour,
number parsing and formatting, timeouts and edge cases, with values from the vanilla
item XML in the install.

The wiring and delivery mechanism (signal record, sending, wire walk, step count, recipient
trail, deferral, junction boxes, wifi, number text rules, sync table) is in
`signals.md`; this spec refers to it as **S§n**. In particular:

- **float parse** = S§15.1 (invariant, failure → 0), **float text** = S§15.2 (shortest
  round-trip, scientific above 9 digits or below 0.0001, `-0`, `NaN`, `Infinity`),
  **integer parse/text** = S§15.3/15.4.
- **send** = item send by connection name (S§5.1). A **fresh** signal has step count 0,
  no sender, source = this item, strength 1. **Forward** = send the received record with
  a changed value (step count, sender, source, strength carried along).
- "true" = value is not exactly `"0"` unless stated (S§7.2).
- Updates run once per tick in item list order with delta time dt = the fixed step
  1/60 s as a 32-bit float (0.016666668) (`game-loop.md` §3.3), only while the component
  is active, and the broken update (no sends) replaces the update at condition ≤ 0
  (S§13).
- Handlers run synchronously inside the sender's call (S§7) whether or not the
  component is active or the item broken.

Written in our own words; no code copied. "Derived" = from reading the reference source;
nothing here has been traced in the running game yet (§27).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`, `X/` = `Libraries/XNATypes/`.

## Sources

- `S/Items/Components/Signal/BooleanOperatorComponent/BooleanOperatorComponent.cs`,
  `AndComponent.cs`, `OrComponent.cs`, `XorComponent.cs`
- `S/Items/Components/Signal/NotComponent.cs`
- `S/Items/Components/Signal/ArithmeticComponent.cs`, `AdderComponent.cs`,
  `SubtractComponent.cs`, `MultiplyComponent.cs`, `DivideComponent.cs`
- `S/Items/Components/Signal/ModuloComponent.cs`, `ExponentiationComponent.cs`,
  `FunctionComponent.cs`, `TrigonometricFunctionComponent.cs`
- `S/Items/Components/Signal/EqualsComponent.cs`, `GreaterComponent.cs`
- `S/Items/Components/Signal/MemoryComponent.cs`, `V/Items/Components/Signal/MemoryComponent.cs`,
  `C/Items/Components/Signal/MemoryComponent.cs`
- `S/Items/Components/Signal/DelayComponent.cs`
- `S/Items/Components/Signal/OscillatorComponent.cs`
- `S/Items/Components/Signal/SignalCheckComponent.cs`
- `S/Items/Components/Signal/StringComponent.cs`, `ConcatComponent.cs`
- `S/Items/Components/Signal/RegExFindComponent.cs`
- `S/Items/Components/Signal/ColorComponent.cs`, `L/Utils/ToolBoxCore.cs` (HSV → RGB),
  `X/Color.cs` (float → byte channel conversion, MIT)
- `S/Items/Components/Signal/ConnectionSelectorComponent.cs`, `MultiplexerComponent.cs`,
  `DemultiplexerComponent.cs`, `V/…/ConnectionSelectorComponent.cs`,
  `C/…/ConnectionSelectorComponent.cs`
- `S/Items/Components/Signal/RelayComponent.cs` (signal side)
- `S/Items/Components/Signal/LightComponent.cs` (signal inputs),
  `V/Items/Components/LightComponent.cs` (state sync)
- `S/Items/Components/Signal/MotionSensor.cs`, `C/Items/Components/Signal/MotionSensor.cs`
  (client part is drawing only)
- `S/Items/Components/Signal/WaterDetector.cs`, `OxygenDetector.cs`, `SmokeDetector.cs`
- `S/Items/Components/Signal/Terminal.cs`, `V/…/Terminal.cs`, `C/…/Terminal.cs`
- `S/Items/Components/Signal/ButtonTerminal.cs`, `V/…/ButtonTerminal.cs`, `C/…/ButtonTerminal.cs`
- `S/Items/Components/Signal/CustomInterface.cs`, `V/…/CustomInterface.cs`, `C/…/CustomInterface.cs`
- `S/Items/Components/Machines/Controller.cs` (signal outputs only)
- `S/Items/Components/Repairable.cs` (only: `condition_out` exists; repair spec)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (defaults then attributes;
  editable properties always written)
- `S/Serialization/XMLExtensions.cs` (colour parse, `xml-reading.md` §4.5)
- `L/Utils/MathUtils.cs` (near-equality, positive modulo, validity), `X/MathHelper.cs`
  (clamp order, degree/radian constants, MIT)
- Install: `Content/Items/Electricity/signalitems.xml` (all vanilla signal items),
  `Content/Items/Button/button.xml`, `Content/Items/Command/command.xml`,
  `Content/Items/Weapons/explosives.xml`, `Content/Map/Outposts/OutpostItems.xml`,
  `Content/Items/Tools/tools.xml`

## 1. Shared rules

### 1.1 Property application order and the length caps

Component properties get their declared default first, then the prefab element's
attributes in file order (`submarine-format.md` §3.3.2, `map-entity-prefabs.md`). A sub
or save then applies its saved attributes on top (instance values for properties marked
"always instance value", which nearly all signal properties are).

Many components have `MaxOutputLength` / `MaxValueLength` (default 200, concat 256;
`Editable`, so always written to saves). Setting an output text **through the property**
(XML, editor, property-setting status effects, custom interface) truncates it to that
many characters, **except while the item's submarine is loading** (so saved long values
survive a load even if the cap is lower). Setting outputs via the `set_output` /
`set_falseoutput` **signal inputs** writes the field directly with **no** truncation in
most components (stated per component). The cap is applied with whatever cap value is in
effect at that moment; defaults are applied in declaration order (cap before outputs) so
default outputs are never truncated (derived; .NET reflection order).

### 1.2 Two-input timing pattern

Gates, arithmetic, concatenation and the comparison components remember, per input, "time
since a qualifying signal arrived" (t₁, t₂) and a `TimeFrame` (default 0, saved):

- Receiving resets the input's t to 0.
- In each update, an input is **fresh** when t ≤ `TimeFrame`; after the check t += dt.
- So with `TimeFrame` 0, an input counts only if it arrived since the component's previous
  update (an input sent every tick by any item counts every tick regardless of list order;
  a one-off input counts in exactly one update).
- Initial t (on creation) = max(2 × `TimeFrame`, 0.1) with the `TimeFrame` in effect at
  that moment (0 from defaults → 0.1): both inputs start stale.
- Setting `TimeFrame` to a value **larger** than the current one sets both t to
  max(2 × new, 0.1) (both stale) and then stores max(0, new). Setting a smaller value only
  stores it. (A prefab whose XML sets `TimeFrame` > 0 runs this setter before the timer
  storage exists: the setter fails, the property loader catches the failure, reports a
  content error naming the property, and `TimeFrame` stays 0; the component is still
  created. A saved instance value is applied later, after construction, and works.
  Vanilla prefabs never set it. Abyssal: report the same error and keep 0.)
- `TimeFrame` is in-game editable with two decimals; values are not otherwise clamped.

### 1.3 Sending conditions common to "output/false output" components

Where a component chooses between `Output` and `FalseOutput`, an **empty** chosen text
means "send nothing". Vanilla defaults are `"1"` / `"0"`, so such components send
continuously.

### 1.4 Precision of maths

All arithmetic is 32-bit float unless stated; each operation rounds to float. Transcendental
functions (sin, cos, tan, asin, acos, atan, atan2, pow, sqrt) use the platform maths library
in the original (float or double versions as stated); the last digit may differ between
platforms even in the original (UNVERIFIED; Abyssal should use correctly rounded or
documented implementations and compare text in parity tests with a tolerance where noted).

## 2. Logic gates (`AndComponent`, `OrComponent`, `XorComponent`)

Vanilla items `andcomponent`, `orcomponent`, `xorcomponent`: no attributes besides
`canbeselected`. Connections: `signal_in1`, `signal_in2`, `set_output`,
`set_falseoutput` (inputs), `signal_out`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `TimeFrame` | 0 | yes | §1.2 |
| `MaxOutputLength` | 200 | written (editable) | ≥ 0 |
| `Output` | `"1"` | yes | Setting it via property re-activates the component; truncated §1.1. |
| `FalseOutput` | `"0"` | yes | Same. |

State: t₁, t₂; last sender per input. Active on creation.

**Inputs**

- `signal_in1` / `signal_in2`: a value of exactly `"0"` is **ignored completely** (no timer
  reset, no wake-up). Any other value (including empty, `"false"`) resets that input's t to
  0, remembers the signal's sender for that input and activates the component.
- `set_output` / `set_falseoutput`: store the value as is (no truncation, no
  re-activation).

**Update**

1. Count fresh inputs n (§1.2), noting whether both are stale; then add dt to both t.
2. State: AND n = 2 (both fresh), OR n ≥ 1, XOR n = 1.
3. Chosen text = `Output` if state else `FalseOutput`.
4. If the chosen text is empty: if the state is false and both inputs are stale, the
   component deactivates (wakes again on a non-`"0"` input). Stop.
5. Send a fresh signal with the chosen text on `signal_out`, sender = input 1's last
   sender, or input 2's if none.

Note the gate treats "a non-`"0"` signal arrived recently" as true; there is no "false"
input: a `"0"` simply does not refresh the input.

An empty `Output` is kept as empty: the saved attribute is applied as is (no fallback to
the default `"1"`; `Output`/`FalseOutput` always use the instance value, and the prefab
has no upgrade rule for them). Vanilla uses this for **self-closing doors**: Humpback's
OR gates 387–391 are saved with `Output=""`, `FalseOutput="0"`, `TimeFrame="4"`, fed by a
motion sensor and wired to a door's or hatch's `set_state` (sensor 349 → OR 389 → door 265;
348 → 388 → door 264; 283 → 387, 360 → 390, 373 → 391 → hatches 392, 393, 395). While
the sensor fired in the last 4 s the gate sends nothing (the door keeps its state); after
4 s without detection it sends `"0"` every update and the door closes. The chain never
opens the door; characters open it by using it (`ai-human.md` §5.6).

## 3. NOT (`NotComponent`)

Vanilla `notcomponent`: `signal_in`, `signal_out`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `ContinuousOutput` | false | yes | Setting it also sets the component active to the same value. |

Not active by default (the default `false` is applied as "inactive").

- **`signal_in`**: new value = `"1"` if the received value is `"0"` or empty, else
  `"0"`; power := 0; **forward** on `signal_out` immediately (inside the sender's call);
  remember "received since last update". Other connection names: ignored (no generic
  inputs).
- **Update** (only when active, i.e. continuous): apply `OnActive` effects; if nothing was
  received since the previous update, send a fresh `"1"`; clear the flag.

So without continuous output a NOT only inverts what it receives, one output per input,
with no output when idle.

## 4. Arithmetic (`AdderComponent`, `SubtractComponent`, `MultiplyComponent`, `DivideComponent`)

Vanilla `addercomponent`, `subtractcomponent`, `multiplycomponent`, `dividecomponent`:
`signal_in1`, `signal_in2`, `signal_out`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `ClampMax` | 999999 | yes | Editor range ±999999 (not enforced in code). |
| `ClampMin` | −999999 | yes | |
| `TimeFrame` | 0 | yes | §1.2 |

State: received values a, b (floats, start 0); t₁, t₂; senders. Inactive on creation.

- **`signal_in1` / `signal_in2`**: float parse (failure → 0) into a / b, remember sender,
  t := 0, activate. Every value counts, including `"0"`.
- **Update**:
  1. both stale? → deactivate after this update; either stale? → no output. (Both checks
     use the t before adding dt; then dt is added.)
  2. r = a + b, a − b, a × b or a ÷ b. Divide: if b is nearly 0 (S§2.1: b = 0 or |b| < 10⁻⁴)
     the result is NaN.
  3. If r is NaN or ±∞: send nothing.
  4. Clamp: first r := `ClampMax` if r > `ClampMax`, then r := `ClampMin` if r <
     `ClampMin` (so with min > max the result is always min).
  5. Send a fresh signal with float text of r on `signal_out`, sender = input 1's or input
     2's.

Example: a = `"0.1"`, b = `"0.2"` both every tick → `"0.3"` every tick (32-bit sum rounds
to the float nearest 0.3). a = `"1"`, b = `"3"`, divide → `"0.33333334"`. a = `"1e6"`,
b = `"1"`, adder → 1000001 clamped to 999999 → `"999999"`. a = `"abc"` → treated as 0.

## 5. Modulo (`ModuloComponent`)

Vanilla `modulocomponent`: `signal_in`, `set_modulus`, `signal_out`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `Modulus` | 1 | written (in-game editable) | A value nearly 0 (|v| < 10⁻⁴ or 0) is replaced by 1. |

Active (no update logic besides `OnActive` effects).

- **`set_modulus`** or **`modulus`**: float parse (failure → 0 → stored as 1).
- **`signal_in`**: float parse (failure → 0); r = value remainder modulus using
  **truncated** division (sign follows the dividend, like C `fmod`): 7.5 mod 2 = 1.5,
  −7.5 mod 2 = −1.5, −4 mod 2 = −0 → text `"-0"`; ∞ mod m = NaN → `"NaN"`; x mod ∞ = x.
  Forward float text of r on `signal_out` immediately.

## 6. Exponentiation (`ExponentiationComponent`)

Vanilla `powcomponent`: `signal_in`, `set_exponent`, `signal_out`.

| Attribute | Default | Saved |
|---|---|---|
| `Exponent` | 1 | written (in-game editable) |

- **`set_exponent`** or **`exponent`**: float parse directly into the exponent (failure →
  **0**).
- **`signal_in`**: float parse (failure → 0); r = value raised to exponent computed in
  double precision (IEEE/.NET `pow` rules: negative base with non-integer exponent → NaN,
  0 to a negative power → +∞, anything to the power 0 → 1 including NaN) and rounded to
  float (overflow → ∞). Forward float text: NaN and infinities are sent as `"NaN"`,
  `"Infinity"`, `"-Infinity"`. Example 2^0.5 → `"1.4142135"`.

## 7. Function (`FunctionComponent`)

Vanilla items (attribute `function`): `roundcomponent` Round, `ceilcomponent` Ceil,
`floorcomponent` Floor, `factorialcomponent` Factorial, `abscomponent` AbsoluteValue,
`squarerootcomponent` SquareRoot. Connections `signal_in`, `signal_out`.

| Attribute | Default | Saved |
|---|---|---|
| `Function` | Round | **no** (prefab value; not editable) |

**`signal_in`**: float parse; on **failure the signal is ignored** (no output). Then:

| Function | Result |
|---|---|
| Round | Round half to **even** (2.5 → 2, 3.5 → 4, −2.5 → −2); a result of −0 becomes +0 (−0.4 → `"0"`). |
| Ceil | Ceiling; −0 becomes +0 (−0.5 → `"0"`). |
| Floor | Floor; no zero fix (input `"-0"` → `"-0"`). |
| Factorial | n = min(value, 20) truncated toward zero to a 32-bit integer (NaN stays NaN through the minimum and converts to the most negative integer on x64 or to 0 on platforms with saturating conversion; −∞ likewise; either way n ≤ 0, so NaN and −∞ give `"1"`, +∞ gives 20!); product 1·2·…·n in 64-bit unsigned (n ≤ 0 → 1); converted to float. 5 → `"120"`, 10 → `"3628800"`, 12 → `"479001600"`, 13 → `"6.227021E+09"`, 20 (and anything above) → `"2.432902E+18"`, 3.9 → `"6"`, −3 → `"1"`. |
| AbsoluteValue | |value| (−0 → 0, NaN stays NaN). |
| SquareRoot | value < 0 → **ignored** (no output); √−0 = −0 → `"-0"`; NaN → `"NaN"`. |

Forward the float text on `signal_out` immediately.

## 8. Trigonometric functions (`TrigonometricFunctionComponent`)

Vanilla items (attribute `function`): `sincomponent` Sin, `coscomponent` Cos,
`tancomponent` Tan, `asincomponent` Asin, `acoscomponent` Acos, `atancomponent` Atan.
Connections `signal_in`, `signal_out`; Atan also `signal_in_x`, `signal_in_y`.

| Attribute | Default | Saved |
|---|---|---|
| `Function` | Sin | **no** (prefab value) |
| `UseRadians` | false | yes |

Degree ↔ radian conversion: value × π/180 (resp. 180/π) computed in double and rounded
to float once. Active.

**Handler** (runs for a signal into **any** connection of the item except Atan's x/y
inputs; the connection name is not checked): float parse (failure → 0); remember the
sender; then by function:

| Function | Rule |
|---|---|
| Sin, Cos | Convert degrees → radians unless `UseRadians`; float sine/cosine. |
| Tan | Convert as above; if (radians remainder π) is nearly equal to π/2 as a float (S§2.1, ε 10⁻⁴: relative test, i.e. |r − π/2| < 10⁻⁴ × (|r| + π/2)), the value is **left as the converted radians** and sent as is; otherwise float tangent. 90° → `"1.5707964"`; −90° → remainder is −π/2, not +π/2 → tangent of −1.5707964 ≈ `"22877332"` (sign as computed by the maths library; UNVERIFIED digits). |
| Asin, Acos | Only if −1 ≤ value ≤ 1: float arcsine/arccosine, converted to degrees unless radians. Outside the range (or NaN) the **input value is sent unchanged**. asin 0.5 → `"30"`. |
| Atan via `signal_in` | Float arctangent of the value, converted to degrees unless radians. |
| Atan via `signal_in_x` / `signal_in_y` | Store the parsed value as x / y, reset that input's timer to 0; **no immediate output**. |

Then (except the stored-x/y case) forward the float text on `signal_out` immediately.

**Update** (only Atan does anything): for each of x, y: timer += dt; if timer > 0.1 s
the stored value becomes NaN. If neither is NaN: angle = atan2(y, x) in double, rounded
to float, converted to degrees unless radians; send a fresh signal with its float text,
sender = the last remembered sender. Edge: stored x, y start at 0 with timers 0, so a
newly created atan component sends `"0"` (atan2(0, 0)) on its first 5 updates; the timers
pass 0.1 on the 6th (float sum of six dt = 0.10000001) (derived).

Examples (degrees): sin 30 → `"0.5"`, sin 45 → `"0.70710677"`, sin 180 →
`"-8.742278E-08"`, tan 45 → `"1"`, atan2(1, 1) → `"45"` (last digits UNVERIFIED, §1.4).

## 9. Equals (`EqualsComponent`)

Vanilla `equalscomponent`: `signal_in1`, `signal_in2`, `signal_out`, `set_output`,
`set_falseoutput`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `MaxOutputLength` | 200 | written | |
| `Output` | `"1"` | yes | §1.1 truncation |
| `FalseOutput` | `"0"` | yes | |
| `Value1`, `Value2` | `""` | yes | Fixed values used instead of a stale input. |
| `TimeFrame` | 0 | yes | §1.2 |

State: stored texts v₁, v₂ (start "none"), t₁, t₂, senders. Always active (never
deactivates).

- **`signal_in1` / `signal_in2`**: store the value (any value, including `"0"`), t := 0,
  remember sender.
- **`set_output` / `set_falseoutput`**: store as is (no truncation).
- **Update**: for each input: if fresh → "send"; else if its fixed value is non-empty →
  v := fixed value and "send". Add dt to t. If "send": text = `Output` if v₁ equals v₂
  (ordinal, case-sensitive; "none" equals only "none") else `FalseOutput`; empty → nothing;
  otherwise send fresh with sender = input 1's or 2's.

Note: only **one** fresh input (or one fixed value) is needed; the other side compares its
last stored text, however old (derived). With `Value2 = "5"` and nothing wired to input 2,
the component compares each fresh input 1 with `"5"`.

## 10. Greater (`GreaterComponent`)

Vanilla `greatercomponent`: same connections as equals. Same attributes, except
`Value1`/`Value2` accept only numbers: a value that fails float parse is stored as `""`
(and its number as 0).

State: received numbers n₁, n₂ (start 0), fixed numbers, t₁, t₂. Always active.

- **`signal_in1` / `signal_in2`**: float parse (failure → 0) into n₁ / n₂, t := 0 (sender
  **not** remembered).
- Other names: as equals (`set_output`, `set_falseoutput`).
- **Update**: as equals, but a stale input with a non-empty fixed value uses the fixed
  number **for this update only** (the received number is kept). Text = `Output` if n₁ >
  n₂ (false when either is NaN) else `FalseOutput`; sends a fresh signal **without
  sender**.

## 11. Memory (`MemoryComponent`)

Vanilla `memorycomponent`: `signal_in`, `lock_state` (alias `signal_store`), `signal_out`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `MaxValueLength` | 200 | written | |
| `Value` | `""` | yes | Stored text; truncated §1.1 (also when written by signal). |
| `Writeable` | true | yes (editable) | |

Always active.

- **Update**: send a fresh signal with `Value` on `signal_out` **every tick, even when
  empty**.
- **`signal_in`**: if writeable, `Value` := received value (truncated to the cap); if it
  changed, schedule a state sync (S§14: 0.5 s debounce, server only).
- **`signal_store`** or **`lock_state`**: writeable := (value is exactly `"1"`). Despite
  the vanilla name `lock_state`, `"1"` **enables** writing and anything else (including
  `"true"`) disables it.

Latch example §26.3.

## 12. Delay (`DelayComponent`)

Vanilla `delaycomponent`: `signal_in`, `signal_out`, `set_delay`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `Delay` | 1.0 s | yes | Editor 0…60 with two decimals; the property itself does not clamp. |
| `ResetWhenSignalReceived` | false | yes | |
| `ResetWhenDifferentSignalReceived` | false | yes | |

Derived values, recomputed whenever `Delay` is set to a **different** value:
D = trunc(delay ÷ step) with delay as float widened to double and step = 1/60 in double
(so 1.0 → 60, 0.1 → 6, 0.05 → 3, 0.3 → 18, **0.7 → 41**, 0.01 → 0, 60 → 3600; negative
delays give negative D); queue capacity = 2 × max(D, 1); and the queue is cleared (the
"last entry" reference below is **not** cleared by this).

State: a FIFO queue of entries (signal, countdown, remaining duration), and a reference to
the most recently created entry ("last entry"). Not saved: a delay loses its queue on
save/load.

**`signal_in`**:

1. If the queue holds ≥ capacity entries: drop the signal (even one that could merge).
2. If `ResetWhenSignalReceived`: clear the queue and the last-entry reference.
3. If `ResetWhenDifferentSignalReceived` and the queue is non-empty and the **head**
   entry's value differs: clear both.
4. **Merge**: if a last entry exists, has the same value and nearly the same strength
   (S§2.1)
   (10⁻⁴), and either (its countdown + its duration = D, i.e. it was extended every tick
   up to now) or (its countdown ≤ 0 and its duration > 0, i.e. it is being emitted right
   now): its duration += 1; stop.
5. Otherwise create an entry (countdown D, duration 1), append it, make it the last
   entry, activate.

**Update**:

1. Queue empty → deactivate; stop.
2. Every entry's countdown −= 1.
3. While the queue is non-empty and the head's countdown ≤ 0: head duration −= 1; send a
   fresh signal with the head's value, the head's sender and strength on `signal_out`
   (step count 0, source = the delay); if the head's duration ≤ 0, remove it (if the queue
   was cleared meanwhile by a re-entrant reset, nothing to remove) and continue with the
   next head (several due entries are all emitted in this update); else stop.

**`set_delay`**: parse with the permissive "any" number style (S§15.1); if it parses:
clamp to 0…60; if the queue is non-empty and the new value differs from the current
delay, clear the queue and the last entry; then set `Delay` (recomputing D etc. if
different).

Consequences:

- The delay counts **updates**, not seconds; D is truncated (0.7 s → 41 ticks).
- List order matters by one tick: an entry created **before** the delay's own update in a
  tick gets its first decrement in that same tick and is emitted D − 1 updates later; one
  created **after** is emitted D updates later (worked example §26.2).
- A constant input (same value every tick) becomes one entry whose duration grows; the
  output is a constant stream of the same length shifted by the delay.
- Changing values every tick (e.g. a sawtooth) fill one entry per tick: up to 2D entries;
  more are dropped.
- A delay below one step (D = 0) emits in its next update.

## 13. Oscillator (`OscillatorComponent`)

Vanilla `oscillator`: `outputtype="Pulse"` `frequency="1"`; connections `set_frequency`,
`set_outputtype`, `signal_out`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `OutputType` | Pulse | yes | Pulse, Sawtooth, Sine, Square, Triangle. |
| `Frequency` | 1 Hz | yes | Clamped 0…240. |

State: phase (float, starts 0, not saved; shared by all wave types). Always active.

**Update** (fresh signals, no sender):

| Type | Behaviour |
|---|---|
| Pulse | If frequency ≤ 0: nothing. Phase += dt; interval = 1 ÷ frequency (float); while phase ≥ interval: send `"1"`, phase −= interval. (At 240 Hz: 4 sends per tick.) |
| Sawtooth | Phase := (phase + dt × frequency) remainder 1 (truncated remainder; phase stays ≥ 0); send float text of phase. |
| Square | Same phase step; send `"0"` if phase < 0.5 else `"1"`. |
| Sine | Same phase step; x = phase × 2π (float product, 2π as float 6.2831855); send the **double** text (threshold 17, S§15.2) of the double-precision sine of x. |
| Triangle | Same phase step; out = 4 × \|((phase − 0.25) positive-remainder 1) − 0.5\| − 1 (float; positive remainder = ((a rem 1) + 1) rem 1); send float text. Values: 0 at phase 0, 1 at 0.25, 0 at 0.5, −1 at 0.75. |

Inputs:

- **`set_frequency`** or **`frequency_in`**: float parse; if it parses, frequency :=
  clamp(value, 0, 240). In any case (even on failure) the component is activated.
- **`set_outputtype`** or **`set_wavetype`**: enum parse (S§15.5: case-sensitive
  `Pulse`/`Sawtooth`/`Sine`/`Square`/`Triangle`, or a decimal number; `"7"` is accepted and
  then matches no type → the oscillator sends nothing until changed). Failure keeps the
  type. The phase is kept across type changes (a Pulse phase is in seconds, others in
  cycles).

Worked example §26.1.

## 14. Signal check (`SignalCheckComponent`)

Vanilla `signalcheckcomponent`: `signal_in`, `set_output`, `set_targetsignal`,
`signal_out`, `set_falseoutput`.

| Attribute | Default | Saved |
|---|---|---|
| `MaxOutputLength` | 200 | written |
| `Output` | `"1"` | yes (§1.1) |
| `FalseOutput` | `"0"` | yes (§1.1) |
| `TargetSignal` | `""` | yes (no cap) |

No update.

- **`signal_in`**: text = `Output` if the value equals `TargetSignal` (ordinal) else
  `FalseOutput`; empty → nothing; else **forward** with that value.
- **`set_output`**: through the property (truncated §1.1).
- **`set_falseoutput`**: stored as is (no truncation).
- **`set_targetsignal`**: stored as is.

## 15. Concatenation (`ConcatComponent`)

Vanilla `concatcomponent`: `signal_in1`, `signal_in2`, `signal_out`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `TimeFrame` | 0 | yes | §1.2 |
| `MaxOutputLength` | 256 | written | ≥ 0 |
| `Separator` | `""` | written (in-game editable) | |

Inactive on creation.

- **`signal_in1` / `signal_in2`**: store the value (any, including `"0"` and empty),
  t := 0, activate.
- **Update**: as arithmetic (§4 step 1: both stale → deactivate; either stale → no
  output); out = v₁ + separator + v₂ (separator only if non-empty), cut to the first
  `MaxOutputLength` characters (UTF-16 code units); send fresh (no sender), even if empty.

## 16. Regular-expression find (`RegExFindComponent`)

Vanilla `regexcomponent`: `signal_in`, `signal_out`, `set_output`, `set_falseoutput`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `MaxOutputLength` | 200 | written | |
| `Output` | `"1"` | yes | §1.1 truncation. In capture mode it is the **group name** to output. |
| `FalseOutput` | `"0"` | yes | No cap. |
| `UseCaptureGroup` | false | yes | |
| `OutputEmptyCaptureGroup` | false | yes | |
| `ContinuousOutput` | true | yes | |
| `Expression` | `""` | yes | .NET regular expression. |

State: compiled expression (or none), received text (none at start), previously matched
text, previous result (false), previous groups, timed-out flag, slow-match counter,
"non-continuous output already sent" (true at start). Always active.

**Setting `Expression`** to a different text: store it; previously matched text := `""`;
compile it (.NET dialect, default options, 50 ms match timeout); if compilation fails the
**previous compiled expression stays in use** and the timed-out flag is left as it was;
on success the timed-out flag is cleared.

**`signal_in`**: received text := value; "already sent" := false.
**`set_output`** (property, truncated) / **`set_falseoutput`** (property, no cap).

**Update**:

1. Timed out → send `"TIMEOUT"` (fresh) every tick; stop.
2. Expression blank (empty or white space) or nothing compiled → stop.
3. Not continuous and already sent → stop.
4. If the received text exists and differs from the previously matched text: run the
   match (first match anywhere). Wall-clock measurement: a match taking longer than 1 ms
   increments the slow counter, reaching 3 consecutive slow matches counts as a timeout; a
   fast match resets the counter. The .NET 50 ms timeout also counts as a timeout. On
   timeout: timed-out flag set, previous result false, stop. On any other failure: send
   `"ERROR"`, previous result false, stop. Otherwise store result, groups (only in capture
   mode on success) and previously matched text := received text.
5. Output text: success and capture mode → the group whose **name** equals `Output`
   (unnamed groups are named by their number: `"0"` whole match, `"1"` …): its captured
   text, with empty text allowed if `OutputEmptyCaptureGroup`; no such group →
   `FalseOutput`. Success without capture mode → `Output`. No success (or nothing received
   yet) → `FalseOutput`.
6. Send it (fresh) if non-empty, or if empty and allowed. If not continuous, mark
   "already sent".

So with defaults and an expression set, the component sends `"0"` every tick before any
input, and re-evaluates only when the input text changes.

**Compatibility**: the expression language is .NET's (backreferences, lookaround, named
groups `(?<n>…)`, `(?'n'…)`, balancing groups, inline options, Unicode categories,
culture-invariant case folding). Abyssal needs an engine accepting the same dialect with
the same match results (OPEN: choose/implement; a Rust `regex`-only engine is not
enough). The 1 ms wall-clock rule is timing-dependent and therefore not deterministic
across machines even in the original; Abyssal may reproduce it with a measured budget
(document the choice in an ADR).

## 17. Colour (`ColorComponent`)

Vanilla `colorcomponent`: `signal_r`, `signal_g`, `signal_b`, `signal_a`, `signal_out`.

| Attribute | Default | Saved |
|---|---|---|
| `UseHSV` | false | yes |

State: four floats (start 0), output text (start `"0,0,0,0"`). Always active.

- **Inputs**: float parse (failure → 0) into the channel; recompute the output text.
- **Output text**: RGB mode: `r,g,b,a` as float texts of the four values unchanged (no
  clamping or scaling). HSV mode: r, g, b inputs are hue (degrees), saturation, value:
  c = v × s; h = clamp(hue, 0, 360) ÷ 60 (NaN stays NaN); x = c × (1 − |(h remainder 2)
  − 1|); (R, G, B) = (c, x, 0) for 0 ≤ h ≤ 1, (x, c, 0) for 1 < h ≤ 2, (0, c, x) for
  2 < h ≤ 3, (0, x, c) for 3 < h ≤ 4, (x, 0, c) for 4 < h ≤ 5, (c, 0, x) for 5 < h ≤ 6,
  (0, 0, 0) otherwise (NaN); m = v − c; each channel byte = clamp(trunc((channel + m) ×
  255), 0, 255) (a NaN product becomes 0); the text is the three **byte values** (as
  float text of whole numbers, e.g. `255`) and the alpha input unchanged:
  hue 60, s 1, v 1, a 1 → `"255,255,0,1"`; hue 120 → `"0,255,0,1"`; s 0, v 0.5 →
  `"127,127,127,a"`.
- **Update**: send the output text (fresh) every tick.

## 18. Multiplexer and demultiplexer

Vanilla `multiplexercomponent` (`signal_in0`…`signal_in9`, `set_input`, `move_input`,
`signal_out`, `selected_input_out`) and `demultiplexercomponent` (`signal_in`,
`set_output`, `move_output`, `signal_out0`…`signal_out9`, `selected_output_out`).

| Attribute | Default | Saved |
|---|---|---|
| `SelectedConnection` | 0 | yes |
| `WrapAround` | true | yes |
| `SkipEmptyConnections` | true | yes |

Connection count N = number of the item's **input** connections whose name starts with
`signal_in` (multiplexer) / **output** connections starting with `signal_out`
(demultiplexer), counted when the item has loaded (vanilla: 10).

**Setting the selection** to k: k := max(0, k); if N is known (after item load), k :=
min(k, N − 1); selected name = `signal_in` + k (resp. `signal_out` + k); selected text =
integer text of k; if it changed, schedule a sync (S§14, 0.5 s debounce, server). Values
set before item load (prefab, saved attribute) are not clamped to N until the next set
(derived: a saved 15 with 10 inputs selects the non-existent `signal_in15`).

**Multiplexer handler**: a name starting with `signal_in`: if it equals the selected
name, **forward** the signal on `signal_out`; otherwise ignore. Other names → selector
inputs below with `set_input` / `move_input`.

**Demultiplexer handler**: `signal_in` → **forward** on the connection named by the
selection (nothing if no such connection). Other names → selector inputs with
`set_output` / `move_output`.

**Selector inputs**:

- set: integer parse (S§15.3); if it parses, set the selection.
- move by m (integer parse; ignored on failure): one step = with wrap-around: k := ((k
  + m) mod N + N) mod N; without: k := k + m through the setter (clamped 0…N−1). If
  `SkipEmptyConnections`: repeat the step up to N times, stopping as soon as some
  connection with the selected name has a wire or a circuit-box link; otherwise one step.

**Update**: active only if the item has a connection named `selected_input_out`
(multiplexer) / `selected_output_out` (demultiplexer) (decided at item load); sends the
selected index text (fresh) every tick.

## 19. Relay (signal side)

Power side and state attributes: `power.md` §8. Vanilla `relaycomponent`:
`canbeoverloaded="false"` `vulnerabletoemp="false"`; connections `power_in`,
`signal_in1`…`signal_in5`, `toggle`, `set_state`, `power_out`, `signal_out1`…`signal_out5`,
`state_out`, `load_value_out`, `power_value_out`.

Pairs: `signal_in`→`signal_out`, `signal_in1`…`signal_in5`→`signal_out1`…`signal_out5`
(and `power_in`→`power_out` for the load-time pair check; a missing partner is a content
error).

Handler (replaces the generic one and the junction-box pass-through):

1. Ignore if the relay's condition ≤ 0 or the connection is a power connection.
2. Pair input → if on, **forward** the signal on the paired output; off → drop.
3. `toggle`: value ≠ `"0"` → flip the state. `set_state`: state := value ≠ `"0"`.
   Multiplayer clients **ignore** both (state comes only from the server, 1-bit event on
   every change, S§14). Single player and server apply them.

Update outputs (`power.md` §8.5): `state_out` `"1"`/`"0"`, `power_value_out`,
`load_value_out`, every tick.

## 20. Light component (signal inputs)

The lighting behaviour (range, colour, flicker, blink, power, placement, inherited active
state) is `light-component.md`.
Vanilla `lightcomponent` items (`toggle`, `set_state`, `set_color`), lamps (power plus
the same inputs), alarm buzzer / emergency siren (`toggle`, `set_state`).

| Attribute | Default | Saved |
|---|---|---|
| `IsOn` | false | yes (editable) |
| `IgnoreContinuousToggle` | false | no |

- **`toggle`**: value ≠ `"0"` → if `IgnoreContinuousToggle` is off, or the last toggle
  signal arrived more than 0.1 s of total game time ago, flip `IsOn`; in both cases
  remember the time of this toggle signal. (With the option on, a toggle signal sent every
  tick flips once and then keeps refreshing the time, so it never flips again until it
  pauses > 0.1 s.)
- **`set_state`**: `IsOn` := value ≠ `"0"`.
- **`set_color`**: if the text differs from the last colour text received: colour :=
  colour parse of the text (`xml-reading.md` §4.5, no error messages, failure → white);
  remember the text.
- Setting `IsOn` also sets the component active to the same value. On a server, an
  on/off change is synchronised after a 0.5 s quiet period if it differs from the last
  sent state (1 bit).

## 21. Motion sensor (`MotionSensor`)

Vanilla `motiondetector`: `range="100"`; connection `state_out`.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `Target` | `Any` | yes | Flags: Human 1, Monster 2, Wall 4, Pet 8, Submarine 16, Outpost 32; Any = 15 (Human, Monster, Wall, Pet). Read from XML/saves with the .NET enum parse **ignoring case**: comma-separated flag names (`human, Monster`), white space around names allowed, decimal numbers accepted; an invalid text reports an error and leaves the value unchanged. Written as .NET flag text (`Any`, `Human, Monster`, `Human, Submarine`, a number for undefined bits). |
| `TargetCharacters` | `""` | written (editable) | Split on `,` with each entry trimmed, as case-insensitive identifiers (species, group or tag); blank → none. Written back joined with `,`. |
| `IgnoreDead` | false | yes | |
| `RangeX`, `RangeY` | 0 | yes | Clamped 0…1000 px. |
| `range` (legacy, prefab only) | — | — | If present, sets both ranges at construction (after the properties). |
| `DetectOffset` | `0,0` | written (editable) | Clamped to ±range per axis when set (with the ranges in effect then). Mirrored with the item's flip. |
| `UpdateInterval` | 0.1 s | yes | Editor 0.1…100; not clamped in code. |
| `MaxOutputLength` | 200 | written | |
| `Output` / `FalseOutput` | `"1"` / `"0"` | yes | §1.1 |
| `MinimumVelocity` | 0 m/s | yes | |
| `DetectOwnMotion` | true | yes | |
| `onlyhumans` (legacy, saved element) | — | — | `true` → Target := Human after loading. |
| `MotionDetected` | false | no | Readable by conditionals; setting it in XML has no lasting effect. |

State: detection timer, starting at a random value from the float range helper with
bounds 0 and `UpdateInterval` (`random.md` §3), drawn at construction from the
**unsynced** stream (the helper's default). The first detection therefore happens at a
machine-dependent tick within the first interval; it is not synchronised.

**Update** (always active; nested in another component it follows that one's active state):

1. Send `Output` if detected else `FalseOutput` (unless empty) on `state_out` as a fresh
   signal with **step count 1**.
2. If detected: apply `OnUse` effects (dt).
3. Timer −= dt; if still > 0 stop. Otherwise detected := false, timer := interval, and
   test in this order, stopping at the first hit (detected := true):
   1. **Own motion**: the item has an enabled physics body, `DetectOwnMotion` is on and
      |vx| or |vy| of the body > minimum velocity.
   2. Detection rectangle: centre = item world position + offset; integer rectangle with
      corner ((int)(cx − rx), (int)(cy − ry)) and size ((int)(2rx), (int)(2ry)).
   3. **Level walls** — only if the item is outside any hull, inside a submarine, and
      walls, subs or outposts are targets, and a level is loaded and the submarine moves
      faster than the minimum velocity on either axis: for the level cells returned for
      the **item's world position** (not the detection centre) with search depth 1, i.e.
      the cells of the level's cell grid within ±1 grid cell of the cell containing that
      position (clamped to the grid), plus the level's extra walls as the level spec
      returns them: the item's position inside a cell, or any cell edge crossing any of the
      rectangle's four sides → hit.
   4. **Other submarines** (same outside-hull precondition, no own-velocity condition):
      for each loaded submarine except the item's own: unless walls are targets, skip
      outposts if outposts are not targets and skip player/AI subs if subs are not
      targets; skip if the relative velocity is below the minimum on both axes; if the
      sub's world borders intersect the rectangle and any wall structure of that sub
      intersects the rectangle → hit.
   5. **Characters** (if human, pet or monster is a target): for each character in list
      order: skip if spawned less than 1 s ago, if it does not match (dead and
      `IgnoreDead`; pet → needs Pet; human or in the human group → needs Human; else needs
      Monster; then, if target characters are listed, its species name, group or a tag must
      match one), or if |character x − centre x| > max(2 × `RangeX`, 500) or |character
      y − centre y| > max(2 × `RangeY`, 500) (character world position, detection centre
      including the offset; each axis with its own range); for each non-severed limb whose
      speed² ≥ minimum velocity² (sim units, m/s): if a circle at the limb's world
      position with radius = the limb body's maximum extent converted to display units
      (× 100) intersects the rectangle → hit.

   Maximum extent of a body (sim units): capsule (vertical) height ÷ 2 + radius;
   horizontal capsule width ÷ 2 + radius; circle radius; rectangle √((width ÷ 2)² +
   (height ÷ 2)²) (`physics.md` body shapes). Circle–rectangle test (integer rectangle,
   half sizes by **integer** division hw = w div 2, hh = h div 2, centre = (x + hw, y +
   hh)): dx = |px − cx|, dy = |py − cy|; false if dx > hw + r or dy > hh + r; true if dx
   ≤ hw **or** dy ≤ hh; otherwise true iff (dx − hw)² + (dy − hh)² ≤ r².

Detection runs on every machine with its local positions; there is no sync of the
detected flag (client and server may differ transiently).

## 22. Water detector (`WaterDetector`)

Vanilla `waterdetector`: `signal_out`, `water_%`, `high_pressure`.

| Attribute | Default | Saved |
|---|---|---|
| `MaxOutputLength` | 200 | written |
| `Output` / `FalseOutput` | `"1"` / `"0"` | yes (§1.1) |

State: in-water flag (false), switch delay (0), cached percentage text. Always active.

**Update**:

1. If the switch delay > 0: delay −= dt (state unchanged). Else recompute: in water if
   the item counts as in water (item spec), or it is in a hull with water percentage
   (below) > 0 whose water surface is above the bottom of the item's rectangle (surface >
   rect top − rect height). If the state changed, delay := 1 s (so the state can flip at
   most once per second).
2. Send `Output`/`FalseOutput` (unless empty) on `signal_out`.
3. If in a hull: percentage = 0 if the hull's water volume ÷ hull width ≤ 1 (a water
   column of at most 1 px), else clamp(ceil(hull water percentage), 0, 100) (`hull-water.md`);
   send its integer text on `water_%` (text object reused while the number is unchanged).
4. Send `"1"` on `high_pressure` if outside any hull or the hull's lethal pressure > 5,
   else `"0"` (`hull-water.md`).

## 23. Oxygen detector (`OxygenDetector`)

Vanilla `oxygendetector`: `signal_out`, `low_oxygen`. No attributes. Always active.

Update: outside any hull → **nothing is sent**. Else o = hull oxygen percentage truncated
to an integer; send integer text of o on `signal_out`; send `"1"` on `low_oxygen` if o ≤ 35
else `"0"`.

## 24. Smoke detector (`SmokeDetector`)

Vanilla `smokedetector`: `signal_out`; its XML also has `FireSizeThreshold="50"`, which
matches no property and is ignored.

| Attribute | Default | Saved |
|---|---|---|
| `MaxOutputLength` | 200 | written |
| `Output` / `FalseOutput` | `"1"` / `"0"` | yes |

State: check timer (0), fire flag (false). Always active.

Update: timer −= dt; if ≤ 0: fire flag := fire in range (below), timer := 1 s (so the
first update checks). Send `Output`/`FalseOutput` (unless empty).

Fire in range: the item is in a hull and not in water, and some fire source in the hulls
connected to the current hull (including it, search depth 10, not through closed gaps)
has the item's world position within its damage range test using range max(2 × fire
damage range, 500) (`fire.md`).

## 25. Terminals, button terminals, custom interfaces, controllers

### 25.1 Terminal (`Terminal`)

Vanilla `terminal` and `handheldterminal` (`AllowInGameEditing="false"`):
`signal_in`, `signal_out`, `set_text_color`, `clear_text`.

| Attribute | Default | Saved |
|---|---|---|
| `WelcomeMessage` | `""` | yes (text tag or literal; `\n` escapes become newlines) |
| `UseMonospaceFont` | false | yes |
| `WelcomeMessageDisplayed` | false | yes |
| `TextColor` | `50,205,50,255` | yes |
| `LineStartSymbol` | `"> "` | yes |
| `Readonly` | false | yes |
| `AutoHideScrollbar`, `AutoScrollToBottom` | false, true | no (UI) |
| `msg0`…, `color0`…, `welcomemessage0`… | — | history (below) |

History: up to 60 messages (oldest dropped), each text + colour + welcome flag.

- **`signal_in`** or **`set_text`**: empty → ignored. Cut to 200 characters; replace each
  literal two-character sequence backslash-`n` with a newline; append to the history with
  the current text colour (displayed on clients).
- **`set_text_color`**: if the text differs from the last colour text: text colour :=
  colour parse (no errors; failure → white).
- **`clear_text`** with value ≠ `"0"`: clear the history.
- **`signal_out`**: when a player enters text: cut to 200, remember it as the terminal's
  output value, append to the history, send it (fresh, no sender) once. Multiplayer flow:
  S§14 (server sends on accepting; clients send again when the echo arrives).
- On item load: if there is a welcome message and it has not been displayed, add it as a
  welcome entry (not to the history in the sub editor); in a running game session mark
  it displayed (so it does not repeat next round).
- Save: history entries as `msgN` (text), `colorN` (hex colour text), `welcomemessageN`
  (`true` only when set), N from 0; load reads consecutive N until the first missing
  `msgN` (at most 60).

### 25.2 Button terminal (`ButtonTerminal`)

Used by event/outpost content (no vanilla generic item in `signalitems.xml`).

| Attribute | Default | Saved |
|---|---|---|
| `Signals` | empty array | yes (editable) — string array: written joined with `;`, read by splitting on `;` (an empty attribute is an empty array; entries are not trimmed) |
| `ActivatingItems` | `""` | yes |

Prefab children `TerminalButton` with a `style` define the buttons (count B); their
`signal` attribute gives per-button default signals. On item load: missing/empty signals
are filled from the button definitions (or `""`); a saved list of another length is cut or
padded with `""` to B. Activating items: identifiers, else tags, of item prefabs; none
listed → always activated; listed → activated while the single item container holds any
of them (exactly one container required).

- Update (active after load): send `"1"`/`"0"` on `state_out` = activated, every tick.
- Pressing button i: if activated (the check is skipped on a client applying the server's
  echo), send signal i (fresh, sender = presser) on `signal_out{i+1}` (1-based names).
  Multiplayer: S§14.

### 25.3 Custom interface (`CustomInterface`), signal side

Children elements (case-insensitive): `button`, `textbox`, `numberinput` (or legacy
`integerinput`), `tickbox`; others ignored. Per element: `text` (label), `connection`
(output connection name, resolved after item load; may be missing), `propertyname`,
`targetitemcomponent`, `targetonlyparentproperty`, `min`/`max`/`step` (default
`0`/`99`/`1`), `decimalplaces` (0), `maxtextlength` (unlimited), `numbertype`
(`f`/`float` → float, anything else → integer; only with a property name), `keybind`,
`GetValueInterval` (−1 = never), `signal` (default `"1"`; when absent and a property is
named, the element's signal is initialised from the property's current value as text),
`ContinuousSignal` (default **true for tick boxes**, false otherwise), child
`StatusEffect`s. Elements without a label get "Signal out N" (UI only).

| Component attribute | Default | Saved | Notes |
|---|---|---|---|
| `Labels` | `""` | yes | Comma-separated labels, applied in order. |
| `Signals` | `""` | yes | **Semicolon**-separated signals (commas may appear inside signals). Applying a signal that differs from the element's current one writes it to the linked property. |
| `ElementStates` | `""` | yes | Comma-separated booleans for tick-box states (`True`/`False`, case-insensitive .NET bool parse; unparsable entries skipped). |
| `ShowInsufficientPowerWarning` | false | yes | UI |
| `IsEnabled` | true | yes | Disabled interfaces cannot be used. |
| `DisableWhenOperatedByOther` | false | no | Locks the UI while another character operates a controller of the item. |

Active if any element is continuous or has a get-value interval.

- **Button pressed** (by a user, or a keybind): if it has a connection, send its signal
  (step count 0, sender = the user, or the owner of the inventory holding the item;
  source = the item) on that connection object; apply the element's effects as `OnUse`
  (dt 1) with that character.
- **Tick box toggled**: state := new state; its signal := `"True"`/`"False"` (.NET boolean
  text); if not continuous, write the signal to the linked property. (A continuous tick box
  wired to a connection therefore sends `"True"` after a player has toggled it, not its
  configured signal. Derived from the handler, which overwrites the element's signal
  text on every toggle. Install check: every vanilla tick box (`explosives.xml`,
  `OutpostItems.xml`, `tools.xml`, `traitor_items.xml`) is property-linked or
  non-continuous, so vanilla never shows it.)
- **Text changed**: signal := text; write to the property.
- **Number changed**: signal := integer text (int elements, also applies the element's
  effects as `OnUse` dt 1) or the float's default text (float elements); write to the
  property.
- **Update** (also when broken: the broken update calls the normal one): per element: if
  it has a get-value interval, count down and refresh the signal from the property when
  due; then, if the element is continuous **or** its property name is `Voltage`
  (case-insensitive): if its signal is non-empty and it has a connection, send (state ?
  signal : `"0"`) as a fresh signal with source = the item on that connection (buttons,
  text and number inputs have state false, so they would send `"0"`); apply its effects as
  `OnUse` if the state is true else `OnSecondaryUse` (dt 1, without the broken check).
- **Inputs**: `toggle` (≠ `"0"` → flip `IsEnabled`), `set_active` / `set_state` /
  `set_enabled` (`IsEnabled` := ≠ `"0"`).
- Multiplayer: S§14 (server applies a client's element values if the client may interact,
  echoes; button presses are replayed on clients). On a server, one sync of all element
  states is sent 0.1 s after item load.

Vanilla examples: `command.xml` periscope-style panels with `<Button text="Signal out #1"
connection="signal_out1"/>` and a camera selector `signal="-1"` on `prev_camera`;
`explosives.xml` bomb `TickBox … connection="signal_out1" propertyname="IsOn"
ContinuousSignal="false" GetValueInterval="1"`; emergency siren `IntegerInput
propertyname="ManuallySelectedSound" … min="0" max="2"`.

### 25.4 Controller (signal outputs only)

Buttons and switches (`button.xml`: `Controller direction="None"`, some `istoggle="true"`,
one `state="true"`), periscopes and turret controls. The full controller (user
positioning, aiming, focus) is the controller spec.

| Attribute | Default | Saved | Notes |
|---|---|---|---|
| `IsToggle` | false | no (prefab) | |
| `Output` | `"1"` | yes | Setting a non-empty different value activates. |
| `FalseOutput` | `"0"` | yes | Same. |
| `State` | false | no | Toggle state; setting it activates iff the text for the new state is non-empty. |

- "Has connections" = the item has a connection panel (its connection lookup exists),
  whether or not anything is wired. "Out of power": only if the controller's
  `RequirePower` is true (XML attribute, default false, not saved, prefab only; in the install only one
  controller in `Content/Items/Command/command.xml` sets it): the item has **no** powered
  component, or the first powered component in component order (any power-consuming
  component, e.g. the item's `Powered`/`LightComponent`) has voltage < its
  `MinVoltage`. With `RequirePower` false the controller is never out of power.
- **Toggle switches** send, every update while they have connections, are toggles, the
  text for the current state (`Output` if on else `FalseOutput`) is non-empty and they are
  not out of power, on both `signal_out` and `trigger_out` (fresh, no sender). Pressing flips the state
  (server or single player only; clients get it by event), at most once per 0.1 s when
  used by a character.
- **Momentary buttons** (not toggle): picking (pressing) sends `Output` (if non-empty) on
  `signal_out` with sender = the presser; "use" while selected sends `Output` on
  `trigger_out` with sender = the user; selecting a non-toggle controller (e.g. sitting at a
  periscope) also sends `Output` on `signal_out` with sender = the user. All blocked while
  out of power.
- **`position_out`**: the aim angle in degrees as float text (sender = user), sent when
  the controller looks for its focus target (each frame while operated, controller spec)
  and once with no sender when the user leaves (tells turrets nobody operates them).

### 25.5 Repairable `condition_out`

The repairable component (repair spec) sends the item's condition every update; it is
active from creation and its broken update runs the normal update, so it also sends while
the item is broken.

- Value = truncate(condition ÷ (max condition ÷ m) × 100) as integer text, where m is the
  **item** attribute `MaxRepairConditionMultiplier` (on the `Item` element, not the
  component; default 1.0; saved; clamped ≥ 0) and max condition = prefab health × health
  multiplier × campaign condition multiplier × m × (1 + quality condition modifier). So
  it is the percentage of the max condition **without** the repair bonus and can exceed
  100 after a talent-boosted repair (m = 1 + the repairer's mechanical or electrical max
  repair condition stat, set while repairing).
- The text object is cached and recreated only when the integer changes.
- Connection `condition_out` (vanilla junction boxes, fabricators, deconstructors, …).

## 26. Worked examples

dt = 0.016666668 (float). Ticks numbered from the first update after creation.

### 26.1 Oscillator

- **Pulse, 1 Hz**: the phase sum of 60 float steps is just below 1, so the first `"1"`
  is sent on tick 61, then on ticks 121, 181, 241, … (each after subtracting the interval
  the remainder carries the float error).
- **Pulse, 25 Hz** (interval 0.04): sends on ticks 3, 5, 8, 10, … (pattern 0,0,1,0,1,0,0,1,
  0,1 for ticks 1–10).
- **Pulse, 240 Hz**: four `"1"` per tick, every tick.
- **Sawtooth, 1 Hz**: ticks 1–4 send `"0.016666668"`, `"0.033333335"`, `"0.050000004"`,
  `"0.06666667"`.
- **Sine, 1 Hz**: tick 1 sends the double text of sin(0.016666668 × 6.2831855) ≈
  `"0.10452847357554797"` (UNVERIFIED last digits, §1.4); tick 2 ≈ `"0.20791171109411985"`.
- **Triangle, 1 Hz**: ticks 1–4 ≈ `"0.0666666"`, `"0.1333332"`, `"0.20000005"`,
  `"0.26666665"` (float rounding visible; verify against a trace).

### 26.2 Delay chain

Button B → delay X (`Delay` 1.0, D = 60) → delay Y (1.0) → lamp `toggle`. B's single
signal reaches X during tick 0 before X's own update (e.g. B updates earlier in the item
list). Item list order: X before Y.

- Tick 0: X receives (countdown 60). X's update: countdown 59.
- Tick 59: X's update: countdown 0 → emits to Y (inside X's update) → Y creates an entry
  (60); Y's update later this tick: 59.
- Tick 118: Y emits → lamp toggles.

Total 118 ticks = 1.967 s for "2 × 1 s", because each delay that updates **after** its
input arrives in the same tick loses one tick. With list order Y before X, Y receives
after its own update in tick 59 and emits at tick 119. A delay of 0.7 s holds 41 ticks
(0.683 s) or 40.

### 26.3 Memory latch

Memory M (`Value` `""`, writeable). Toggle switch S (on: `"1"`, off: `"0"`) →
`lock_state`; terminal T → `signal_in`; M → lamp `set_state`.

- Switch on: every tick S sends `"1"` → writeable. T sends `"0"` once → M stores `"0"`.
  M sends `"0"` every tick → lamp off.
- Switch off: S sends `"0"` every tick → not writeable. T sends `"1"` → ignored. M keeps
  sending `"0"`.
- Note: the memory's own output starts as `""` every tick before anything is stored; a
  lamp's `set_state` treats `""` as **on** (≠ `"0"`).

### 26.4 AND with time frame

AND gate loaded from a sub with `TimeFrame="0.5"` (raising it from the default 0 set both
timers to max(1.0, 0.1) = 1.0, stale). Input 1 gets `"1"` once at tick 0 and input 2 once
at tick 20, each before the gate's update.

- Tick 0: t₁ = 0 fresh, t₂ = 1.0 stale → n = 1 → sends `"0"`; then both += dt.
- Tick 20: t₁ = float sum of 20 dt ≈ 0.33333 fresh, t₂ = 0 fresh → sends `"1"`.
- Tick 29: t₁ ≈ 0.48333 fresh → `"1"`. Tick 30: t₁ = 0.5000002 (float sum) > 0.5 stale →
  `"0"`. So ticks 20–29 send `"1"` (10 ticks, not 11, because of float accumulation).

## 27. Test plan

Hand-written fixtures: minimal item prefabs with one component and a panel; a test
harness that injects signals into named connections at chosen points of the tick and
records every send (connection, value, step count, sender, source).

1. **Text rules**: every number example of this spec (arithmetic, modulo, pow, function
   table incl. factorial strings, trigonometry with tolerance on last digit, colour HSV).
2. **Gates**: `"0"` ignored, empty counts as true, deactivation with empty false output,
   `set_output` not truncated, sender preference.
3. **Two-input timing** (§1.2, §26.4) including raising/lowering `TimeFrame` at runtime.
4. **Arithmetic** clamps (min > max), divide by |b| < 10⁻⁴ → nothing, NaN/∞ suppressed.
5. **Equals/Greater**: fixed values, one-fresh-input rule, NaN comparisons, Greater sends
   without sender.
6. **Memory** (§26.3) incl. `"true"` on `lock_state`, truncation to `MaxValueLength`.
7. **Delay**: D table (0.7 → 41), merge of constant input, list-order ±1 tick (§26.2),
   capacity drop, reset flags, `set_delay` "any" parse, re-entrant reset during emission.
8. **Oscillator** (§26.1) all types; enum parse of `"7"` and `"sine"`.
9. **RegEx**: capture by name and number, empty capture flag, compile failure keeps the
   old expression, `TIMEOUT` latch until expression change, non-continuous mode.
10. **Selectors**: clamp, wrap, skip-empty search, unclamped saved value.
11. **Relay**: forwarding only when on, broken relay, client ignores toggles.
12. **Sensors**: water switch delay, percentage pixel rule, oxygen truncation and ≤ 35,
    smoke 1 s cadence, motion detector order of tests and step count 1 (with mocked world
    queries).
13. **Terminal/custom interface/button terminal**: history cap 60, `\n` replacement, save
    attribute round trip, custom interface semicolon signals, tick box `"True"` text.
14. **Save round trip** of every saved attribute listed here, editable-always-written rule.
15. **Parity** (install, `#[ignore]`): vanilla signal items placed in a test sub; compare
    per-tick send logs with traces from the original (logging mod) for: oscillator types,
    delay chains in both list orders, regex set, trig set.

## Open questions / UNVERIFIED

- Last digits of transcendental results (§1.4, §8, §26.1). Verify: trace the original on
  Windows and Linux builds; decide whether Abyssal matches one exactly or accepts ±1 ulp.
- .NET regex dialect support in Rust (§16): engine choice is open (needs an ADR).
- Broken pure logic components still forwarding (S§13): settled by reading; confirm in
  game.
- Settled by reading (no longer open): factorial of NaN/∞ (§7), prefab `TimeFrame` > 0
  (§1.2), motion sensor timer stream (§21), continuous tick box text (§25.3).

## Ledger notes (to apply)

- `S/Items/Components/Signal/BooleanOperatorComponent/BooleanOperatorComponent.cs` — studying: gate timing, outputs, deactivation (spec: docs/specs/signal-components.md §2)
- `S/Items/Components/Signal/BooleanOperatorComponent/AndComponent.cs`, `OrComponent.cs`, `XorComponent.cs` — studying: n-of-2 rules (spec: docs/specs/signal-components.md §2)
- `S/Items/Components/Signal/NotComponent.cs` — studying: inversion, continuous output (spec: docs/specs/signal-components.md §3)
- `S/Items/Components/Signal/ArithmeticComponent.cs` — studying: two-input timing, clamp, text (spec: docs/specs/signal-components.md §1.2, §4)
- `S/Items/Components/Signal/AdderComponent.cs`, `SubtractComponent.cs`, `MultiplyComponent.cs`, `DivideComponent.cs` — studying: operations, divide guard (spec: docs/specs/signal-components.md §4)
- `S/Items/Components/Signal/ModuloComponent.cs` — studying (spec: docs/specs/signal-components.md §5)
- `S/Items/Components/Signal/ExponentiationComponent.cs` — studying (spec: docs/specs/signal-components.md §6)
- `S/Items/Components/Signal/FunctionComponent.cs` — studying: round/ceil/floor/factorial/abs/sqrt (spec: docs/specs/signal-components.md §7)
- `S/Items/Components/Signal/TrigonometricFunctionComponent.cs` — studying (spec: docs/specs/signal-components.md §8)
- `S/Items/Components/Signal/EqualsComponent.cs`, `GreaterComponent.cs` — studying (spec: docs/specs/signal-components.md §9, §10)
- `S/Items/Components/Signal/MemoryComponent.cs`, `V/…/MemoryComponent.cs`, `C/…/MemoryComponent.cs` — studying: value, lock, sync (spec: docs/specs/signal-components.md §11; docs/specs/signals.md §14)
- `S/Items/Components/Signal/DelayComponent.cs` — studying: tick queue, merge, capacity (spec: docs/specs/signal-components.md §12)
- `S/Items/Components/Signal/OscillatorComponent.cs` — studying (spec: docs/specs/signal-components.md §13)
- `S/Items/Components/Signal/SignalCheckComponent.cs` — studying (spec: docs/specs/signal-components.md §14)
- `S/Items/Components/Signal/StringComponent.cs`, `ConcatComponent.cs` — studying (spec: docs/specs/signal-components.md §15)
- `S/Items/Components/Signal/RegExFindComponent.cs` — studying: .NET regex dialect needed (spec: docs/specs/signal-components.md §16)
- `S/Items/Components/Signal/ColorComponent.cs` — studying: RGB/HSV text (spec: docs/specs/signal-components.md §17)
- `S/Items/Components/Signal/ConnectionSelectorComponent.cs`, `MultiplexerComponent.cs`, `DemultiplexerComponent.cs`, `V/…/ConnectionSelectorComponent.cs`, `C/…/ConnectionSelectorComponent.cs` — studying (spec: docs/specs/signal-components.md §18)
- `S/Items/Components/Signal/RelayComponent.cs` — studying: signal side (spec: docs/specs/signal-components.md §19; power side docs/specs/power.md §8)
- `S/Items/Components/Signal/LightComponent.cs` — studying: signal inputs only (spec: docs/specs/signal-components.md §20)
- `V/Items/Components/LightComponent.cs` — studying: on/off sync (spec: docs/specs/signal-components.md §20)
- `S/Items/Components/Signal/MotionSensor.cs` — studying (spec: docs/specs/signal-components.md §21)
- `C/Items/Components/Signal/MotionSensor.cs` — todo: drawing only (named in docs/specs/signal-components.md §21)
- `S/Items/Components/Signal/WaterDetector.cs`, `OxygenDetector.cs`, `SmokeDetector.cs` — studying (spec: docs/specs/signal-components.md §22–24)
- `S/Items/Components/Signal/Terminal.cs`, `V/…/Terminal.cs`, `C/…/Terminal.cs` — studying: signal side, history save, sync (spec: docs/specs/signal-components.md §25.1)
- `S/Items/Components/Signal/ButtonTerminal.cs`, `V/…/ButtonTerminal.cs`, `C/…/ButtonTerminal.cs` — studying (spec: docs/specs/signal-components.md §25.2)
- `S/Items/Components/Signal/CustomInterface.cs`, `V/…/CustomInterface.cs`, `C/…/CustomInterface.cs` — studying: signal side (spec: docs/specs/signal-components.md §25.3)
- `S/Items/Components/Machines/Controller.cs` — studying: signal outputs only (spec: docs/specs/signal-components.md §25.4)
- `L/Utils/ToolBoxCore.cs` — studying: HSV→RGB as used by the colour component (spec: docs/specs/signal-components.md §17)

## Implementation status (Abyssal)

Implemented from this spec only in `crates/abyssal-sim/src/sim/signals/` (`logic.rs`
§1–§20, `sensors.rs` §21–§24, `panels.rs` §25, `wifi.rs`) with the item loop in
`sim/items.rs`. Components are built from the prefab element then the saved element
(attributes in file order through the setters, no truncation while loading); updates
run in the unified item loop in component order with dt = 0.016666668. Tests:
`crates/abyssal-sim/tests/signals.rs` and unit tests in `logic.rs` and `text.rs`.

Reproduced worked examples: §26.1 (pulse 1 Hz on ticks 61/121/181/241, 25 Hz pattern,
240 Hz four per tick, sawtooth texts, sine and triangle within 10⁻⁷/10⁻⁶), §26.2 (118
ticks; 119 with Y before X), §26.3 (memory latch, empty value counts as on), §26.4
(ticks 20–29 send `"1"`), the §7 function table (factorial strings), the §12 D table,
the §17 HSV examples, §4 `"0.1" + "0.2"` → `"0.3"`.

- §1 shared rules, §2 gates, §3 NOT, §4 arithmetic, §5 modulo, §6 pow, §7 function,
  §8 trigonometry (degree conversion in double), §9 equals, §10 greater, §11 memory,
  §12 delay (merge rule, capacity, both reset flags, `set_delay` "any" parse,
  re-entrant emission loop: the state is released for every emission), §13
  oscillator (enum parse of names/numbers/comma lists), §14 signal check, §15
  concatenation, §17 colour, §18 multiplexer/demultiplexer (count after load,
  unclamped load value, wrap, skip-empty search), §19 relay signal side (in the power
  net; a broken relay ignores signals), §20 light inputs (on/off is the powered
  component's active flag; colour kept in the light's signal slot), §22 water and
  §23 oxygen detectors (hull at load), §24 smoke detector (fires of the item's hull
  and hulls reached through open gaps, search depth 10), §21 motion sensor
  (`Target` enum parse ignoring case with numbers and lists, `TargetCharacters`
  split on `,` and trimmed, per-shape maximum extents, the integer-rectangle
  circle test, the per-axis character window, own motion, the item's place at the
  check, readable `MotionDetected`, also in items without connections (flak bolts, active only in flight), level walls and other submarines for sensors on the outside, `OnUse` while
  something is detected (all 2026-12-22)), §25.1 terminal (history, colour, clear, welcome message,
  `msgN` load, player input), §25.2 button terminal (`Signals` split on `;`, untrimmed, empty → none;
  without activating items),
  §25.3 custom interface (elements, `Labels`/`Signals`/`ElementStates`, continuous
  sends, enable inputs, button presses), §25.4 controller (toggle switches send
  every update; presses; "has connections" = has a connection panel;
  `RequirePower` with the first powered component's voltage), §25.5
  `Repairable`'s `condition_out` (item `MaxRepairConditionMultiplier` read from the
  item element and part of the max condition; text cached per integer).
- §16 regular expressions: **only literal expressions** (no `\ ^ $ . | ? * + ( ) [ ]
  { }`), which match identically in every dialect; capture mode then knows only group
  `"0"`. Any other expression counts as one that does not compile (the previous one
  stays; nothing compiled → no output) and logs a warning once. A .NET-compatible
  engine needs an ADR (dependency or own engine; OPEN). No timing rule (literal
  matches are fast).

Status effects of buttons and tick boxes of custom interfaces (§25.3, 2026-12-22):
`signals/interface_effects.rs`, also for carried devices without connections; the install test
`the_sonar_beacon_can_be_switched_on`. Motion sensors ignore characters in their first second.

Not implemented: `OnActive` effects of the components, property-linked custom interface elements and
`GetValueInterval`, button terminal activating
items (a listed item never activates), controller focus/`position_out`, health,
campaign and quality condition multipliers (1), terminal and
memory/selector/light network sync, saving.

Assumptions:

1. Asin/Acos outside −1…1 forward the float text of the parsed value.
2. Regex "empty allowed" means capture mode with `OutputEmptyCaptureGroup` and a found
   group.
3. Water detector: outside any hull counts as in water. Every detector reads the room and
   place it is in now (2026-12-22, `tests/submarine_parity.rs`).
4. Smoke detector "not in water": the item's centre is above its hull's surface; the
   range test is the fire's range box widened by max(2 × damage range, 500) with the
   fire hull's top.
5. Motion sensor: a character is human when its species is `human`.
6. The light colour starts from the loaded light state; `set_color` parses with the
   XML colour rules (no `gui.` slots).

§20 (2026-12-20): `IgnoreContinuousToggle` is read from the saved element over the prefab's
(it was always off); nested light components (turret searchlights) get their signal slot and
powered device like top-level ones, since the component list includes them
(`submarine-format.md` §3.3.2).

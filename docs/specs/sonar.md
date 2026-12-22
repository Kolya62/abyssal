# Sonar and sonar transducers — simulation side (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the **sonar** item
component (nav terminals, sonar monitors, handheld sonar beacons and scanners) and the
**sonar transducer** component as far as they affect the simulation: mode, power draw,
the ping cycle and its effect on AI targets (what monsters hear), item use on each ping,
transducer links and their timeout, the controlled-sub coupling with steering, the
beacon-station check, the AI report, the network messages and saved state. Everything
drawn on the sonar screen (blips, ping circles, level walls, markers, mineral scanner,
passive "pings" of sound sources, disruption by explosions, long-range blips, docking
view) is client-side display and listed as **hooks** with the values it reads. Handheld
sonars (power from a battery, the equipped interface, display centre and content): §13.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§11 says how).

Related: `power.md` (§2.2 powered fields, §4.2 voltage, §5.1–5.3 consumers),
`signals.md` (§2 signal strength, §5 sending, §11.4 wireless strength, §13 broken
items), `engine-steering.md` (§7.2 controlled sub, §10 transducer centre, §14 HUD clicks
scaled by the sonar range and zoom), `level-resources.md` (§11 mineral scanner hook),
`game-loop.md` (§3.3 item update), AI target rules (AI spec, hook).

Path abbreviations as in `reactor.md`.

## Sources

- `S/Items/Components/Machines/Sonar.cs` (modes, range, flags, update, ping list, AI
  targets, power draw, use, AI report, transducer input, server event read/write)
- `S/Items/Components/Machines/SonarTransducer.cs` (update, data signal, power draw)
- `C/Items/Components/Machines/Sonar.cs` (HUD controls and the state they change,
  client event read/write, display — hooks only)
- `S/Items/Item.cs` (`Use`, `UseItemComponent`), `S/Items/Components/ItemComponent.cs`
  (default `Use`, `AutoActivateOnUse`, `CharacterUsable`)
- `S/Characters/AI/AITarget.cs` (sound range clamp, sector — hook)
- `S/Map/Levels/Level.cs` (beacon station: active sonar at spawn, beacon-active check)
- `S/Map/Explosion.cs` (client: explosions registered on every sonar — display hook)
- `S/Items/Components/Machines/Steering.cs` (controlled sub from transducers, transducer
  centre)
- `L/Utils/MathUtils.cs` (`InverseLerp`, `WrapAngleTwoPi`, `VectorToAngle`)
- Install data: `Content/Items/Command/command.xml` (`navterminal`, `shuttlenavterminal`,
  `sonarmonitor`, `sonarmonitor_transducer`, `sonartransducer`), `Content/Items/Tools/tools.xml`
  (handheld sonar items), `Content/Upgrades/UpgradeModules.xml` (mineral scanner upgrade)

## 1. Units and time

Ranges in display units (px; 100 px = 1 m). Ping state is a fraction 0…1 of the range.
dt = item step 1/60 s. All logic runs on server and clients alike; clients get mode,
zoom, direction and scanner flag from events (§8). AI target effects (monster hearing)
matter on the authority.

## 2. Sonar: attributes and state

| Name | Type | Default | Saved | Meaning |
|---|---|---|---|---|
| `Range` | float | 10000 | no (prefab) | Clamped 0…100 000. On set, if the item already has an AI target whose max sound range ≤ 0, that max := range (§2.1). |
| `DetectSubmarineWalls` | bool | false | no | Display; also excludes outside characters from the AI report when the sonar itself is inside a hull (§6). |
| `UseTransducers` | bool | false | written and read back (editable, §8) | Needs connected transducers to ping (§4). |
| `CenterOnTransducers` | bool | false | written and read back (editable, §8) | Display centre / steering position output (`engine-steering.md` §10). |
| `HasMineralScanner` | bool | false | written and read back (editable, §8; upgrade module sets it) | Display hook. |
| `UseMineralScanner` | bool | true | yes (instance values) | Display hook; synced. |
| powered fields | | | | `power.md` §2.2: vanilla terminals and monitor 100 kW, default min voltage 0.5; handheld 10 or 0. |

### 2.1 Range and the AI target (settled from the source)

An item builds its AI target and its components in the order of its XML child
elements, and a component applies its prefab attributes while it is built. So the
`Range` rule fires at construction only if the `<aitarget>` element comes **before**
the sonar element and gives max sound range ≤ 0 (max defaults to the sound range,
which defaults to 0). Vanilla: terminals/monitor have sound range 8000 (rule does not
fire); `handheldsonar` (aitarget first, no sound range) → max 6000. Later writes of
`Range` (status effects, a saved attribute — `Range` is neither saveable nor editable,
so saves never contain it) apply the same rule.

Runtime (not saved): **mode** (active / passive; initial passive), zoom (1…4, initial
1), directional ping flag (false), ping direction (unit vector, initial (1, 0)), list of
**active pings** (capacity 8; each: state, directional flag, direction, previous
radius), active ping count, **current ping index** (−1 = none), "AI ping check
pending", connected transducers (transducer, signal strength, disconnect timer). The
sonar is active from construction and registers itself in a global sonar list (removed
on removal; order = creation order; used by client explosion display only).

Vanilla data: `navterminal` / `shuttlenavterminal` / `sonarmonitor`: range 10000
(default), AI target sound range 8000 (so max sound range 8000). `sonarmonitor_transducer`
(variant of the monitor): `UseTransducers` and `CenterOnTransducers` true. Handheld
items (`tools.xml`), both range 6000, detect sub walls, not character usable:
`handheldsonar` draws 10 kW and has an OnUse effect taking 1 condition from a contained
`mobilebattery` per ping; its AI target element gives no sound range, so its max sound
range becomes 6000 by the `Range` rule; `ruinscanner` draws 0 (its battery effects are
commented out in data) and has AI target sound range 10000. Upgrade "mineral scanner" sets `HasMineralScanner` on terminals/monitors.

## 3. Power draw

For `power_in` only, while active: active mode → power consumption; passive mode → power
consumption × **0.1**. Other connections or inactive → 0. No repair-threshold
adjustment (the sonar's own draw rule replaces the generic one). A nav terminal therefore draws 10 (steering) + 10
(passive sonar) or 10 + 100 (active) kW.

**Has power** := voltage ≥ min voltage (`power.md` §5.2).

## 4. Sonar update (item not broken)

1. OnActive effects with the powered rule (`power.md` §5.2).
2. If `UseTransducers`: each connected transducer's disconnect timer −= dt; drop those
   at ≤ 0 (order of the rest kept).
3. Every active ping: state += 0.5 × dt (a ping takes 2 s to reach the full range).
4. **Active mode**:
   - If has power and (not using transducers or at least one transducer connected):
     a. If a current ping exists and its state > 1: AI ping check pending := true;
        current ping := none.
     b. If there is no current ping and fewer than 8 active pings: start a new ping at
        index = active count (count += 1): reuse the slot's record if present; directional
        flag and direction := the sonar's current ones; state := 0; previous radius := 0.
        Then for every AI target of the sonar (§4.1): sector := 30° if directional else
        360°; sector direction := (direction.x, −direction.y): the original keeps the
        ping's direction as it is on the display (y down), the AI target's sector in
        world axes (y up). So a ping sent upwards is heard above. Abyssal keeps both with
        y up. Then **use the item** (§4.2).
   - Else (no power or no transducers): AI ping check pending := false.
   In passive mode nothing new starts; existing pings keep expanding and expire.
5. For every active ping (index i, walking with in-place removal):
   - for every AI target of the sonar: x := inverse_lerp(min sound range, max sound
     range, range × state ÷ zoom); sound range := max(sound range, lerp(min, max, x))
     (the AI target's setter clamps to its min/max).
   - if its state > 1: remove it by swapping with the last active slot (count −= 1); if
     the current ping index pointed at that last slot, it now points at i; do not
     advance i. Else advance i.

So in continuous active mode with power, a new ping starts in the **same** tick the
previous one passes state 1 (step 4a detaches it, 4b starts the new one in the next
free slot, step 5 then removes the expired one by swapping, and the current index
follows the moved ping). A ping's state is 0 in its start tick and reaches k ÷ 120 after
k further ticks; in 32-bit floats (increment 0.5 × 1/60) the state is 0.9999994 after
120 ticks and first exceeds 1 on tick **121**, so the period is 121 ticks (≈ 2.017 s). Zoom shortens the heard range
(÷ zoom) — derived: zooming in makes the sonar quieter to monsters.

### 4.1 AI targets of a sonar

Without transducers: the item's own AI target (if any). With transducers: the AI target
of every connected transducer item (in connection order), not the sonar item's.

### 4.2 Item use on a ping

The item's generic **use** without a character (`S/Items/Item.cs`): skipped if the item
is broken (unless it allows use when broken); for every component with "auto activate
on use" (default true) and its required contained items present: call its use; the
sonar's use succeeds iff a current ping exists (and, with a character, only if the
sonar is character-usable). Components whose use succeeds play their OnUse sounds
(client) and apply their **OnUse** status effects. Vanilla effects of a ping: ping
sounds (terminal: two OnUse sounds and two far sounds in an OnUse effect); handheld
sonar: −1 condition of a contained `mobilebattery`. Note: default component use with no
character succeeds for every other component too (generic rule), so other components
of the same item with OnUse effects fire on every ping (derived; vanilla terminals have
none that matter).

## 5. Transducers

### 5.1 Sonar transducer component

- Active from construction. Update: OnActive effects (powered rule); if has power:
  send timer += dt; once it **exceeds** 0.5 s: send `0101101101101011010` on
  `data_out` and set the timer to 0.5 (not 0). Derived consequence: after the first
  0.5 s of power the transducer sends **every tick** while powered (timer stays at 0.5,
  + dt > 0.5). Losing power freezes the timer (it is not reset).
- Power draw on `power_in` while active: power consumption × (1 if its **connected
  sonar** is in active mode, else 0.1). The connected sonar is the last sonar that
  received a signal from it (never cleared; a transducer that was never linked draws
  the passive 10 %). The every-tick sending follows from the timer arithmetic in the
  source and is settled.
- Vanilla `sonartransducer`: 100 kW, min voltage 0.5, AI target sound range 8000.

### 5.2 Sonar input `transducer_in`

Generic inputs first. Then, if the signal's **source item** has a transducer component
(otherwise ignored, whatever the value): that transducer's connected sonar := this
sonar; if the transducer is already in the list: signal strength := the signal's
strength, disconnect timer := 1; else append it with that strength and timer 1. The
value is not inspected. Strength < 1 comes from wireless links (`signals.md` §11.4); it
only drives display noise (hook).

A transducer therefore counts as connected for 1 s after its last signal; with the
every-tick sending of §5.1 it stays connected while powered and wired, and drops 1 s
after power or the wire is lost.

### 5.3 Coupling with steering

The nav terminal's steering takes its **controlled sub** from the first connected
transducer's sub when the sonar uses transducers (`engine-steering.md` §7.2), and
optionally centres its position outputs on the mean transducer position (§10 there).
The HUD's maintain-position clicks are scaled by the sonar's range, zoom and display
radius (client).

## 6. AI report (hook, AI spec)

When a bot operates the sonar (directly or through steering): nothing in passive mode or
without a pending check. Otherwise, characters that are alive, not removed, enabled,
outside hulls, not hidden from sonar (character params), not excluded by the
sub-walls rule (`DetectSubmarineWalls` and the sonar item in a hull) and within the
range (distance² ≤ range²) are grouped by clock direction (angle from "up", clockwise,
rounded to 1…12 o'clock) relative to the sonar item; each group yields one voice line
(single / multiple / large if the single target's mass > 100) with a 60 s per-target
cooldown, and the other members' lines are disabled. Returns "completed" after a
report. The pending flag is **not** cleared by the report (only by losing power or
transducers in active mode, §4 step 4); repeated reports within a ping are limited only
by the 60 s per-target voice cooldown (settled from the source).

## 7. Beacon stations (hook, mission spec)

When a beacon station is generated, its sonar is set to active mode (and a server event
created). The beacon is "active" iff every beacon transducer has power and is wired to
the beacon sonar's item, and the sonar has power and is in active mode.

## 8. Network and saves

| Direction | Fields | Rules |
|---|---|---|
| client → server | active (bit); if active: zoom as ranged 8-bit over 1…4, directional (bit), if directional: angle as ranged 8-bit over 0…1 of a full turn (angle = wrap to 0…2π of atan2(direction.y, direction.x)), mineral scanner (bit) | Server reads all fields, then requires access; mode := active/passive; if active: zoom := lerp(1, 4, value read as 0…1), directional flag, direction := (cos, sin) of lerp(0, 2π, value), mineral scanner flag. Then echoes a server event (also when access is denied). |
| server → client | same layout | Client: delayed correction if within its correction time after a local change; else applies like the server. |

The 8-bit "ranged over 1…4" written value and the "0…1" read value are the same bits
(normalised); reproduce the encoding, not the call shapes. In passive mode only the mode
bit is sent; zoom/direction keep their previous values on the receiver.

Client HUD state changes (send a client event at most every 0.1 s, marked unsent):
active/passive switch, zoom slider (also mouse wheel over the view), directional-ping
switch and drag on the ring, mineral scanner switch; docking mode raises zoom in
steps (hook).

Saved: `UseMineralScanner` (saveable; written only when false, its default being true)
and the editable `UseTransducers`, `CenterOnTransducers`, `HasMineralScanner` (written
always, read back on load), plus the generic component and powered fields. `Range` and
`DetectSubmarineWalls` are not written. Mode, zoom, direction and pings are **not**
saved: a loaded sonar starts passive (beacon
stations are set active by generation, §7).

## 9. Display hooks (client; values read)

For the renderer/UI spec (`machine-interfaces.md` §7): display radius = half view width
× 0.8 (the client hard-codes the border as 0.2; the XML `displaybordersize` is not used); display scale = display radius ÷ range × zoom; active ping circles
at radius display radius × state ÷ zoom; level walls, subs, characters revealed by the
expanding ping and by passive "pings" every second from AI targets with sound range > 0
(distance² ≤ 2 × (sound range × on-sonar multiplier)² from the centre, gated by
`Rand.Int(blip count) < 500` — client random, unsynced); long-range blips every so often
for characters with a distant-sonar range; disruption from level objects and explosions;
mineral clusters when the scanner is on in active mode; docking view centred between
the active ports. None of these change simulation state.

The own sub's outline and the other subs' line blips use the sub body's outline polygon:
the convex hull of the sub's wall corners only, not its hulls (`machine-interfaces.md`
§7.4.1).

Level and session content (level walls, currents, spores, disruptions, long-range and
explosion blips, other subs in a level, mineral scanner, level and mission markers, depth
and ice-spire warnings): `sonar-level-content.md`. The point blips of sonar-visible items (prefab `sonarsize` > 0) and of
characters outside hulls use the exact fade, scale and offset rules of
`machine-interfaces.md` §7.6.

## 10. Constants

| Constant | Value |
|---|---|
| default range | 10 000 px |
| range clamp | 0…100 000 |
| passive power factor | 0.1 |
| ping speed | 0.5 /s (state 0→1 in 2 s) |
| max simultaneous pings | 8 |
| directional sector | 30° (360° otherwise) |
| zoom range | 1…4 |
| transducer send interval | 0.5 s (then every tick, §5.1) |
| transducer data value | `0101101101101011010` |
| transducer disconnect time | 1 s |
| client event interval | 0.1 s |
| AI large target mass | > 100 |
| AI report line cooldown | 60 s |

## 11. Test plan

Unit tests (hand-written fixtures):
1. Power draw: passive 10 %, active 100 %, inactive 0, transducer factor by connected
   sonar mode, never-linked transducer passive.
2. Ping cycle: active + power → ping at tick 1; next ping in the same tick the
   previous state exceeds 1 (two pings briefly coexist inside that tick);
   count never exceeds 8; swap-removal and current-index fix-up; passive mode lets pings
   expire; no power clears the AI pending flag.
3. AI target sound range per tick for a ping with range 10000, zoom 1 and 2, target
   min 0 / max 8000 (expect max(sr, min(8000, 10000 × state ÷ zoom))).
4. Directional sector set on ping start: 30°; a ping upwards is heard above, not below.
5. Item use on ping: OnUse effects fire once per ping; broken item → no use.
6. Transducer: first send after > 0.5 s, then every tick; frozen timer without power;
   sonar list insertion, strength update, 1 s timeout removal.
7. `transducer_in` from a non-transducer source ignored.
8. Network encodings (mode only in passive; 8-bit zoom and angle) and the access rule.
9. Save: `UseMineralScanner` (only when false) and the three editable flags round-trip;
   `Range` is never written; mode resets to passive.

Parity (install, `#[ignore]`):
- In the original, a monster-free test level: record the nav terminal item's AI target
  sound range per tick while pinging (debug console AI target display / trace) and
  compare.
- Transducer sub (`sonarmonitor_transducer`): cut the transducer wire and confirm the
  1 s timeout and the steering controlled-sub change.

## 12. UNVERIFIED (needs the running game) and decisions

Everything the reference source, the install data and the .NET runtime source can
answer is settled above (AI target order §2.1, transducer timing §5.1, ping period §4,
AI report §6). Remaining check:

- **Monster hearing**: the AI-target sound range rules feed the creature AI (other
  spec). Check: in the original, an active nav terminal sonar on a test level; log the
  terminal item's AI target sound range every tick over two pings (debug probe mod) and
  compare with §4 step 5 (expected: rises with 10000 × state, reaching the 8000 cap on tick 97 at zoom 1, then
  fading per the AI target fade-out).

**Decisions for the user**: none.

## 13. Handheld sonars

Derived from `S/Items/Components/Machines/Sonar.cs`, `C/Items/Components/Machines/Sonar.cs`,
`S/Items/Components/ItemContainer.cs`, `C/Characters/CharacterHUD.cs` and
`Content/Items/Tools/tools.xml`.

### 13.1 Data (`handheldsonar`)

Components in order: `<AiTarget sight="500" staticsight="true">` (before the sonar, so the
max sound range becomes 6000 by the §2.1 rule); `<Holdable slots="Any,RightHand,LeftHand"
holdangle="30" handle1="-25,0">` (no `aimpos`: never aims, hanging pose, `holdable.md`
§5.2); `<Sonar range="6000" powerconsumption="10" drawhudwhenequipped="true"
detectsubmarinewalls="true" characterusable="false" hasmineralscanner="true"
allowuioverlap="true" displaybordersize="-0.1">` (the border attribute is not read, §9)
with an `OnUse` effect `targettype="Contained" Condition="-1.0" disabledeltatime="true"`
requiring a contained `mobilebattery`, an `OnUse` sound `SonarPing.ogg` (range 1000,
frequency × 1.5), a `<GuiFrame relativesize="0.4,0.4" anchor="CenterLeft"
relativeoffset="0.006,-0.01">` (no style), the display sprites and icons, a child LED
light and an `OnBroken` effect that removes the item (item `health="10"`,
`damagedbymonsters`); `<ItemContainer capacity="1" hideitems="true">` whose
`Containable items="mobilebattery"` has `OnContaining` `Voltage="1.0" setvalue="true"` on
the sonar item. Component order in the item: holdable, LED light (child, comes before its
parent), sonar, item container.

`ruinscanner` (vanilla): an attachable holdable with a `Sonar` (no power use, sound range
10000) and a `Scanner` (no spec yet); its sonar part follows this section.

### 13.2 Power and activity

- No power connections: the voltage is the stored voltage (`power.md` §4.2). The
  battery's effect sets it to 1 in the container's update while the battery's condition is
  > 0 (`Containable` default `excludebroken`); the power phase decays it by dt before the
  item update, so the sonar's update sees 1 − 1/60 = 0.98333 → has power (≥ 0.5). Without
  a charged battery the voltage reaches 0 within 1 s and pings stop (§4 step 4, "no power").
- The sonar is **active from construction, wherever the item is**: equipped, in the
  hotbar, in a bag, in a cabinet or on the floor. Its mode is runtime state (initially
  passive, not saved, §8) and changes only through the interface. So a handheld sonar left
  in **active** mode keeps pinging, keeps using its battery and keeps making monsters hear
  it after it is put away, as long as the battery effect runs (the container stays active
  while it holds the battery). (Derived; UNVERIFIED §13.7.)
- The passive 10 % draw (§3) has no effect: there is no grid.

### 13.3 Pings and battery

Active mode with power: one ping every 121 ticks (§4). Each ping uses the item without a
character (§4.2): the sonar's use succeeds, so the `OnUse` effect takes **1** condition from
the contained battery (no dt) and the client plays `SonarPing.ogg` at frequency × 1.5
(range 1000, `world-audio.md` §6). A full `batterycell` (100) lasts 100 pings = 12 100
ticks ≈ 202 s of active mode. The item's AI target gets the ping's sector (30° when
directional) and the sound range rule of §4 step 5 (cap 6000 ÷ zoom). The character's
`Use` key does nothing (`characterusable="false"`; the holdable's use needs `Aim` and
character-usable).

### 13.4 The interface while equipped

- Shown only while the item is in a hand slot (its only non-`Any` slots) through the
  equipped-item path (`character-hud.md` §13.8): HUD update each tick, frame in the GUI
  update list, gated by stun, incapacitation, hide-HUD and the campaign interface. The
  sonar is not selectable (`canbeselected` default false), so it never opens by
  interacting.
- Layout: the standalone layout (no steering): control box and view as MI §8.2 inside the
  0.4 × 0.4 frame; at 1920×1080 frame (11, 313, 768, 432), view ≈ (377, 443, 302, 302),
  display radius R ≈ 120.8 (derived, `character-hud.md` §13.8). Controls MI §7.2 (mode
  switch, zoom slider and wheel, directional ping ring, mineral scanner switch — present
  because `hasmineralscanner` is true). Multiplayer: client events as §8.
- Input: the frame takes the mouse when the cursor is over it; otherwise the character
  acts normally (`character-hud.md` §13.8 input rules). Escape and clicks outside do not
  close it.

### 13.5 Display centre and content

- **Centre** T = the item's world position (the item has a body, so never the sub's
  position: MI §7.1) plus the display offset, which eases to 0 (no steering). For a held
  item that is the body's current (tick) position.
- Signal strength 1 (no transducers).
- **Own sub outline and docking ports are never drawn** (they require not detecting sub
  walls, MI §7.4 step 6).
- **Inside a hull** (the item's current hull exists): every ping shows only the four
  edges of that hull (the room), then stops: no level, no other subs, no item or creature
  blips (MI §7.6, `sonar-level-content.md` §4.1 step 1).
- **Outside hulls** (a diver in open water): every loaded sub's outline as line blips,
  the own sub included (sub-wall detection drops the "connected subs are skipped" rule;
  the ±500 px jitter applies only to the item's own sub, and a held item outside has no
  sub); actual walls of a sub whose borders contain the ping source; the level (top,
  bottom, walls, `sonar-level-content.md` §4); sonar-visible items and characters outside
  hulls (MI §7.6); passive pings from AI targets; mineral clusters in active mode with the
  scanner switch on; markers (MI §7.8).

### 13.6 LED

The child light (`light-component.md` §15.8): green pulse 0.5 Hz while the sonar is in
active mode and the item's body is enabled (held, or lying loose); off in the inventory.

### 13.7 Tests and checks

Unit (fixture handheld sonar with a fixture battery): has power with a charged battery,
not within 1 s after it empties; ping period 121 ticks and −1 battery condition per ping
(no dt); the sonar keeps pinging after the item moves to an `Any` slot; display centre =
item position for a body item inside a sub; ping inside a hull yields only that hull's
four edges; no own-sub outline.

Screenshot checks in the original:
- S-HS1: hold the handheld sonar inside the sub at 1920×1080: frame and view rectangles
  of §13.4; the room rectangle after a ping in active mode.
- S-HS2: outside the sub in active mode: the own sub's outline appears as ping blips.
- S-HS3: switch to active, put the sonar in the hotbar, wait a minute, take it back: did
  the battery drop by ≈ 30 and did monsters react? (UNVERIFIED §13.2.)

## Ledger notes (to apply)

For `ledger/items.toml` (status `studying`, `source = "reference"`):

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/Sonar.cs` —
  "Sonar simulation: passive 10 % / active power, ping cycle (0.5/s, max 8,
  swap-removal), item use per ping, AI target sound range from range·state/zoom and
  sector 30°/360°, transducer list with 1 s timeout, AI report grouping, event
  read/write, only UseMineralScanner saved. (spec: docs/specs/sonar.md)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/SonarTransducer.cs` —
  "Transducer: data_out after 0.5 s then every tick while powered, draw ×1/×0.1 by
  connected sonar mode. (spec: docs/specs/sonar.md §5)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Sonar.cs`
  (append) — "HUD state changes and client event read/write; display values as hooks.
  (spec: docs/specs/sonar.md §8–§9)"
- For `ledger/map.toml`, `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Level.cs`
  (append) — "Beacon sonar set active at generation; beacon-active check (sonar powered
  and active, every beacon transducer powered and wired). (spec: docs/specs/sonar.md §7)"

## Implementation status (Abyssal)

Implemented from this spec only in `crates/abyssal-sim/src/sim/machines/sonar.rs`
(`SonarState`, `TransducerState`) and `machines/devices.rs` (updates, `transducer_in`,
draw sync, `SonarPing` hook, API `Simulation::sonar` / `sonar_mut`). Draw factors are
copied into `MachineDraw::ratio` before each solve (`power.md` §5.1 rule in
`sim/power/device.rs`: power consumption × ratio, no repair adjustment); sonars and
transducers are active from construction. Tests: unit tests in `sonar.rs` (ping period
121 ticks with the swap and current-index fix-up, at most 8 pings, heard range, passive
expiry, no-power flag reset, directional sector, transducer link/strength/1 s timeout,
transducer send timing, saved flags and the prefab-only `Range` clamp) and
`tests/reactor_engine_sonar.rs` (a wired transducer: first `data_out` on tick 30, the
sonar pings from tick 31 every 121 ticks, steering's controlled sub from the
transducer).

Done: §2 attributes (prefab-only `Range`/`DetectSubmarineWalls`; saved `UseTransducers`,
`CenterOnTransducers`, `HasMineralScanner`, `UseMineralScanner`; mode passive at load);
§3; §4 steps 2–5; §5.1–5.3. The AI target side of §4.1/§4 step 5 is a hook value:
`SonarState::heard_range` = the largest range × state ÷ zoom of the tick's pings (what
the AI targets are raised to, clamped by their own min/max); AI target state, its fade
and the `Range` rule of §2.1 belong to the AI target spec (the prefab loader does not
keep `aitarget` yet). §4.2 item use is the `SonarPing` hook event (OnUse effects,
sounds, handheld battery drain).

§4.2 (2026-12-20): every ping runs the OnUse status effects of all the item's components
(test `a_ping_runs_on_use_effects`); the client plays the OnUse item sounds from the
`SonarPing` event and the effects' sounds from their presentation hooks. §9 display:
`machine-interfaces.md` §7 (implementation status there).

Not implemented: §6 AI report, §7 beacon stations, §8 network and saving.

§13 (2026-12-21): the handheld sonar's interface shows while it is equipped
(`character-hud.md` §13.8, `view/machines.rs`); a sonar item with a body centres the display
on the item (MI §7.1); inside a hull each ping shows that hull's four edges and nothing else; outside hulls each ping
shows the submarines, the level around the item and the contacts. No steady outline
(2026-12-22). Pings use the
item and drain the battery through the existing `SonarPing` path; the LED follows
`light-component.md` §15.8.

Spec questions: §12 says the AI target reaches the 8000 cap "on tick 97"; in single
precision 96 increments of 1/120 sum to just under 0.8, so 10 000 × state first
reaches 8000 on the 97th increment after the start tick (tick 98 counting the start
tick as 1). The transducer's first send is on tick 30 (30 × 1/60 > 0.5 in single
precision).

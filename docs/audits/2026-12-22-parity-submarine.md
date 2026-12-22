# Parity audit, second pass: submarine systems, weapons, movement (2026-12-22)

Read-only comparison of our code with the reference source (1.15.40.0) and the vanilla data, continuing
`2026-12-22-parity.md`. Nothing was built, run or changed, so **none of this has been seen in the running games**; what the
player notices is derived from the code.

- **Confirmed: yes** = the rule was read in the reference, and the matching place in our code was read or its absence was
  searched for. **Partly** = one side or the visible effect is open; the entry says what.
- Size: small = one place; medium = one subsystem; large = a new system. "Spec right" / "spec wrong" = what our own spec says.
- Paths as in the first report: `S/` = `BarotraumaShared/SharedSource/`, `C/` = `BarotraumaClient/ClientSource/`; `sim/` =
  `crates/abyssal-sim/src/sim/`, `view/` = `crates/abyssal/src/view/`, `ui/` = `crates/abyssal-ui/src/`, `content/` =
  `crates/abyssal-content/src/`, `world/` = `crates/abyssal-world/src/`. Extra abbreviations stand at the top of a section.
- The working tree was being edited meanwhile, so line numbers may have moved by a few lines.
- Left out: entries of the first report, HANDOFF 0-f, 0-h, 0-j, 0-k and 0-m, and work in progress. Entries found twice were
  merged, so a few numbers are missing (P5, X17, N1, N28, M4, M13, EC2, EC4).
- How it was done: six separate readers took the systems, and the main entries were checked again in both sources. Rechecked that way: W1, D1,
  X1–X5, X7, X9, R1, R5, W4, W5, M1, M3, N2–N6, P1–P4, P9, SN2–SN5, SU1 and EC1. Sections 2–4 were read directly while the
  report was put together. The other entries rest on one reader who read both sources.

## 1. The 20 differences a player would notice first

| # | Difference | Entry |
|---|---|---|
| 1 | A hull breach is only a hole: no blast, cuts, stun, shake, bang or shrapnel. All values are computed and then thrown away | W1, W2 |
| 2 | Flak bolts, depth charges and explosives inside railgun shells go off at the loader or tube, in the player's own submarine | X1 |
| 3 | Bots have no path between docked submarines: the crew cannot follow into an outpost or drone and back | D1 |
| 4 | A door broken in play still looks whole and shut and blocks light and sight, while water and people pass; the weld seam is never drawn | R1, R2 |
| 5 | One melee swing hurts the same target once per limb it touches instead of once | X2 |
| 6 | Magazines lose double per shot: about 11 instead of 21 SMG shots | X3 |
| 7 | Leaping monsters (crawlers, husk crawlers, others) hardly leap: 1/60 of the push | M1 |
| 8 | Swimming bots and all monsters do not steer round rock and hulls; they push against them and stay there | N3, N17 |
| 9 | Sonar pings show nothing where outposts, wrecks and other submarines are | SN1, SN3 |
| 10 | An overheating reactor gives no alarm, smoke or blinking | P1 |
| 11 | Flak has no proximity fuse, and its shrapnel always flies to the right | X5, X4 |
| 12 | Outpost cabinets are not filled at round start: little to find or steal | SU1 |
| 13 | The player cannot swim up through an open hatch out of a flooded room | M3 |
| 14 | A crew member washed outside drifts and never looks for a way back in | N2, N8, N9 |
| 15 | Gunners and seated crew are thrown out of position, stunned and hurt when the submarine is hit | W4 |
| 16 | Followers stop behind walls and floors without seeing the leader, and stand on top of each other | N6, N7 |
| 17 | Fabricators, deconstructors and the research station are silent while working | P2 |
| 18 | Bullets, spears, shells and monster hits knock the victim back much less | X9 |
| 19 | Harpoons do not slow the target, and spears that stick cannot be picked up again | X10, X6 |
| 20 | Detectors the player mounts keep reporting the room in which they were created | O1 |

Close behind: monsters flip between targets (N5) and ignore everybody inside outposts (N4); supercapacitors take no damage at full
recharge (P3); engines never light up and give no stress warning (P4); water flow and hard landings do not shake the camera (G1);
no steam from dying fires (F1); aiming in water does not turn the body (M5); a drone's sonar terminal shows the mother ship (SN2).

**Cheapest first:** W1 needs a consumer for a finished event. One missing group of readable properties causes P1, P3, P4 and P8.
X1 needs the right position function, which exists. X2, X3, X4, X5, M1, M3, N5, SN5 and EC1 are one-place mistakes.

**A correction to the first report:** its §8.2 says the unread details of wall events cost the player nothing. The breach event does
(W1). Its "no new difference found" for hull water, gaps, oxygen, power, fire, walls and docking is replaced by sections 2–8 here.

| Section | Entries | Findings | Confirmed in both sources | Coverage of the reference |
|---|---|---|---|---|
| 2. Hull water and gaps | G1–G4 | 4 | 3 | `Gap` in full; `Hull` update rules in full, room lookup, painting and network not |
| 3. Fire | F1–F2 | 2 | 2 | read in full |
| 4. Oxygen | O1–O2 | 2 | 2 | read in full |
| 5. Power, reactor, engines, pumps | P1–P13 | 12 | 12 | read in full; panels in part |
| 6. Docking | D1–D6 | 6 | 5 | read in full; linked subs from line 60 |
| 7. Walls and structures | W1–W9 | 9 | 8 | `Structure`, `SubmarineBody` in full; `Submarine` in part |
| 8. Doors and hatches | R1–R8 | 8 | 8 | read in full |
| 9. Projectiles, explosions, turrets | X1–X21 | 20 | 20 | projectile, explosion, ranged in full; turret, attack, melee, throw nearly; bot aiming not reached |
| 10. Path finding, go-to, find safety, enemy targets | N2–N40 | 38 | 38 | path, steering, go-to, safety, gear in full; enemy and human controllers in part |
| 11. Character animation and ragdoll | M1–M33 | 31 | 27 | read in full; not latched teleport, stuck projectiles, validity check |
| 12. Sonar | SN1–SN10 | 10 | 10 | read in full |
| 13. Supplies and item spawning | SU1–SU8 | 8 | 6 | read in full; `ItemPrefab` in part |
| 14. Prices, reputation and world steps | EC1–EC3 | 2 | 2 | read in full; map generation not compared |
| **Total** | | **152** | **143** | |

## 2. Hull water and gaps

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| G1 [x] | The controlled character's camera shakes in a strong current (force ÷ 10, at most 5, × share of wet limbs), when its own body hits something hard (at most 3), and from effects that set the shake (3 uses, clown items: 5) | Only explosions, submarine impacts, the level's side current and crush depth shake the camera. Being swept away by a breach or falling hard looks calm. Spec `camera.md` §11: right | `S/Characters/Animation/Ragdoll.cs:1824`–`1830`; `C/Characters/Animation/Ragdoll.cs:364`; `C/Characters/Character.cs:152` | `view/camera_link.rs:93`–`142` (all writers); `sim/characters/update.rs:895` returns no shake; `sim/effects/props.rs:298` | small | yes |
| G2 [~] | A character leaving a sub stays in the sub's space while it is within 150 px of any open gap of that sub, gaps to the outside included | The 150 px rule covers gaps between rooms only. At an airlock or breach just the limb rule holds (a limb within its own width + height of the gap, about 70 px), so the switch to open water comes earlier. Expect jerks or getting caught on the hull at the opening, most of all on a moving sub. Spec `ragdoll.md` §12.1 step 7 and note 7 are wrong | `S/Characters/Animation/Ragdoll.cs:1240`; `S/Map/Gap.cs:930` | `sim/characters/update.rs:417`–`433` | small | partly: the rule yes; the visible effect not seen |
| G3 [x] | An opening to the outside that lies against rock or another hull gets an invisible barrier for characters (ray of 5 m, rechecked every 0.1 or 1.5 s near a character), so nobody steps out into the rock | No barrier. With the sub resting on a wall, a character leaving through a breach or hatch can be placed inside the rock. The comment that this "needs a level" is outdated: levels exist now | `S/Map/Gap.cs:844`–`910`; `S/Characters/Animation/Ragdoll.cs:1274`–`1301` | none; `sim/water.rs:769`, header of `sim/characters/update.rs` | small | yes |
| G4 [x] | When a gap's opening changes, every gap that overlaps it recalculates how much flow it loses to it | Only the changed gap recalculates. Two overlapping holes (double walls) can let in up to twice the water until something else refreshes them | `S/Map/Gap.cs:95`, `:964`, `:1005` | `sim/water.rs:391`–`404` | small | yes; rare |

**Compared and equal** (`Gap.cs` and the hull update against `water.rs`): all constants (oxygen exchange 30 000/s, decay 0.3/s, wave spacing 32,
stiffness 0.01, spread and damping 0.02, overfill 1.05, pressure +15 and −10 per s, 100 per s at damage depth, flow factors 300, 8 000,
25 000 and 500, force cap 500, vertical force cap 200, propagation 0.95 and × 0.5 between unlinked rooms, minimum 0.001);
update interval of 1, 4 or 8 ticks and its conditions; time step × skipped ticks; order of a gap's run; finding and ordering
its hulls; volume, pressure, oxygen and lethal pressure setters; the 1 px film; surface easing; wave bounce, two spread passes and
coupling through side gaps including the forced equal level under 32 px; horizontal flow both ways, flow up and down, pressure averaging in
overfull rooms, waves at both sides; inflow, over-pressure +100/s, leak waves; spreading of outside water with its per-tick
budget; overlap rule and tie; pressure drop by fill level; when a hull stops updating; the 1 s of unsmoothed force after opening;
flow force on characters (distance × 0.5, factor 0.035, × 2 when able to move, resistance, stun above 5 for 0.5 s, tolerances +5 and −1 per s);
surface and ceiling search through rooms above; stand-up depth 0.8; waves from falling limbs; pressure damage from 80 with organ damage and implosion;
pressure zoom; flow particles (all branches, rates, sizes, random draws); flow sounds (levels per 400, falloff, 1/s and 10/s slopes); outpost flooding.
Items in currents are I1 of the first report.

**Not reached:** hull saving (known open), painted wall sections, network updates, the effect of docking on hidden coordinates beyond the formulas.

**Files:** `S/Map/Gap.cs` in full; `C/Map/Gap.cs` lines 1–330 (particles in full); `S/Map/Hull.cs` lines 120–1240 and saving; `C/Map/Hull.cs` 60–330;
`Ragdoll.cs` 1160–1860 and the surface search. Ours: `sim/water.rs` without tests, `sim/characters/update.rs` 330–1190, `view/particles/gaps.rs` from line 100, `view/audio/ambience.rs` (flow, fire).

## 3. Fire

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| F1 [x] | Fire touched by water or an extinguisher gives off steam: up to 10 puffs per tick in water, up to the square root of the tool's strength with an extinguisher | No steam at all | `S/Map/FireSource.cs:461`, `:493` | `view/particles/fire.rs:7` ("not done yet") | small | yes |
| F2 [x] | Psychosis of the player also brings a false water film with flow sound (every 60–240 s, for 20–100 s), blows on the hull with shake and tilt, people who vanish for 60 s, and devices that look broken for 60 s | None of these. HANDOFF 0-j names only the false fires and the unread "invisible" timer | `C/Characters/Health/AfflictionPsychosis.cs:53`–`200`; `C/Sounds/SoundPlayer.cs:277` | none (searched) | medium | yes |

**Compared and equal** (`FireSource.cs` against `fire.rs`): start conditions (room, above the water, at most 16 per room), corner offset 5 px and size 10; growth 20 px/s × (oxygen ÷ 10 − 1, at most 1),
so fires shrink below 10 % oxygen; height 10–50; sinking to the floor from 50 px; limits by the room; oxygen use 50 × width per s; water: (surface − base) px/s and the
water it uses up; extinguisher amount, 100 px margin and 10 % steps along the ray; removal below 1 px; merging order and survivor; spreading every 5 s with 15 % per open gap, contact test,
20 px offset, one random draw per gap; damage range 10 × √width up to 250; flame height 50–400; burn √(width up to 500) per s split over visible limbs, applied to all;
path test through open gaps (doors from 0.1, others from 0.75); item effects with fire-proof containers; burn marks every 256 px; blame of the starter; welding and effect fires;
fires from power boxes and reactor (chance: P9); light colour, flicker, range × 5; flame and smoke rate, speed and size; three fire loops at 100 and 200 px.
**The original's fires do not damage walls**, and ours do not either. Characters' own "on fire" effects are not run by us, but no vanilla character has one (0 uses).

**Not reached:** fire network messages, console editing.

**Files:** `S/Map/FireSource.cs`, `DummyFireSource.cs`, `C/Map/FireSource.cs`, `AfflictionPsychosis.cs` (client) in full; `SoundPlayer.cs` fire and flow parts. Ours: `sim/fire.rs` without tests, `view/particles/fire.rs` in full, fire part of `sim/characters/health/mod.rs`.

## 4. Oxygen

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| O1 [x] | Oxygen, smoke, water and motion detectors read the room and place they are in now | Room and position are stored when the item is created and never updated. A detector the player buys or builds and mounts elsewhere keeps reporting the room it was created in (often none, or the cargo room) until the next load. The motion sensor case is X5 | `S/Items/Components/Signal/SmokeDetector.cs:63`, `OxygenDetector.cs:18`, `WaterDetector.cs:86`–`125` | `sim/signals/sensors.rs:109`, `:182`, `:203` (set once by `sim/items.rs:734`); mounting: `sim/weapons/hold/attach.rs:418` | small | yes |
| O2 (wrong) | Vents that link themselves (oxygen tank shelves, generators) also link to connected subs of the group, such as a docked shuttle | Only vents of the same sub. A tank shelf in a shuttle without a generator of its own does not refill while docked | `S/Items/Components/Machines/Vent.cs:101` | `sim/machines/mod.rs:260` (comment) | small | yes; the group rule of the search was not compared |

**Compared and equal:** generator output (amount × 100 × voltage up to 2 × condition squared), no output without power or room, vent list every 5 s with random first refresh, share by volume of the vent's room and open neighbours
(search budget 3, rooms with their own vent excluded); vent flow, decay 1000/s, water and blocked time, intakes (fixed pull, "more oxygen than here" rule, limit), smoothed flow for sound;
exchange between rooms (section 2); breathing 700/s with the 0.98 rule, easing 50/s, head under water, loss 5/s and gain 10/s below and above 30, 1/s while unconscious (at least 0.1), hold-breath and resistance
factors, water breathers; detector thresholds (35 % oxygen, 1 px water, lethal pressure 5) and smoke range max(2 × range, 500) over 10 rooms.

**Not reached:** vent animation; the campaign's oxygen factor (HANDOFF 0-m).

**Files:** `OxygenGenerator.cs`, `Vent.cs`, `SmokeDetector.cs`, `OxygenDetector.cs` in full, `WaterDetector.cs` from line 60, oxygen parts of `Character.cs` and `CharacterHealth.cs`. Ours: `machines/oxygen.rs`, `machines/hulls.rs` in full, `machines/mod.rs` from line 200, `signals/sensors.rs` in part, `characters/health/tick.rs` lines 40–330.

**Status (2026-12-22, package S3):** `[x]` = fixed in code and covered by a test; `[~]` = fixed in code, but without a test of its own or not in use yet. None was looked at in the game window. O1: `detectors_read_the_room_they_are_in_now`. The motion sensor still ignores level
walls and other submarines. **O2 is wrong:** self-linking vents are linked in the "map loaded" step of their own
submarine, before anything docks to it; `pumps-vents-oxygen.md` §4.2 was corrected, no code changed.

## 5. Power, reactor, engines, pumps

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| P1 [x] | The reactor's "temperature is critical" property switches its second light on: blinking red overlay, dark smoke and the overheat alarm loop (range 10 000 px) | Component conditions cannot read that property, so the comparison is always false: an overheating reactor gives no alarm sound, smoke or blinking. The value itself exists in the model | `S/Items/Components/Machines/Reactor.cs:84`; data `Items/Reactor/reactor.xml:77`–`88` | `sim/effects/props.rs:667`–`682` (missing), `sim/machines/reactor.rs:376` (value, tests only), `sim/items.rs` (`apply_active_conditionals`) | small | yes |
| P2 [x] | Working fabricators, medical fabricators, deconstructors and the research station hum; the volume follows the relative voltage (4 sounds) | The sound reader does not know "relative voltage"; an unknown volume property means volume 0, so these loops are silent | `C/Map/RoundSound.cs:85`, `S/.../Power/Powered.cs:196`; data `Items/Fabricators/fabricators.xml:51`, `:121`, `:220`, `Items/Genetic/genetic.xml:16` | `sim/audio.rs:130`, `:207` (missing), `view/audio/mod.rs:1577`, `view/audio/items.rs:54` | small | yes |
| P3 [x] | A supercapacitor set to more than 70 % recharge (from the 80 % step) and drawing over 500 kW smokes, pulses and loses 1 condition per second, which is what the red part of its slider warns of | The recharge ratio cannot be read, so the condition never holds: full recharge speed is free | `S/.../Power/PowerContainer.cs:134`; data `Items/Electricity/poweritems.xml:319`–`326` | `sim/effects/props.rs:598`–`612` (missing) | small | yes |
| P4 [x] | A running engine shows its lit overlay (current volume above 0.01). Under long stress (multiplier above 2) a red blinking overlay and heavy smoke follow; a stressed pump (above 5) smokes and bubbles | Engine "current volume" is readable by sounds only, so the overlay never lights. The stress multiplier exists as a placeholder that always reads 1 while the real one runs elsewhere, so no stress warning appears | `S/.../Machines/Engine.cs:102`, `S/.../Repairable.cs:191`; data `Items/Engine/engine.xml:27`, `:31`, `:94`, `:99`, `:103`, `:163`, `Items/Pump/pump.xml:27`, `:83` | `sim/effects/props.rs:275` (constant), none for the volume; `sim/item_view.rs:254` has only the broken volume | small | yes |
| P6 [x] | A bot at the reactor becomes its last user, so its electrical skill widens the ranges (turbine ±2.5 to ±10, optimal temperature 40–60 to 30–70, critical above 70 to 90). With a degree of success of 0.5 or more and an unset auto control or an order, it switches auto control off and steers itself, one step of speed 1 × (0.5 to 2) every 0.2 s (about 6–10 units/s); otherwise auto control runs at 2 × (0.5 to 2) while the bot is there | The bot only switches power and auto control on. Its skill is never stored (the range skill stays 0 or the last player's) and auto control always runs at 2 units/s | `S/.../Machines/ReactorBase.cs:498`–`540`, `:200`; `Reactor.cs:197`, `:342` | `sim/ai/objectives/operate.rs:291`–`331`; `sim/machines/reactor.rs:486` (operator always false); `set_last_user` is called from `view/machines.rs` only | small | yes |
| P7 [x] | A shot marks the container the shell came from as "in use" for 1 s. Railgun loaders (wear speed 20/s, delay 5–15 s, no other cause of wear) therefore need repairs after some shots | The turret does not mark it; the helper exists and has no caller. Railgun loaders never wear (found twice, also from the turret side) | `S/Items/Components/Turret.cs:983`–`991`; data `Items/Weapons/railgun.xml:78` and legacy railguns | `sim/repair/mod.rs:1232` (no caller), `sim/weapons/turret.rs` | small | yes |
| P8 [x] | The ethanol generator burns its fuel (0.1 condition/s), hums, shakes and lights up, and stops without oxygen in the room | "Output disabled" is unreadable, so its battery component is switched off every tick. It still gives 400 kW, but silently, without using fuel and without needing oxygen | `S/.../Power/PowerContainer.cs:132`; data `poweritems.xml:462`–`484` | `sim/effects/props.rs:598` (missing), `sim/items.rs` (`apply_active_conditionals`), `sim/power/update.rs:69` | small | yes |
| P9 [x] | A box broken by overvoltage starts a fire with a chance between 0.15 (calm) and 0.015 (full event intensity) | Fixed intensity 0.5, so always 0.0825: about half as many fires in calm play, five times as many in a crisis. The event code also assumes intensity 0, so there is no value to read yet | `S/.../Power/PowerTransfer.cs:291`–`300`; `S/Events/EventManager.cs:1046`–`1215` | `sim/power/update.rs:25`, `:348`; `sim/events/round_start.rs:447` | small once the intensity exists (medium with it) | yes |
| P10 [x] | In the first 5 s of a round auto control adjusts the reactor at speed 100, unless a player has operated it in this round. The saved "last user was a player" mark does not matter | Decided by the saved mark, which is true in any save where a player last used the reactor. The quick adjustment is then skipped, and a changed load gives low or high voltage at round start | `S/.../Machines/ReactorBase.cs:183`–`189` | `sim/machines/reactor.rs:470`–`477`; the test `warm_up_scene` in `tests/reactor_engine_sonar.rs:262` fixes the wrong rule | small | yes |
| P11 [x] | An item made invulnerable (a finished beacon station) never melts down: the timer stops | The meltdown timer gets a constant "not invulnerable", although the flag is loaded | `S/.../Machines/Reactor.cs:304`; set in `S/Events/Missions/BeaconMission.cs:109` | `sim/machines/devices.rs:705` | small | yes; matters with beacon missions |
| P12 [x] | Degree of success at the reactor uses the reactor component's skill only (electrical 50) | For bots the mean over all components of the item (50, 55, 55). Refuelling starts at electrical 13.3 instead of 10, manual limits shift the same way | `S/Items/Components/ItemComponent.cs:802`–`832` | `sim/ai/objectives/operate.rs:646` | small | yes; hardly noticeable |
| P13 [x] | A broken power distributor ignores "set supply ratio" signals | The ratio changes while it is broken | `S/.../Power/PowerDistributor.cs:144` | `sim/power/update.rs` (`device_signal`, distributor branch) | small | yes; hardly noticeable |

P1, P3, P4 and P8 have one cause: the property table for component conditions lacks properties vanilla uses. A scan of
the conditions in `Content/Items` that name these machines gives as missing or constant: `TemperatureCritical` (3 uses),
`CurrentVolume` (12), `StressDeteriorationMultiplier` (14), `RechargeRatio` (3), `OutputDisabled` (9), legacy items and
assemblies included. The other names that concern this system are readable.

**Compared and equal:**

- *Grids:* valid link rule (both ends power, both items above 0 condition, junction box or dock tag on either side, else
  input to output); flood fill order; full and incremental rebuild; lone grids; joining and leaving on wire changes;
  flags after breaking and repair. "Can transfer" is never changed by the game.
- *Solve order:* reset, voltage decay of 1 per second for devices without a grid, input before outputs, sources by
  priority (reactor 1, relay 3, battery 5), range pass before output pass, group power added after the group, resolved
  callbacks last. Voltage = power ÷ max(load, 1e-10), limited to 0…1000.
- *Voltage reading:* tinkering 1; input grid; mean of output grids; broken transfer 0; no consumption 1; stored value.
  Minimum voltage reads 0 without consumption; relative voltage formula.
- *Batteries and supercapacitors:* defaults (10 / 10 / 10 / 0.95), capacity and recharge minimum 1, rate rounded to
  10 % steps (at least 1), quadratic recharge curve, linear cut-off in the last kW·min, output scaled below 10 % charge,
  output limited by the stored charge, sharing between batteries, charge per tick with efficiency, all five signals,
  `set_rate` and `disable_output`, energy available to a directly wired device.
- *Relays:* buffer 2 × maximum, draw curve and its constants, 0.1 smoothing, output limits with voltage squared below 1,
  output formula, waiting for both sides, overload buffer limit, 0.0005 voltage decay, break at once above the overload
  voltage (only when repairable), signal forwarding, `toggle` and `set_state`.
- *Junction boxes:* overload above max(limit, 1), 5 s grace at round start, 5 s cooldown, 1 % chance per tick, damage
  10–500/s × (5 to 1 by condition), extra load held for 1 s then ±1000/s, cached signal text, overload lamp condition.
- *Distributor:* ratio steps of 5 %, load and output per group, short circuit, broken state, signals, saved groups.
- *Reactor:* every range formula, correct turbine output ±20/s, temperature ±10/s, heat = rate × fuel ÷ 100 × 2 with the
  boost limited to the heat, boost ±25 falling 1/s and locked above 22.5, rate smoothing, auto control including the ±5
  window, signal control (1 s hold, 5/s), `shutdown`, meltdown and fire timers (twice as fast at 0 condition), order of
  meltdown and contents, broken update (targets −10/s, temperature −1000/s), rod wear and the friendly outpost exception,
  sharing between several reactors, all signals, AI sound range, "power up immediately" and the 600-step outpost
  power-up. Panel: warning light conditions and keyboard rates 50 / 200 / 20.
- *Engine:* smoothing 10/s, draw ∝ force^1.5, thrust ∝ voltage^(2/3) capped at voltage 2, factor 0.1 × (0.5 to 2) by
  the root of the helm skill, 0.5 to 2 by condition, rotation and pre-1.15 rule, broken decay, noise, propeller hit timer,
  running and broken volumes. The submarine flip is fixed to "not flipped"; the main submarine is never flipped in the
  campaign.
- *Pump:* flow setter and rounding, target level over linked rooms × 10, overvoltage cap 2, 0.5 to 1 by condition,
  0.01 cut-off, pressure +30/s and lethal pressure +15/s when overfull, lock timers, signals, draw, hijacking, broken
  volume, the weak pipe's conditions. Ballast at round start (last terminal wins, × 0.9).
- *Wear and repair:* in-use rules of every component, delay multipliers, stress step, step every 10 ticks, minimum
  condition, forced wear of at least 1/s, no wear at friendly outposts and in tutorials, success roll, unpowered safety
  (0.1), tool choice, fix duration with the "no tool" quirk, condition per tick from the prefab's health, completion and
  skill gain, stopping, quick-time bar and boost × 3, sabotage, `condition_out`, extra consumption up to × 1.5 below the
  threshold, damage emitters, repair loop sound.
- *EMP:* first powered component decides, condition loss, battery discharge, light flicker.
- *Client:* power-on sounds, battery indicator, interface actions of pump, engine, battery and reactor.

**Not reached:** network parts; talent stats and tinkering effects on engines (planned with talents); the drawing of the
power, pump and engine panels pixel by pixel; the reactor graph and pointer jitter; whether saves written by us contain
the reactor's and battery's running values; the upgrade values' order against saved charge.

**Coverage.** Reference, read in full: `Powered.cs`, `PowerTransfer.cs`, `PowerContainer.cs`, `PowerDistributor.cs`,
`RelayComponent.cs`, `ReactorBase.cs`, `Reactor.cs`, `Engine.cs`, `Pump.cs`, `Repairable.cs` (shared); client
`Powered.cs`, `PowerTransfer.cs`, `PowerContainer.cs`, `Engine.cs`, `Repairable.cs`. In part: client `Reactor.cs`
(controls, warnings, boost), client `Pump.cs` (first 200 lines), `Connection.cs` (wire changes), `Explosion.cs` (EMP),
`Item.cs` (condition), `EventManager.cs` (intensity), `AIObjectiveOperateItem.cs` (priority). Ours, read in full:
`sim/power/*`, `sim/machines/{mod,devices,reactor,engine,pump,hulls,power_up}.rs`, `sim/repair/*`,
`content/prefabs/repairable.rs` (test code left out). In part: `sim/items.rs`, `sim/audio.rs`, `sim/effects/props.rs`,
`sim/ai/objectives/operate.rs`, `view/machines.rs`, `view/machines_repair.rs`, `view/repair_visuals.rs`.

**Package P1 (2026-12-22):** P6 and P12: bots use the reactor's own rules now; test `bots_run_reactors_by_their_skill` (`abyssal-sim/tests/bots.rs`).

**Status (2026-12-22, package S3):** `[x]` = fixed in code and covered by a test; `[~]` = fixed in code, but without a test of its own or not in use yet. None was looked at in the game window. P1–P4, P7, P9–P11, P13: `tests/submarine_parity.rs`, `tests/power.rs`. P8 is tested as the
readable property only, not with the vanilla generator. P6, P12: `devices::operate_reactor` and `reactor_success` follow the
original and are tested, but the bots' objective (`ai/objectives/operate.rs`) does not call them yet.

## 6. Docking

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| D1 [x] | Locking two ports links the two door waypoints, so bots walk through the tunnel; undocking removes the link. While docked, outdoor waypoint links that the other sub blocks are marked obstructed; undocking clears that | The waypoint graph is built once from the file's links. No link is ever made between two submarines, and the "obstructed" step only sets a flag nobody reads. Bots have no path from the sub into the docked outpost or drone and back (follow orders, fetching, returning), and swimmers plan routes through the docked hull | `S/Items/Components/DockingPort.cs:368`–`380`, `:1005`–`1034`, `:1177`; `S/Map/Submarine.cs:2470`–`2525` | `sim/ai/graph.rs:26`, `:34`; `sim/docking/mod.rs:1316`; header of `sim/ai/nav.rs:13` | medium | yes, found by two passes; the bots' fallback without a path was not traced |
| D2 [x] | The tunnel's two rooms and its two shadow casters appear when the ports lock and go when they undock | They are added only for locks that exist when the scene is built. Docking during play (end outpost, returning drone): the tunnel has no room lighting or water drawing and no edges for light and sight. Undocking during play: they stay | `S/Items/Components/DockingPort.cs:707`, `:727`; `C/Items/DockingPort.cs:119` | `view/viewer.rs:189`; `view/scene.rs:531` (known in `docking-port.md` §24, not in the HANDOFF lists read) | medium | yes |
| D3 [x] | A linked sub (drone, shuttle) saved with the seed of the level it was left in is loaded only in that level, or after the lost shuttle was bought back (then its walls, water, oxygen and flora are reset). A saved world position or position relative to the main sub places an undocked one | None of these attributes is read. A linked sub always loads, at its editor position or its port. A drone left behind comes back for free, an undocked one jumps | `S/Map/LinkedSubmarine.cs:200`–`225`, `:290`–`345`, `:417`–`434`, `:505`–`517` | `sim`: `crates/abyssal-sim/src/submarine.rs:932`, `:1150`; `sim/docking/placement.rs:149` | medium | yes for loading; what our save writer puts there was not compared |
| D4 [x] | Both tunnel rooms are marked "do not stay"; idle crew never picks them | Our only mark is "wet room", set for side-by-side docking only. In a vertical hatch tunnel idle bots may stop and stand | `S/Items/Components/DockingPort.cs:710`, `:845`; `S/Characters/AI/Objectives/AIObjectiveIdle.cs:573` | `sim/docking/mod.rs:942`, call with `horizontal`; `sim/ai/objectives/idle.rs:129` | small | yes |
| D5 [x] | Docking shakes the camera by the speed difference of the two subs (the port's own effect adds a shake of 5 at the lock) | Only the effect's shake | `S/Items/Components/DockingPort.cs:273` | none in `view/camera_link.rs` | small | yes |
| D6 [x] | The tunnel rooms are named "docking port" / "docking hatch" (used where a room name is shown or spoken) | Empty name | `S/Items/Components/DockingPort.cs:709`, `:844` | `sim/docking/mod.rs:950` | small | partly: the places that show it were not traced |

**Compared and equal:** defaults (tolerance 32/32, distance 32, horizontal, effects on) and vanilla values; port's door
search (opposite orientation, half width, half height, linked door always close enough, later equal wins); discarding of
linked rooms and gaps; adjacent port (both tolerances, orientation, own sub excluded, ×2 for non-interactable, docked ports
not skipped); direction rules in order (forced, partner's forced, stored, own door against largest room, partner's door,
relative position, sub centre); refusal to dock twice or to itself; 0.1 s signal pause; soft joint (length 0.01, 1 Hz,
damping 0.8, collides) and weld joint (1 Hz, no collision); anchors at half the docked offset; soft phase (approach
velocity 1 m/s shared by mass, static partner, lock below 0.04 m or after 1 s); which sub is moved at the lock; effects
only from the locking port; power wire between the first power connections; signal order "docked", "undocked", state every
tick, proximity only when free; late "undocked" signal after a round; tunnel geometry for both orientations (5 slack, 100
limit, middle correction, 5 expansion, 4 px gap); link order of gaps; "no re-check" staying on the door gaps; edges with
friction 0.5; copy of the partner's door body and when it is on; the outside blocker (the original vetoes everything but
characters, ours masks it); undock order, partner undocks with effects; state fade rates; placing a linked sub (port
choice, offset, place below when the port is taken); connected set for buoyancy. Forced direction is used in vanilla (5
ports in 5 subs) and read. The overlay sprite is not drawn by us, but no vanilla port has one.

**Not reached:** network events and prompts (multiplayer), re-docking when a sub is mirrored, moving a whole docked chain
(noted as open in the spec), joint solver behaviour.

**Files:** `DockingPort.cs` (shared) in full, client part: drawing and removal; `LinkedSubmarine.cs` from line 60 in full.
Ours: `docking/mod.rs` to line 1560 in full (sonar part not reviewed, other agents), `rules.rs` to line 620,
`placement.rs` in full.

**Package P1 (2026-12-22):** D4: idle bots avoid every room marked for passing through; test `idle_bots_avoid_passages` (`tests/bots.rs`).

**Status (2026-12-22, package S3):** `[x]` = fixed in code and covered by a test; `[~]` = fixed in code, but without a test of its own or not in use yet. None was looked at in the game window. D2 was fixed by the lighting package. D3: loading by level seed, saved positions, bought-back
shuttles, and the marks our save writes (`campaign/linked.rs`); the contents of a linked submarine are saved since 2026-12-22 (`campaign/capture.rs`; test `shuttle_save_install`).
D4: the rooms are marked; the idle objective does not read the mark yet. D5, D6: `tests/docking.rs`.

## 7. Walls and structures

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| W1 [x] | When an outer section's opening jumps by more than 0.25, an explosion goes off at the hole: range 500 × opening (up to 375 px), force 5, lacerations 5, stun 0.5–1 s, camera shake 25, only inside, weakened by other open holes of the same room; plus a ricochet sound and up to 51 shrapnel and 51 spark particles into the room | The request with all these values is computed, stored as an event and **thrown away** by the sound code. A breach only opens: nobody is knocked down or cut, no shake, no bang, no shrapnel. The first report's note that "wall event details" lose nothing (8.2) is wrong for this one | `S/Map/Structure.cs:1398`, `:1445`–`1525` | request `sim/walls.rs:1107`, `:1316`; discarded `view/audio/mod.rs:479`; no other consumer; `sim/weapons/explosion.rs:56` is ready for the ignored wall but only gets `None` | medium | yes |
| W2 [x] | Every wall hit throws particles: up to 25 per section at 100 damage (random ×0.75–1.25), at least a 10 % chance of one for tiny hits (plasma cutter); the prefab names the particle, default shrapnel. Attacks also puff dust at each hit section | None; the prefab's particle name is not read, the attack's dust flag is parsed only | `S/Map/Structure.cs:1037`–`1080`, `:1210`; `S/Map/StructurePrefab.cs:106` | `sim/walls.rs:1355` ("not emitted here"); `content/prefabs/weapons.rs:77`; nothing in `view/particles/` | small | yes |
| W3 [x] | Moloch, hammerhead (both), charybdis and endworm attacks fire a wall fragment from the hole into the room (a projectile item) | The angle is computed and lost with W1 | `S/Map/Structure.cs:1491`; `S/Characters/Attack.cs` (flag); 5 attacks, item in `Content/Items/Weapons/weapons.xml:1327` | `sim/walls.rs:1138` | small, after W1 | yes |
| W4 [x] | A character held by a ladder, a chair, a bed or a periscope (any controller that places limbs) only jerks when the sub is hit: no push of the body, no stun, no damage | Only ladders count. Gunners and seated crew are pushed away and from impact 5 stunned up to 1 s and hurt (up to 10 % of vitality) | `S/Map/SubmarineBody.cs:1059`–`1083` | `sim/characters/sub_contact.rs:341` | small | yes |
| W5 [x] | Sight and reach rays pass through a section that is a hole | The interaction ray also stops at the full-size repair body of a damaged wall, and does not test the section. Through a breached inner wall items, characters and speech are "blocked" until it is mended | `S/Map/Submarine.cs:1126`–`1134`; users e.g. `S/Characters/Character.cs:3328` | `sim/interaction/reach.rs:458`–`493`; used by `focus.rs:252`, `drag.rs:560`, `crew/mod.rs:467`, `camera.rs:204` | small | yes |
| W6 [x] | Welding a wall raises the mechanical skill: 0.1 per point of damage mended (before the usual level scaling) | The setting is parsed, no wall repair gives skill | `S/Map/Structure.cs:1431`; `Content/SkillSettings.xml:54` | `content/jobs/settings.rs:23`, `:76`; `sim/repair_tool/fix.rs:225` | small | yes |
| W7 [x] | A rising sub slowly lifts an enemy-team sub without able crew that lies on top of it (up to 30 s of build-up, artificial buoyancy up to 0.1) | Not done: one can stay pinned under a dead pirate sub | `S/Map/SubmarineBody.cs:414`–`437`, `:571` | `crates/abyssal-sim/src/physics.rs:1316` ("no force upwards timer") | small | yes; only matters once pirates exist |
| W8 [x] | A sub hit tilts the view only on player subs that are docked to nothing but player subs | Always tilts, also on an outpost or docked to one | `S/Map/SubmarineBody.cs:1036` | `view/camera_link.rs:116`–`129` | small | yes |
| W9 [x] | A heavy body hitting an inner wall (speed × mass × 0.1 above 10) makes a blunt wall sound; limbs only from mass 100 | No such sound | `S/Map/Structure.cs:936`–`960`; `C/Map/Structure.cs:305` | none; rule in `wall-damage.md` §12 | small | partly: how often vanilla bodies are heavy enough was not worked out |

**Compared and equal:** section length 96 and count, splitting with either flip, short first section; body size, offset and
rotation with flips; section index and position; thresholds 0.1 and 0.7, openings 0.35 and 0.75, both curves; cap by
minimum health; order of a damage change (gap first, then damage, then bodies); god mode, indestructible, platform and
collision-less walls; sections without a body ignoring damage; hole gap rectangle with 10 px margin, turned and diagonal
rule (30–60°); gap removal below 10 %; rebuilding of bodies around holes and the repair body; circle hit with full damage
per section; ranged damage (3 × range pre-check, linear falloff per section, no-falloff mode); neighbours fixed by the
welder; load-time pass without explosions; default health 100; crush depth at least 3500 m, sub crush depth = weakest
destructible wall; AI sight 1000–4000 by speed.
Submarine body: fixtures (walls 50, rooms 100, doors and static items 5, friction 0.2, no bounce), static outposts and
ruins, buoyancy (7 % neutral, ×2 up, −0.5 limit, connected dynamic subs), drag 0.01 / 0.05, +mass/5000, cap 0.1, side
current (30 000 / 150 000 / 200 000, 0.5 N per px, shake), dislodging ×100 below 0.1 m/s, depth kill at −1 000 000; level
impact (first 10 s ignored, minimum 3, ×3), damage impact × 3 in range impact × 50, touch damage of level walls in range
500, docked subs hit too; crew push (half, at most 5, speed cap 10, pause 5 s, stun and damage from 5); limb impacts (mass
over 10, sharing by 300, cap 50, attack multiplier); collision sound range; ice particles call; crush depth pass (starts at
500 m before, 5–10 s, grace 60 s, chance 0.1–1, damage 50–500, range 100, shake 10–50, pressure sound and gain); who may
pass a hull hole (three probes, 200 px gap search, partial entry).
Checked and harmless: the instance flag "no AI target" (13 823 structures) is not read by us, but no vanilla wall depends
on it alone. Single player outposts are destructible in both.

**Not reached:** sub-to-sub impacts, limbs pinned against the level and items in impacts (done with package P3, `physics.md` §6.7.6, §6.7.7, §6.7.10), layers
that move or shake, spawn position search, saving of structures, mission hooks on wall damage, drawing.

**Files:** `Structure.cs` (shared) in full; client `Structure.cs` to line 420; `StructurePrefab.cs` from line 60;
`SubmarineBody.cs` shared and client in full; `Submarine.cs` in part (176–575, 880–1156, 1296–1595, 1762–2075,
2300–2608). Ours: `walls.rs` to line 1720 in full (tests not), `sub_level.rs`, `sub_contact.rs`, `level_forces.rs`,
`level_bodies.rs` in full, `physics.rs` in part (345–540, 820–1405, 1555–1600, 1640–1900).

**Status (2026-12-22, package S3):** `[x]` = fixed in code and covered by a test; `[~]` = fixed in code, but without a test of its own or not in use yet. None was looked at in the game window. Corrections: W1, the breach's damage multiplier has no effect in the original (exploding
resets it); W2, the original creates the dust at the wall's place inside the submarine's own space, so it is practically never
seen, and we draw none. Tests: `tests/submarine_parity.rs`, `view/wall_effects.rs`.

## 8. Doors and hatches

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| R1 [x] | A damaged door shows its wreckage sprite, growing as health falls below the repair threshold; a broken one shows only that and stops blocking light and sight | The leaf is always the intact one. A door broken in play closes to the eye: it looks whole and shut, casts its shadow and blocks sight, while water and characters pass. The leaf's darkness is taken from the condition at load and never changes, so a door damaged in the save stays dark after repair | `C/Items/Components/Door.cs:234`–`256`; `S/Items/Components/Door.cs:575`–`602` | `view/scene.rs:1152`–`1183`; `view/viewer.rs:1937`–`1949` (uses the open amount only); wreckage sprite not parsed, `content/prefabs/item.rs:989` | medium | yes |
| R2 [x] | Welding fades in the weld seam sprite over the door (alpha = weld amount) | The sprite is loaded and never drawn: a welded door looks like any other | `C/Items/Components/Door.cs:206`–`215` | `content/prefabs/item.rs:992`; no reader | small | yes |
| R3 [~] | Forcing a door with a crowbar plays the crowbar sound (heard 2000 px away, legacy 500, one 4000) | Plays the normal door motor sound, range 500 | `C/Items/Components/Door.cs:333`–`353` | `view/audio/mod.rs:761`–`806`: takes only the open flag; the "forced" mark of `sim/interaction/mod.rs:269` has no reader | small | yes |
| R4 [x] | A door that refuses (welded, jammed, or used by somebody else within 1 s) shakes for 1 s, up to 5 px. Signals from a button or circuit within that second count as a refusal too | No shake; refused signals report nothing (the missing sound is known, HANDOFF 0-j) | `C/Items/Components/Door.cs:176`–`186`, `:280`; `S/Items/Components/Door.cs:865` | `sim/interaction/act.rs:594`; `sim/doors.rs:378`–`400` | small | yes |
| R5 [x] | Doors marked "bots keep open" (23 doors in 16 vanilla subs, e.g. Azimuth, Barsuk, Dugong; also 2 automatic airlock assemblies) are left open by bots | The mark is not read; bots close them behind them | `S/Items/Components/Door.cs:248`; `S/Characters/AI/IndoorsSteeringManager.cs:826` | `sim/ai/nav.rs:1033` | small | yes |
| R6 [x] | Outpost NPCs and bots see through door windows and through walls that cast no shadow (glass): theft, attacks and offences behind a windowed door are witnessed. They try the body centre and its outermost limbs | One ray between the centres that any wall or closed door stops | `S/Map/ISpatialEntity.cs:32`–`117`; `S/Characters/AI/HumanAIController.cs:1652`, `:2106`, `:2369` | `sim/ai/conduct.rs:236`–`243`; `sim/ai/nav.rs:223` | small | yes |
| R7 [x] | A signal that opens or closes a door ends any crowbar work on it; the crowbar would otherwise reverse the new state | Only a toggle by hand ends it: a door opened by its button while being forced is shut again when the timer ends | `C/Items/Components/Door.cs:319` | `sim/doors.rs:378`–`405`, against `sim/interaction/act.rs:617` | small | yes |
| R8 [x] | An effect can ask a door to open normally, with movement and sound (1 use, main story). Setting "open" directly jumps to fully open at once (8 uses, tutorials) | The normal request is not writable. The direct write goes through the normal toggle: it moves over time, refuses when welded and takes 30 off the weld | `S/Items/Components/Door.cs:174`–`200`; `Content/Events/MainStoryEvents.xml:1189` | `sim/effects/props.rs:1126` (only `isopen`, `stuck` and the speeds) | small | yes |

**Compared and equal:** speeds default 3 per second (vanilla 1, 2, 3, 5), pause 1 s against other users, never against the
last one; weld 0–100 with stuck at 99 and free at 0, −30 on opening, weld taking damage first with the original's double
subtraction; ignored weld while open or broken; a stuck open door frozen, a stuck closed one finishing; gap opening = leaf
position; body off only when fully open, still off while closing, on when shut, always on for ducts; outside fixture
together with it; broken at 0: sensor body, gap fully open, closed state; back above 50 % of the default condition; state
signal every tick except when broken; inputs `toggle` ("0" ignored) and `set_state`; "activate" output also when clicking
does not toggle; access: own requirements, integrated buttons, else any wired button, none wired = free; crowbar times from
prefab and instance; body from the leaf sprite × scale; floors refreshed above an opening hatch; opening and closing sounds
by direction. All 2273 vanilla doors save their gap link, so creating a missing gap never matters. No vanilla effect
listens to a door's open or close event.

**Not reached:** re-orientation of a duct's gap at load (we use the saved orientation; the original recomputes it, the same
result expected), prediction and network, the editor.

**Files:** `Door.cs` shared and client in full. Ours: `doors.rs` in full, `interaction/act.rs` 430–660, `picking.rs` and
`reach.rs` in part, drawing in `view/scene.rs` in part.

**Package P1 (2026-12-22):** R5: `marked_doors_stay_open`, R6: `witnesses_look_through_glass` (`tests/outpost_npcs.rs`). The limbs of R6 were done in S2. Windows count for witnesses, cameras and thefts only, as in the original.

**Status (2026-12-22, package S3):** `[x]` = fixed in code and covered by a test; `[~]` = fixed in code, but without a test of its own or not in use yet. None was looked at in the game window. R1, R2: `view/items/doors.rs`. R4: `view/door_shake.rs`. R7: `tests/interaction.rs`. R3 has a test
that the door reports being forced, none of the sound. **Open:** R5 (the mark is read into `DoorState::bots_keep_open`; the
bots' closing rule in `ai/nav.rs` does not ask) and R6 (sight of bots, `ai/conduct.rs`); both files belong to the crew package.

## 9. Projectiles, explosions, turrets

Everything below comes from reading; nothing was seen in a running game. `weapons/` = `sim/weapons/`. "Spec says so" = our own
spec already describes the original's rule and only the code differs.

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| X1 [x] | A status effect of an item happens where the item's body is at that moment | It happens at the item's stored rectangle, which moves only while the item is held, contained, attached, or has come to rest inside a submarine. Everything that breaks in flight therefore explodes where it was launched: flak bolts and their 22 shrapnel, depth charges (range 700, structure damage 175) and nuclear depth charges, the boarding pod, and explosives packed into railgun shells go off **at the loader or tube, in the own submarine**. A grenade thrown in open water explodes where it left the hand. Trails and the in-water test of falling items (sodium) use the old place too. Impact effects that get the hit point are right | `S/Items/Item.cs:3044`; `S/StatusEffects/StatusEffect.cs:2928` | `sim/effects/target.rs:124`–`141`, used by `effects/apply.rs:385`; the only writers of the rectangle: `weapons/hold/mod.rs:776`, `weapons/hold/attach.rs:424`, `sim/item_bodies.rs:90`, `inventory/ecs.rs:785`; the right function exists: `weapons/mod.rs:676` | small | yes |
| X2 [x] | One swing of a melee weapon hits a character once (no vanilla weapon allows several hits), one wall and one item | The "already hit" lists are filled in a copy that is thrown away after each physics step, and a refused contact is offered again in the next step. So each limb the weapon touches during the 16-tick swing takes a full hit: a crowbar or knife does its damage several times per swing. Spec says so | `S/Items/Components/Holdable/MeleeWeapon.cs:339` (contact), `:179`, `:323` (clearing) | `weapons/contacts.rs:133`, `:197` (melee sets dropped); lists only cleared in `weapons/melee.rs:170`, `:193`; `abyssal-physics/src/dynamics/contact_manager.rs:297` | small | yes |
| X3 [x] | Looking for a round inside a magazine triggers nothing on the magazine. It reacts once per shot, through the weapon's own effect | The search also runs the magazine's use effects, so each shot costs double: SMG −9.6 instead of −4.8 condition (about 11 shots instead of 21), nuclear gun rods 2 shots instead of 4; also assault rifle, HMG, machine pistol and alien pistol. Spec says so (`handheld-weapons.md` §3.5) | `S/Items/Components/Holdable/RangedWeapon.cs:353` | `weapons/ranged.rs:416` (the effects go to the contained item instead of the item inside it) | small | yes |
| X4 [x] | Items spawned by an effect can take their direction from the executing limb (45 uses), the item's body or collider (22), the target or the main limb; the user's facing mirrors the extra angle | Only "this" is done, the rest start at angle 0. The 120° shrapnel cone of flak always opens to the right, a railgun shell that broke through a wall goes on to the right, incendium and chemical grenades spray to the right. The spines of spinelings and latchers are affected too once A8 works. Spec says so | `S/StatusEffects/StatusEffect.cs:2982`–`3048` | `weapons/spawn.rs:419` | small | yes |
| X5 [x] | Flak bolts carry a motion sensor (325 px, every 0.025 s) that sets them off next to a monster | The sensor keeps the position where the item was created and never follows it, so there is no proximity fuse. Bolts burst only on a hit or after 0.25 s (about 1 500 px at 60.8 m/s). The same holds for any motion sensor on a moving item | `S/Items/Components/Signal/MotionSensor.cs:211` ff.; `Content/Items/Weapons/flakcannon.xml` | `sim/signals/sensors.rs:299` (position set once), `:578` | small | yes |
| X6 [x] | A spear stuck in a wall or body can be picked up again | A stuck projectile has no free body and its rectangle stays where it was fired, so it cannot be taken where it is seen (noted in `projectiles.md`, status). By reading, it can even be focused at the old place | `S/Items/Components/Holdable/Pickable.cs:174`; `S/Items/Components/Projectile.cs:924`, `:1518` | `weapons/projectile.rs:987`; `sim/item_bodies.rs:102`; `sim/interaction/reach.rs:233` | medium | yes; the old-place focus partly |
| X7 [x] | A projectile always stops at a level wall, however many targets it may hit | Level walls count as one ordinary target. Shots that pierce (railgun and alien shell 20 targets, their slowed forms 3 and 4, piercing coilgun bolt 2, boarding pod 3) fly on through rock and ice and can hit what is behind | `S/Items/Components/Projectile.cs:1060`, `:1328` | `weapons/contacts.rs:382` ff.; `classify_in` returns "other" for level bodies | small | yes |
| X8 [x] | The chaingun has five barrels that circle faster with the charge and change shade and depth | Not parsed, not drawn: the gun shows its rail part only (its data has no other barrel) | `C/Items/Components/Turret.cs:284`, `:484` ff. | no reader of the sprite in `content/`; `view/items/turret.rs` | small | yes |
| X9 [x] | The push of an attack goes to the hit limb (speed cap 32 m/s) **and** in full to the main limb (cap 64), at a point off the limb's centre | Only the hit limb is pushed, cap 64, at its centre. Victims are knocked back much less by bullets, spears (20), railgun shells (350), melee and monster attacks. 76 attack entries have a target force, 104 a target impulse. Spec says so | `S/Characters/Character.cs:5120`–`5133` | `weapons/attack.rs:325` ff. | small | yes |
| X10 [x] | While a harpoon sticks and its rope is whole, the target gets the "drag" affliction: speed × 0.6 in water, × 0.3 on land, with a mass limit (hand spears 30, coilgun 200, railgun 300; 7 projectiles) | The per-tick effects of an active projectile run without a use target, so nobody is slowed | `S/Items/Components/Projectile.cs:924` (update); `Content/Items/Weapons/weapons.xml`, `spear` | `sim/effects/triggers.rs:163` | small | yes |
| X11 [x] | A harpoon that hits another submarine's wall from outside is joined to that submarine's hull and travels with it | It is joined to the wall's fixed body, so it hangs in the water while the submarine moves on; the rope's force does go to the hull. Spec says so | `S/Items/Components/Projectile.cs:1178` ff. | `weapons/projectile.rs:1620` | small | yes |
| X12 [x] | Pulse laser and nuclear gun give off growing glow particles while charging; EMP and overcharge ammunition recolour the laser's muzzle, mist and charge particles (8 colour entries) | Neither exists | `C/Items/Components/Turret.cs:298`, `:208`; `C/…/Holdable/RangedWeapon.cs:118`; `S/Items/Components/TurretAmmo.cs` | no reader in `view/weapons.rs`; `content/prefabs/weapons.rs:811` only checks the ids | small | yes |
| X13 [x] | Explosion sparks and debris: range × 0.1 each (75 for a frag grenade); flames spread with the square root of the distance, shrink outwards and start with a delay; half of the smoke is a second sprite; no flames under water | At most 20 sparks and 20 debris (19 for the same grenade); flames uniform, all alike and at once; one smoke sprite; flames also under water when bubbles are switched off | `C/Map/Explosion.cs:35`–`108` | `view/weapons.rs`, `explosion_spawns` | small | yes |
| X14 [x] | Weapons and explosions damage destructible ice walls (15 explosions set a value: flak 100, frag grenade 140; otherwise the structure damage counts) | Nothing takes this damage; the walls are bodies only. May belong to the level contents plan | `S/Map/Explosion.cs:743`–`785`; `Projectile.cs:1178` ff. | `weapons/explosion.rs:275`; `weapons/projectile.rs`, "other" target | medium | yes |
| X15 [x] | A round deflected by armour bounces: velocity × 0.1 (× 0.8 when piercing), and does not stick | It may still stick (syringes and 40 mm grenades on armour; spears stick in both games by their data), otherwise it is slowed twice: 0.1 × 0.4 = 0.04. Spec says so | `S/Items/Components/Projectile.cs:1178` ff. | `weapons/projectile.rs:1293`–`1330` | small | yes |
| X16 [x] | A thrown item flies from the character's centre towards the cursor | The direction is taken from the aim source, half the collider's height higher, so throws at a near cursor go lower and shorter (aiming down also weakens the throw) | `S/…/Holdable/Throwable.cs:167` | `weapons/throwable.rs:214` | small | yes |
| X18 [x] | A shot that meets a turret on the outside of another submarine stops there (no damage unless the item takes any) | It passes through the turret to the wall behind | `S/Items/Components/Projectile.cs:1099` ff. | `weapons/contacts.rs:354` | small | yes |
| X19 [x] | A bot's swing in a fight passes over team mates who are not its target | It hits them | `S/…/Holdable/MeleeWeapon.cs:368`, `:426` | `weapons/contacts.rs`, `melee` | small | yes |
| X20 [x] | What a projectile spawns belongs to the projectile's user; plain spawned items get their impulse (4 uses) | The user is lost when the bolt bursts by its timer, so shrapnel hits have no attacker; the impulse is parsed only | `S/StatusEffects/StatusEffect.cs:2932`, `:3078` | `weapons/spawn.rs`, `queue_effect_spawn`; `weapons/projectile.rs`, `launch_spawned` | small | yes |
| X21 [x] | A turret with its own ammunition container uses that container when it is empty (both alien turrets reload this way) | Only linked loaders are used. Shows only with turret auto-operate | `S/Items/Components/Turret.cs:904` | `weapons/turret.rs`, `launch_checked` | small | yes |

Same cause as I1, not counted: flying shots have no water drag or buoyancy, so by the reference's formula a railgun shell should
lose about 12 m/s² at 60 m/s and fall with two thirds of gravity.

**Status (2026-12-22, package S1):** `[x]` = fixed in code and covered by a test, none seen in the game window yet. X17 does not exist.
The water forces on shots are done too. Tests: `crates/abyssal-sim/tests/weapons_parity.rs` (X1–X7, X9–X12, X14–X16, X18–X21, water),
`crates/abyssal/src/view/weapons.rs` (X12 colours, X13) and `view/items/turret.rs` (X8). What the second look at both sources changed:

- X1: the contents of a flying shell had their own copy of the mistake (containers did not follow the shell).
- X4: "this" was wrong as well: the original takes only the flip from the body, never its angle.
- X5: three causes, not one: the stored position, a sensor without connections never updated, and `MotionDetected` could not be
  read. The bolt's own timer does not burst it after 0.25 s: the delayed `Condition="-100"` has no `disabledeltatime`, so in the original
  too it takes 100 × 1/60 each time.
- X13: the flames do not shrink outwards in the original: its size limits are crossed below a range of 2 000 px, so all have one size
  (0.2–1 by the range). The other parts of the entry are right.
- X14: hits on level objects that take wall damage stay open (they have no solid body here); destructible ice walls take the
  damage of explosions and shots.

**Compared and equal:**

- Projectile launch: spread pool and per-item counter, static and random spread, impulse spread, speed = impulse capped at 60.8 m/s
  whatever the mass, wall test between weapon and barrel with the fallback behind the weapon, bullet flag below 5 m/s,
  deactivation timer, collision categories on and off.
- Hits: speed factor 0.4 + 0.1 per remaining target, piercing keeps speed on limbs, limb push by the projectile's momentum with
  the 32 m/s cap, skill roll 0–0.5, severed limbs pushed with 0.1, light-target threshold, wall ray of ±1 m in the submarine's
  space with the "ahead of the launch" test, removal after 0.5 s.
- Hitscan: 50 000 px, own space plus world plus other submarines, start inside a shape, 50-hit cap, order by distance, several rays
  sharing one hit list, removal of lost rounds.
- Sticking: locked slide, motor force 30, break point, weld 10 Hz and 0.5, slide limit of half the sprite (at most 1 000 px).
- Ranged: reload by skill, dual-wield penalties, spread by the square of the failure, charge, failure roll, equip delay of at most
  1 s, damage and penetration of weapon plus round, torque on the first round.
- Throw: wind-up 8 rad/s and swing 15 rad/s, force × 3, up to 70 % less downwards, push on head and torso, thrower ignored.
- Melee: wind-up 3 rad/s to 45°, swing 15 rad/s, swing impulses, one reload countdown, no two weapons swinging at once.
- Explosions: falloff, distance to the body's surface, cover × 0.01 intact, × 0.1 leaking, × 1 for a hole, division by limbs
  (at most 15), search ranges × 10 and × 3, force cap 12.8 m/s, fire effects within half the range, fire-proof containers, item
  damage multiplier, contained explosions, EMP (condition, first battery, light flicker), nothing on active projectiles, flash,
  camera shake formula, severing per limb.
- Walls: every section within the damage range takes the damage; ranged damage per section.
- Turrets: limits, path choice, spring and damping by skill, bounce × −0.5, charge and single charged shot, slower turning while
  charged, bursts, reload and charge multipliers of the ammunition, power check and drain, search in loaders and boxes, shifting
  of the slots, loader rotation, submarine velocity added below 0.9 × 64², signals in and out, skill gain, recoil, charge sprites.
- Attack effects per target and result; the nearby and "eating" variants and effects of the hit limb's own attack are missing here,
  but no vanilla attack uses them. The same goes for "required items in loaders", limits on characters or walls hit, and the
  falloff of explosion repair.

**Not reached:** whether the recoil impulse on the held weapon is visible; turret start, loop and stop sounds were compared only on
our side of the threshold values; bots' aiming and auto-operate (known); launch rotation and quality (known); networking.

**Read in full:** `Projectile.cs` (S, C), `Explosion.cs` (S, C), `RangedWeapon.cs` (S, C), `TurretAmmo.cs`; ours `weapons/projectile.rs`,
`contacts.rs`, `explosion.rs`, `attack.rs`, `ranged.rs`, `turret.rs`, `spawn.rs`, `item_use.rs`, `view/items/turret.rs`.
**In part:** `Turret.cs` S (all but bot and auto-operate targeting), C (up to the HUD); `Attack.cs` S (to line 960), `MeleeWeapon.cs` and
`Throwable.cs` (without the headers), `MotionSensor.cs` (update), `StatusEffect.cs` (item spawning), `Character.cs` (attack and limb
damage); ours `melee.rs`, `throwable.rs`, `weapons/mod.rs`, `content/prefabs/weapons.rs`, `view/weapons.rs`, `view/audio/weapons.rs`.

## 10. Path finding, go-to, find safety, enemy targets

Extra path abbreviations: `AI/` = `S/Characters/AI/`, `Obj/` = `S/Characters/AI/Objectives/`; ours `ai/` = `crates/abyssal-sim/src/sim/ai/`.
"Declared" = our spec or a file header already admits it, but the first report and HANDOFF 0-j, 0-k and phase 5 do not list it.

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| N2 [x] | A crew bot outside looks for the best way in: airlocks and rooms that lead outside, weighted by distance (×0.2 at the far end), and goes there; if none is found it starts the "return" task | With no submarine the search ends at once and the escape does nothing. A bot washed out of the hull drifts until it dies | `Obj/AIObjectiveFindSafety.cs:581`–`600`, `:314`–`324` | `ai/objectives/safety.rs:494`, `:568` | medium | yes |
| N3 [x] | Outside, bots and monsters steer round obstacles: a ray in the seek direction and one along the heading at half length, every 0.5 s, plus two shoulder rays at ±0.5 m; look-ahead max(1.5 × extent + 1, 3) m; weights 1 to 30 by state | No avoidance at all. Swimming bots and all monsters push straight into rock, hulls and turrets and stay there. Declared | `AI/SteeringManager.cs:171`–`284`; users `AI/EnemyAIController.cs:1256`, `:1283`, `:1324`, `:2392`, `:3076`, `:3287`, `:4829`, `:4931`; `Obj/AIObjectiveGoTo.cs:579`, `:715`, `:747`, `:768` | `ai/steering.rs:10`; no caller in `ai/enemy/` | medium | yes |
| N4 [x] | In outpost levels monsters may target the outpost and everybody in it; elsewhere they may not | Everything inside an outpost is filtered out unless submarine 0 is itself an outpost. Monsters of outpost events (hatchlings, the research crawler) ignore NPCs and the player there. The rule that outpost targets come first when no enemy is in the sub is missing too | `AI/EnemyAIController.cs:444`, `:3364`, `:3337`–`3356`, `:3751`, `:3820` | `ai/enemy/perception.rs:450` | small | yes |
| N5 [x] | The current target's value is multiplied by 1.1, so a monster sticks to it | The factor is applied to the distance, which lowers the value to about 0.95. Monsters prefer to switch and flip between two similar targets about once a second. `ai-enemy.md:652` is ambiguous here | `AI/EnemyAIController.cs:3863`, `:3943` | `ai/enemy/perception.rs:896` | small | yes |
| N6 [x] | A follower counts as arrived only when it also sees the target | Distance alone is enough: a following bot stops behind a wall, a closed door or a floor, up to 80–100 px away | `Obj/AIObjectiveGoTo.cs:810`–`822` | `ai/objectives/goto.rs:402` | small | yes |
| N7 [x] | Followers spread out: the 80–100 px distance is multiplied by 1 + bots already following × 0.8–1 (at most ×4), +100 px or more while swimming and +100 px or more outside, and drops to 50 px while the leader crosses the hull boundary | Always 80–100 px. Several followers stand on top of the player, also in the water | `Obj/AIObjectiveManager.cs:504`–`507`; `Obj/AIObjectiveGoTo.cs:82`–`101` | `ai/manager.rs:593`; `ai/objectives/goto.rs:291` | small | yes |
| N8 [x] | Outside, a bot casts a ray to its target every 1 to 5 s. If rock or a hull is in the way it plans a path (level waypoints when rock blocks), and drops a path another docked sub blocks | A bot outside without a path always swims in a straight line; it plans only if it still has a path from inside. Declared | `AI/HumanAIController.cs:349`–`463` | `ai/controller.rs:283`; `ai/nav.rs` header | medium | yes |
| N9 [x] | Swimming bots within 500 px of a fully open gap of the target's sub swim through it if the way is clear, so they re-enter through a breach | Not done. Declared | `Obj/AIObjectiveGoTo.cs:523`–`586`, `:876`; `AI/AIController.cs:229` | `ai/objectives/goto.rs:10` | medium | yes |
| N10 [x] | Bots without orders give up a task when any room on the path is unsafe for them (fire, water, enemy) | Only the target's room is checked. They walk through burning or flooded rooms to clean up or repair | `Obj/AIObjectiveGoTo.cs:348`–`372` | `ai/objectives/goto.rs:351` | small | yes |
| N11 [x] | Follow order, leader wears a suit, no suit left: the suit is only wished for, the bot tries a mask and follows anyway unless the way is lethal | The wish is treated as a need: the bot abandons the order | `Obj/AIObjectiveGoTo.cs:438`–`512` | `ai/objectives/goto.rs:545`–`553`, `:615` | small | yes |
| N12 [x] | Husks give people with an active husk infection an idle entry of priority 0 and leave them alone (6 husk species), unless hurt by them; affliction tags are checked before the species | Affliction tags are not read: husks attack the infected like anyone else. Declared | `AI/EnemyAIController.cs:608`; `S/Characters/Health/CharacterHealth.cs:1400` | `ai/enemy/perception.rs` header, `character_tag` | small | yes |
| N13 [x] | A monster playing dead has sight and hearing 0.2 and must also have the target in a visible room or hear it at half range | While playing dead the perception test is skipped: any character passes at any distance, and it stands up at the next target update | `AI/EnemyAIController.cs:3812`–`3825`, `:147` | `ai/enemy/perception.rs:878` | small | yes |
| N14 [x] | Extra path cost for deep water (500) counts only for characters that need air, for overfull rooms (1000) and outside nodes only without pressure protection | Decided by "wears a diving suit" alone, so monsters inside a sub path round flooded rooms and avoid the outside like a crew member | `AI/IndoorsSteeringManager.cs:972`–`985`, `:210` | `ai/nav.rs:175`–`187`, `:531` | small | yes |
| N15 [~] | Idle monsters on foot keep wandering in tight rooms; in a room under 400 px they walk on into a larger neighbour room | We pass "stand still in tight rooms" for monsters: below max(3 × body length, 300, 400) px they stop. The step into the next room does not exist, and with both walls near a walker does nothing | `AI/EnemyAIController.cs:1314`; `AI/IndoorsSteeringManager.cs:1066`–`1117`, `:1151`–`1175` | `ai/enemy/states.rs:132`; `ai/nav.rs`, `wander_indoor` | small | yes |
| N16 [~] | A character inside a sub is compared at full value and halved only after it has won | Halved first and compared again. Monsters outside pick walls, rooms and devices over people inside more often | `AI/EnemyAIController.cs:3948`, `:3997`, `:4023` | `ai/enemy/perception.rs:1007` | small | yes |
| N17 [x] | Outside, a character farther than 10 body lengths (1000–5000 px) behind rock is ignored | No check. Monsters hunt divers through rock, and with N3 they stick to it. Declared | `AI/EnemyAIController.cs:4009`–`4018` | `ai/enemy/perception.rs` header | small | yes |
| N18 [x] | A monster that cannot break walls or doors gives up a target inside the sub when a ray ahead (under 2000 px from the target) meets one | It keeps swimming against the hull until the 10 s reach timer ends the attempt, and only for the straight pattern. Declared | `AI/EnemyAIController.cs:1737`–`1759` | `ai/enemy/attack.rs:11` | small | yes |
| N19 [x] | Swimming bots equip a scooter they carry (with a battery) when the target is over 500 px away (150 px vertically inside), swap empty batteries and ride it. Bots also refuel or take off an empty powered suit | Neither. Declared | `Obj/AIObjectiveGoTo.cs:272`–`313`, `:587`–`667`, `:773` | `ai/objectives/goto.rs:9` | medium | yes |
| N20 [~] | Monsters in a sub drop through platforms when their next node is lower and the fall is harmless; one that cannot climb goes limp for up to 1 s every 5 s to fall down a ladder shaft (mudraptors) | Platforms are ignored only when it already steers steeply down; no limp drop. Large monsters get stuck above hatches | `AI/EnemyAIController.cs:1170`–`1218` | `ai/enemy/mod.rs:825` | small | yes |
| N21 [x] | A path is planned through a door only if a button within reach is on the bot's side and visible from the door, or a motion sensor would react | Any button that opens the door counts. The bot walks to a door it cannot open from its side, fails, and plans the same way again. Declared | `AI/IndoorsSteeringManager.cs:1011`–`1039` | `ai/nav.rs:147` | small | yes |
| N22 [x] | On stairs with the next node on other stairs, the bot first walks off the current ones in the right direction | The spec has the rule (`ai-pathfinding.md:655`), the code does not. Bots can push into the second flight | `AI/IndoorsSteeringManager.cs:620`–`634` | `ai/nav.rs:872` | small | yes |
| N23 [x] | Watchers that get closer than 75 % of their distance back off at full speed | They back off at 0.2 m/s | `AI/EnemyAIController.cs:1099`–`1107` | `ai/enemy/states.rs:375` | small | yes |
| N24 [x] | Swarm steering in metres: push from the closest member = the distance vector (up to 3–4 for vanilla values), pull to the centre = excess ÷ 10 | Push always 1; pull computed in px, 100 times stronger. Members outside the radius rush to the centre and ignore everything else, and close ones overlap more | `AI/SwarmBehavior.cs:94`–`107` | `ai/enemy/swarm.rs:55`, `:61` | small | yes |
| N25 [x] | The noise of an underwater scooter in use (3000 px) draws monsters; talking raises the speaker's range up to 0.5 × 2200 px | Neither is written | `S/Items/Components/Holdable/Propulsion.cs:115`; `S/Characters/Character.cs:4443` | `sim/misc_items/propulsion.rs`; `ai/targets.rs:33` (unused constant) | small | yes |
| N26 [x] | Item effects that set an item's sight or sound range (7: depth charge decoys, alien items, a tool, a traitor item) make monsters come | The names are known to the effect code, but nothing writes the AI target | `S/Items/Item.cs:736`–`749` | `sim/effects/props.rs:146`; no `AiTarget` in `sim/effects/` | small | yes |
| N27 [x] | A door is not closed on a conscious friendly character in view, and only in friendly subs | "Friendly" means the same team: outpost NPCs close doors in the player's face; bots also close doors in enemy subs and wrecks | `AI/IndoorsSteeringManager.cs:830`–`846` | `ai/nav.rs:1057`, `:1094` | small | yes |
| N29 [x] | Swimming bots cut to the farthest visible node of an outside path, if both shoulders fit | They visit every node and may turn back to the first one. Declared | `AI/IndoorsSteeringManager.cs:276`–`321` | `ai/nav.rs:558` | small | yes |
| N30 [~] | Monsters break doors only if these can be damaged and belong to another team's sub | Any door with condition above 0: they plan through and attack doors that cannot be broken | `AI/IndoorsSteeringManager.cs:21` | `ai/nav.rs:407` | small | yes |
| N31 [x] | A waypoint above a fully open floor gap without a door is not walkable, unless in water; cave nodes inside a wall or a sub are blocked | Both missing: bots walk over a hole in the floor and fall. Declared | `S/Map/WayPoint.cs:48`; `S/Map/Gap.cs:96`–`127`; `AI/PathFinder.cs:75` | `ai/nav.rs:15` | small | yes |
| N32 [x] | Hurt by something it has no entry for, a monster adds one with priority 100 | Priority 10: the attacker is mostly ignored. Few vanilla cases, most species list humans and strength classes | `AI/EnemyAIController.cs:2729`–`2758` | `ai/enemy/reactions.rs:122`, `:133`, `:136` | small | yes |
| N33 [~] | Monsters in a sub can target people in a docked sub (×0.5); only unconnected subs are skipped | Every other sub is skipped | `AI/EnemyAIController.cs:3989` | `ai/enemy/perception.rs:998` | small | yes |
| N34 [~] | Following a target into another room needs all of: climbing, interacting, opening doors, path finding | Any one of them is enough: monsters and pets walk against closed doors | `AI/EnemyAIController.cs:3976` | `ai/enemy/perception.rs:989` | small | yes |
| N35 [x] | Affliction "inverted controls" turns the bot's or monster's steering round | The switch exists, both callers pass "no". No reader of the affliction was found for the player either | `AI/SteeringManager.cs:106` | `ai/controller.rs:336`; `ai/enemy/mod.rs:979` | small | yes |
| N36 [~] | A swimming follower or protector steers straight at a target in a visible room | Always along waypoints, zigzag | `AI/EnemyAIController.cs:3258` | `ai/enemy/states.rs:320` | small | yes |
| N37 [x] | A creature deeper than 75 % of its crush depth swims up while idle | Missing. Declared | `AI/EnemyAIController.cs:1252` | `ai/enemy/states.rs` header | small | yes |
| N38 [x] | Friendly NPCs in an outpost do not take suits in a flood, do not flee into airlock modules, and get oxygen tanks from nothing in an emergency | None of the three | `Obj/AIObjectiveFindSafety.cs:184`, `:513`; `Obj/AIObjectiveFindDivingGear.cs:135` | `ai/objectives/safety.rs`, `gear_step`; `ai/objectives/diving.rs` | small | yes |
| N39 [x] | A follow order on a dead leader has priority 0, so the bot does other work | The order keeps its priority: the bot stands by the corpse | `Obj/AIObjectiveGoTo.cs:183` | `ai/objectives/goto.rs:297`–`307` | small | yes |
| N40 [x] | Small rules: a handcuffed enemy does not make a room unsafe; an identical new path is still taken when the old node is hidden; the 10 % oxygen rule holds only in a sub of the own team; "out of tanks" is said only in the main sub; the breach entry distance is the wall's thickness | Counts the handcuffed one; the hidden old path is kept; any sub; any sub; at least 96 px | `AI/HumanAIController.cs:2718`; `AI/IndoorsSteeringManager.cs:221`–`245`; `Obj/AIObjectiveFindDivingGear.cs:209`, `:269`; `AI/AIController.cs:214` | `ai/hulls.rs:205`; `ai/nav.rs:630`; `ai/gear.rs:540`; `ai/objectives/diving.rs:289`; `ai/enemy/walls.rs:419` | small | yes |

**Status (2026-12-22, package S2):** `[x]` = fixed in code and covered by a test; `[~]` = fixed in code after comparing both sources,
without a test of its own. None was seen in the game window yet. Every finding of this section was confirmed.
N9, N10, N11, N14, N19, N29 and N38 got their tests in package P1 (`crates/abyssal-sim/tests/bots.rs`; N14 in `sim/ai/nav.rs`).
Of the entries with several parts the tests cover only: N19 the scooter (not the powered suit), N38 the suits, N25 the chat (not the scooter), N40 the handcuffed enemy, M27 the vertical part.
N9: the hole search runs only without a valid path (the original's "ruins only" exception is always true). N38: in practice every hull
counts as an airlock once an item tagged `airlock` exists outside it (original quirk, kept).

Pets (7 species with pet behaviour) have no owner, hostile or play relations at all in the target tags (`AI/EnemyAIController.cs:589`–`606`, ours `ai/enemy/perception.rs` header); the pet system itself was not compared.
The crew's walk to a safe room while inside (`crew_seeks_safe_hull`) and the return of diving gear are deliberate deviations and are not counted.

**Compared and equal:**
- *Graph and search*: both-way links, duplicates and orphans dropped; start candidates (current path from its end first); start cost (|dx| + |dy|; +10 m above 1.65 m without ladder or stairs, then ×10, not in ruins; ×10 other sub; ×10 outside), end bias ÷ 100, 2 m shortcut with the two-step neighbourhood and the hull rule; skip distances 100 m and 800 m; end cost ×10 for outside, doors and other subs, 1 m² shortcut; validity (disabled, filters, obstructed links, gap width, visibility ray with the stairs and platform rule); expansion with ties to the last node; rejected nodes reopened from another side; path cost as sum of F; +100 per outside step when unprotected.
- *Step cost*: climb rule (0.6 m rise, steeper than 45°, not on stairs, upper node dry, lower not in water), fire 10 × width, vertical 10 × dy, half-open gap 100.
- *Planning*: new path when finished, unreachable or the target moved over 1 m; "not moving" rule; 200 px rule outside; accept at 0.95 → 0 of the old cost, or when the old node is over 3× farther; interval lerp(3, 1, priority) × 1–1.2 s (priority itself is fixed at 1; 4 species have less).
- *Following*: ladder use and release, stacked ladders within 5 px, node skipping on ladders, arrival when swimming (half body × 1–5 by speed, vertical ×2 across rooms), walking arrival (half width × 1–10, at least 16 px, 1.61 m height), drop through an open hatch, stairs height rule.
- *Doors*: check every 0.1 or 0.3 s, up to five nodes back, 1 s button cooldown and standing still while it opens, side rule for the button, linked button ×0.1, unreachable when no access, closing distance.
- *Indoor wander*: 1 s wall rays of 10 m, distance to the body, speed clamp 0.25–1, wander circle 2.5 / 0.3 / 1.5.
- *Go-to*: 3 s path wait, item distance (reach + half size), ladder exceptions, finished path in the target hull, run rules (300 px outside; 100 px vertical, 500 px horizontal), facing on completion, end-node visibility for items and characters only.
- *Find safety*: threshold 40; +100 × danger per s, −10 per s; priorities 100, 89, 80 and 0; gear retries (2 in 5 s, flipping suit and mask); search 1 s and 3 s ×0.9–1.1; shortcut when all neighbours are worse; path rating (−25 % of the threat, zero for a worse unsafe room); distance factor 0.9 over 10 000 px, vertical ×3.
- *Hull safety*: oxygen 0.39 → 1 between 30 % and 70 %; water → 0.2; fire 0.5 each plus range over width, 1 inside the damage area; enemies 0.9, 0.225 in the next room; 0.5 s cache; propagation to the crew (dangerous items are in HANDOFF 0-j).
- *Diving gear*: water 90 %, 60 %, wet room 10 %, oxygen 31 %, gap 0.55 within five hulls, suit depth + 500, minimum oxygen 10 % or 0.01 %, second tank attempt, masks stowed after a suit, failed-for-depth memory.
- *AI targets*: clamps, 2 s fade, sectors, hull 1000–5000 by speed ÷ 10 and −1000 per s, walls 1000–4000, character formula (√mass × visibility, 250–1000, speed term, cap 20 000, smoothing ×5), dead = silent, sonar, engine, reactor, lights × 5, melee, ranged, projectile and turret peaks.
- *Enemy targets*: 1 s × 0.75–1.25 interval; filters for wrecks, ruins, inner walls, platforms, doors, decoys, nasonov, condition 0; tag order after pets and afflictions; entry limits (inside, outside, group size, contained, thresholds, conditionals); wall values (200 ÷ health, ×5 passable, open-gap bonus, 0.1 and 0.5 inside), door values, eating, halving per ally; memory ×0.9, floor 100 px, other floors ×2–3, sub centre ×1–5, same room ÷2; square root of distance; owner of an item; memory fade 0.5 / 0.25 / 0; ignore 10 s ×0.75–1.25.
- *Wall target*: three ray methods, ±2 sections, damaged section preferred, surface point, no-target walls, passable-hole count, tight-gap turning (45°, ±0.5 jitter), 25 % water rule for doors.
- *Facing*: a monster on foot ends up facing its movement in both (the animation step overwrites the AI's choice), beyond 0.1 m/s.
- *Reactions*: 0.1–0.3 s re-target, memory gain by damage, latched → escape, play dead 50 %, avoid gunfire, flee threshold, target-state change of tools, weapons, rooms, walls and doors, reset after 10 s.

**Not reached:** idle room choice (only its path calls); latching geometry; the circle pattern, ranged aim and limb-attack execution beyond the approach; AI triggers; pet behaviour; mission-only target rules (mission-spawned monsters, submarines that must not be attacked, end levels); the abyss limits (first report, 8.3); the submarine's own path finder (autopilot, other agent); waypoint generation in the editor.

**Coverage.** Reference read in full: `PathFinder`, `SteeringManager`, `IndoorsSteeringManager`, `SteeringPath`, `SwarmBehavior`, `AITarget`, `AIObjectiveGoTo`, `AIObjectiveFindSafety`, `AIObjectiveFindDivingGear`. In part: `EnemyAIController` (about lines 100–2090 and 2285–2465, 2660–2820, 2955–3085, 3246–5010), `HumanAIController` (30–640, 1925–2060, 2484–2960), `AIController` (60–636), `WayPoint`, `Gap`, `Submarine` and `DockingPort` (waypoint rules only), `Character` (perception ranges).
Ours read in full: `ai/{nav,pathfinder,graph,steering,hulls,targets,body}.rs`, `ai/objectives/{goto,safety,diving}.rs`, `ai/enemy/{mod,perception,walls,swarm,states,restrictions,reactions}.rs`. In part: `ai/gear.rs` (tests skipped), `ai/{controller,manager,brain}.rs`, `ai/objectives/idle.rs`, `ai/enemy/attack.rs`.

## 11. Character animation and ragdoll

Read-only comparison with the reference (1.15.40.0) and the vanilla data. Nothing was built, run or seen in a window: "yes" means
both sides were read and the rule was searched for in our other files. How strongly a physics difference shows was not measured.
Paths: `A/` = `S/Characters/Animation/`, `sim/` = `crates/abyssal-sim/src/sim/`, `ch/` = `sim/characters/`.
Many entries are already right in `docs/specs/animation.md` and only missing in the code ("spec: right"); where the spec itself is
wrong, the entry says so and the spec has to be fixed first.

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| M1 [x] | A leap attack pushes the attacker's main limb by an **impulse** of its whole mass × the leap vector on every tick (crawler: 25, then up to 50 m/s, capped at 64 m/s). When a non-ranged attack ends, the collider is moved to where the main limb landed (if more than 0.1 m away) | The same number is applied as a **force**, so each tick gives 1/60 of the push, and the collider stays behind and pulls the body back: **crawlers, husk crawlers, prowler and exosuit husks and swarm feeders hardly leap** (9 species have such an attack). `ai-enemy.md` §9.4: right | `S/Characters/Limb.cs:1316`, `:1319` | `sim/ai/enemy/attack.rs` `apply_forces` (last block); no collider move anywhere in `sim/ai/enemy/` | small | yes |
| M2 [~] | An attack pushes a limb at its pull point, so the limb also turns into the strike | Pushed at its centre: no turning, bites and claw strikes look stiffer (the attack torque is there) | `S/Characters/Limb.cs:1303` | `sim/ai/enemy/attack.rs` `apply_forces` | small | yes |
| M3 [x] | The water surface that limits swimming upwards is looked up through open gaps above: in an almost full room it is the surface of the room above, and a gap to the outside removes the limit | Only the current hull's surface. In a flooded room upward speed fades to 0 when the body centre is 0.5 m below the ceiling: **the player cannot swim up through an open hatch or a hole in the ceiling** (ladders still work). `surface_walk` already has the rule; only the "in water" test uses it. Spec §9 step 1 is wrong | `A/HumanoidAnimController.cs:942`, `A/Ragdoll.cs:2014` | `ch/humanoid.rs:918`–`921`; `ch/update.rs:745` | small | yes |
| M5 [x] | Aiming in water turns the whole body to the cursor (cursor more than 0.4 m away, 45° offset), also while floating still | The body keeps turning along the movement and does not turn at all when still: a diver aims with the body pointing elsewhere. Spec: right | `A/HumanoidAnimController.cs:976` | `ch/humanoid.rs:933` | small | yes |
| M6 [x] | A crouching, motionless character aims from a point 0.25 m lower (0.20 m below the body centre) | Not lowered (0.05 m above the centre): the weapon points too low, about 7° at 2 m and 3° at 5 m, so crouched shots land under the cursor. Spec: right | `A/HumanoidAnimController.cs:197`; `HumanCrouch.xml` (0.25) | `sim/weapons/hold/mod.rs:428` | small | yes |
| M7 [~] | Standing and swimming always use their own parameter set, whatever the water flag says during the 0.5 s switch lock | Both look up the set by the water flag and stop when it is of the other kind: when the level crosses the threshold twice within 0.5 s, the character gets no movement or pose for up to 0.5 s (hitching at the surface, in sloshing water). Spec status, assumption 13, is wrong | `A/AnimController.cs:81`, `:106`; `A/HumanoidAnimController.cs:442`, `:507` | `ch/humanoid.rs:452`, `:901`; `ch/anim.rs` `current_type` | small | yes |
| M8 [~] | On a ladder, an aimed pose-controlling item keeps its hand off the rungs while not moving; the head looks at the cursor (or the used item); holding Aim turns the character to the cursor | Hands are always pulled to the rungs and fight the aim pose, the head looks up or ahead, the character cannot turn: shooting from a ladder looks broken | `A/AnimController.cs:1006`, `:1108`; `S/Characters/Character.cs:2543` | `ch/ladder.rs:123`, `:230`; `ch/anim.rs:1195` | small | yes |
| M9 [x] | Repairing something more than an arm (0.57 m) below the body centre makes the character crouch | The test uses the hand position **after** it was clamped to the arm's reach, about 0.3 m below the centre at most, so it never crouches: devices on the floor are repaired standing | `A/AnimController.cs:555` | `ch/use_item.rs:140` | small | yes |
| M10 [x] | Turning round while crouched mirrors the leg positions left–right in the world | Mirrored about the leaning torso's axis; the torso leans about 33° when still, so the legs are placed about 66° off (≈ 0.5 m at the feet) and spring back. Spec §15 (assumption 23) is wrong | `A/HumanoidAnimController.cs:1812` | `ch/humanoid.rs:1135`, `:1154` | small | yes (matrix product worked out by hand) |
| M11 [x] | A swimming monster with a horizontal sprite sheet turns only limbs whose `flip` is true by 180° | Legs are always included. Crawler, crawler broodmother and husk crawler have 6 leg limbs with `flip="false"`: their legs are thrown half a turn round at every turn in water. Spec: right | `A/FishAnimController.cs:998`, `S/Characters/Limb.cs:328` | `ch/fish.rs:729` (the flag comes from `ch/build.rs`) | small | yes |
| M12 [x] | The point that pulls a swimming monster's main limb to its collider is kept between ticks and closes half (or more) of the remaining distance each tick, so it stays on the collider | The joint reset also moves that point back to the limb, so every tick it starts from the limb and covers only half the way (10 of 96 swim files: a varying part). About half the pull: bodies trail behind the position used for movement. Spec §1.5 is wrong: the reset only switches the joints off | `A/Ragdoll.cs:1161`, `A/FishAnimController.cs:683`–`694` | `ch/ragdoll.rs:509`, `ch/fish.rs:115`, `:454` | small | yes |
| M14 [x] | When a monster turns (on land, or in water with mirroring) the drawn body glides into the mirrored pose (position error × 0.8 per tick, ≈ 10 ticks; angle × 0.8–0.95). 33 swim files switch it on, 51 off. The same glide hides corrections when limbs get stuck | No draw offsets: the drawn body snaps in one frame | `A/FishAnimController.cs:1038`, `A/Ragdoll.cs:2210`, `S/Networking/NetConfig.cs:51` | `ch/fish.rs:745`, `ch/ragdoll.rs` `place`; `mirror_lerp` has no reader | medium | yes |
| M15 [x] | Readying a melee weapon or syringe counts as aiming: the head follows the cursor, no extra crouch lean, body steering in water (M5). Also while Aim is held during a flip lock | Only pose-controlling items count (5 of 56 melee items with an aim pose): the head stays fixed ahead | `A/AnimController.cs:34` | `ch/humanoid.rs:611`, `:624`, `:925`, `:956` | small | yes |
| M16 [x] | Injured hands, and two prostheses (0.5), make the aim wobble with slow and fast noise, scaled by hand damage (0–1); shots go where the weapon points | No wobble: hand injuries do not affect aim. Spec: right | `A/AnimController.cs:796` | `sim/weapons/hold/place.rs:109` | small | yes |
| M17 [~] | When a human turns, arm angles are negated without wrapping, also in water | On land wrapped to ±180°: with an arm raised past vertical (aiming steeply up) upper arm and forearm can end a full turn apart, against the elbow limit, and the arm whips round. In water arms are not mirrored at all | `A/HumanoidAnimController.cs:1786` | `ch/humanoid.rs:1103`, `:1148` | small | yes |
| M18 [x] | An injured foot takes shorter steps, down to 75 % at damage 50; a missing foot counts as 100 | Steps keep full length (the speed loss and the sway exist). Spec: right | `A/HumanoidAnimController.cs:750` | `ch/humanoid.rs:397` | small | yes |
| M19 [x] | A climber without foot limbs is still pulled to the ladder; losing both feet only frees the torso, head and body stay aligned | No feet = no torso, head or body pull. The defense bot (climbs, has no feet) is not held to ladders; a human who lost both feet drifts off | `A/AnimController.cs:982` | `ch/ladder.rs:109`–`122` | small | yes for humans; whether our monsters use ladders yet was not traced |
| M20 [~] | A dragged body ignores stairs itself and takes them from the one dragging it; stair contact also looks at the dragger's height and input | The dragged body decides alone from its own position: it can catch on stairs or drop through | `A/Ragdoll.cs:830`, `:1910` | `ch/contact.rs:267`, `ch/update.rs:645` | small | yes |
| M21 [x] | The crouch flag follows the key every tick | It changes only on the ground: leave the ground crouched, release the key, and the character stays "crouched" (no fast swimming, crouch pose) until it stands again. Spec §4.3 is wrong | `S/Characters/Character.cs:2533` | `ch/anim.rs:1171` | small | yes |
| M22 [x] | Eating: the mouth point is offset by the head's full size, caps included; no lower mass limit for the eater; when the last joint goes, a lighter eater makes the victim's inventory drop | The caps are left out, so a round head (crawler: radius 40 px, mouth 0.8/−1) has its mouth at the head's centre; an eater under 10 % of the victim's mass does nothing (that limit belongs to mirroring, spec §16.8 is wrong); nothing is dropped | `A/Ragdoll.cs:2426`, `A/FishAnimController.cs:337`, `:449` | `ch/drag.rs:975`, `:1003`, `finish_eating` | small | partly: where the victim's items end up was not traced |
| M23 [~] | The hand's target angle is the forearm's target angle | The forearm's current angle: the hand lags, slightly visible when raising a weapon. Spec §7.2 is ambiguous | `A/AnimController.cs:908` | `ch/anim.rs:999` | small | yes |
| M24 [~] | Climbers may use other limbs as hands and feet (secondary limb type); the prowler husk climbs with two feet as hands | The type is parsed, not used: the prowler climbs with its upper arms and may take a "hand" for a foot | `A/AnimController.cs:1170` | `ch/ladder.rs:145`; parsed `crates/abyssal-content/src/characters/ragdoll.rs:344` | small | partly: whether our monsters use ladders yet was not traced |
| M25 [~] | Walking monsters with injured feet sway | The damage is a constant 0, although the penalty is computed for every character | `A/FishAnimController.cs:737` | `ch/fish.rs:32`, `:505` | small | yes |
| M26 [~] | A swimming hand that holds an item strokes with at most 10 % strength | No cap; shows only for items without a hold position (others switch the stroke off) | `A/HumanoidAnimController.cs:1136` | `ch/humanoid.rs:1079` | small | yes |
| M27 [x] | Climbing a sub's ladder from outside adds the sub's velocity (× 50 × mass) | Not added: on a moving sub the climber falls behind | `A/AnimController.cs:1083` | `ch/ladder.rs:224` | small | yes |
| M28 [x] | No running while holding on to a harpoon rope | The rope flag exists, the run rule does not read it | `S/Characters/Character.cs:2267` | `ch/anim.rs:1174`; `sim/ropes/mod.rs:780` | small | yes |
| M29 [x] | Stairs count only when the character stands on them (within 0.1 m) | Set as soon as stairs are the nearest floor below, also in the air: speed limit 1.7 m/s and the stairs pose while falling over a staircase | `A/Ragdoll.cs:1977` | `ch/update.rs:687` | small | yes |
| M30 [x] | Head limits towards the cursor are the torso angle plus the neck limits, sorted, not wrapped | Each limit is wrapped separately: with the torso nearly upside down (diving straight down) the head locks to the other limit | `A/AnimController.cs:1193` | `ch/humanoid.rs:363` | small | yes |
| M31 [~] | A walking monster whose main limb is the head has the head lifted to its height | The "head faces backwards" test also runs for the main limb and always fails: no lift. Vanilla: only the legacy mantis | `A/FishAnimController.cs:770` | `ch/fish.rs:546` | small | yes |
| M33 [x] | A corpse that has lain still for 1 s goes to rest (its limbs leave the simulation) and wakes when somebody grabs it | Being grabbed is not among our wake conditions (in water, collider moving, alive), so by reading a rested corpse cannot be dragged away. Spec `ragdoll.md` §9.4: right | `A/Ragdoll.cs:1646` | `ch/update.rs:502` | small | partly: the condition is missing for sure; the effect on dragging was not seen |
| M32 [~] | Small ones: (a) walking monsters rotate head, tail and feet without wrapping; (b) the ladder leg check uses the shin; (c) a severed foot makes no step sound; (d) running on a ladder uses the run heights (2.4 cm; 5 cm in a diving suit); (e) the floor under an open gap is searched one hull deep; (f) backwards swimming without turning also turns the foot angles; (g) with a pose-controlling secondary item (bunk) **and** a primary item the standing pose is skipped | (a) shortest way round; (b) the thigh; (c) the sound plays; (d) walk heights; (e) any depth; (f) not turned; (g) the standing pose always runs | `A/FishAnimController.cs:774`, `:602`; `A/AnimController.cs:1050`; `A/HumanoidAnimController.cs:477`, `:765`; `A/Ragdoll.cs:1993` | `ch/fish.rs:363`, `:540`; `ch/ladder.rs:181`; `ch/humanoid.rs:714`; `ch/anim.rs` `grounded_type`; `ch/update.rs:705` | small | partly: read, visibility doubtful |

**Status (2026-12-22, package S2):** `[x]` = fixed in code and covered by a test; `[~]` = fixed in code after comparing both sources,
without a test of its own. None was seen in the game window yet. Every finding of this section was confirmed except one
detail: in M22 the mass limit does not belong to mirroring either. A monster that holds somebody returns before the turn, so the original
never reaches that code (`animation.md` §16.2 step 13); ours turned while holding and no longer does. M1 (impulse) and N5 were changed before
this package; M1 was completed (order of hit, forces and leap, landing).

Recorded elsewhere, not listed: the shield's pushing body (`docs/audits/2026-12-21-items.md`), blinking (C12), timed pick reach (C7), limb lights (C9).

**Compared and equal:**
- Helpers: smooth step, pull impulse (k·d − 0.5·v)·m with the 100 m limit, rotation torque (1/60 s prediction, wrapped and unwrapped), 50 m pull joint limit, truncating rung rounding, triangle angle with the 1.0 rad fallback, clamped inverse lerp, shortest angle.
- Humanoid update: order of steps, impact stun min(0.5·excess, 5) with early return, death 5 s, prone 1 s, collider re-enable and clamp, collider righting (× 10, 0.001 rad), locked hands (−0.3, −0.2), 0.5 s swim lock, clearing of flags.
- Standing and walking: slopes 30°/55°, 1.7 m/s, cycle × 1.5 (stairs, uphill, severed leg), wading 1.5 m/s, sway, velocity on the ground, get-up force, lean, step lift, crouch drop and extra angles, herpes angle, air pose (5 m/s, strength 10), foot targets except M18 (−0.15, lift factor, × 2 uphill, −0.4), arm swing with old/new phase, standing feet (0.35/0.15, 0.2, −0.1, 0.5), crouch torque 100 and force × 2, elbow and wrist torques, simple standing.
- Swimming apart from M3, M5, M7, M15, M26: roll dead zones, 0.4 m torso pull, factor 0.3, 50 px fade, backwards slowdown, cycles, leg kick, idle hands, stroke limits ±0.3.
- Ladders: speeds, slide, rungs, 2.7-step foot offset, collider force × 20, 0.3 lift, top and floor limits, sideways release, step sound rule.
- IK: foot IK (severed × 10), arm angles and lengths, 15 rad/s limit for held items. Falling prone. Constant torque.
- Held item placement apart from M6 and M16: handles, two-handed base, hanging pose, smoothing 25·dt, snap on turning, torso damping.
- Dragging (forces 5000/200, 1.4 m, 1.5 − d, 0.5 m beside, ladder drag 0.2 m) and CPR (0.75, 0.1, 0.2, 0.8, 1 s, 2 s, 0.15 s, 500, −20, oxygen steps, revive chance, 10 s skill gap).
- Fish: settle 0.1 s, stun clamp, stand angle × 60, sine wave, steer force, tail multiplier, walk factor 0.2, step × 3/× 2, leg torque, flip timer, delay, cooldown and speed test, 180° rule 45–135/255–315, mirror about the centre of mass, death wiggle, eat timer, forces, bite and random draws.
- Ragdoll: build order, sizes, densities, pull joints (5 Hz, 0.7, 1000·m), joint limits and motor, rest pose, collider switch ray, flip of joints and limbs, impact damage (× 10, 10 % cap, half tolerance when stunned, 0.25 s), stairs and platform contact rules (except M20), floor ray and 0.1 m tolerance, distance check, severing impulse, centre of mass, frozen damping.
- Limb update: water forces, severed fade and removal; attack timer, cooldown, attack torque and force size, force-once rule.
- Speed penalties, limits 0.8/0.5/0.9/0.5, double leg penalty, temporary animations with priorities; names and defaults of all animation parameters.

**Not reached:** latched monsters let go when a ragdoll is teleported; projectiles stuck in a limb moving with it; aiming with ranged monster limbs (A8); the ragdoll validity check; whether the cursor is always set for bots; the damage part of `Limb.cs` against our health code; any check in the running game.

**Coverage:**
- Reference: `HumanoidAnimController.cs`, `FishAnimController.cs`, `AnimController.cs` in full (file loading only skimmed); `Ragdoll.cs` in full except ~1175–1790 and networking; `Limb.cs` in full (damage and hit detection read, only spot-checked against ours); `PhysicsBody.cs`, `MathUtils.cs`, `Character.cs` in part (movement, speed, penalties, control).
- Ours: `humanoid.rs`, `fish.rs`, `ladder.rs`, `slowdown.rs`, `build.rs`, `contact.rs`, `control.rs`, `use_item.rs`, `math.rs` in full; `anim.rs`, `ragdoll.rs`, `drag.rs` in full apart from tests; `sever.rs` lines 1–480; `cpr.rs` 80–420; `update.rs` 1–905 and 1115–1165; `sim/weapons/hold/` placement; `sim/interaction/controller.rs` 255–640; `sim/ai/enemy/attack.rs` 780–1230; `content/characters/animation.rs`.
- Data: attributes of all character XML counted with a script.

## 12. Sonar

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| SN1 [x] | A ping draws every submarine that is not connected to the sonar's own: blips along its hull outline (one step per 200 px, strength 1). If the ping starts inside its borders, or the outpost parameters ask for it (1 set in the data), its walls and closed doors are drawn instead (step 50 px, strength 2, own colours for doors) | A ping has two sources only: level walls, and characters and items. Outposts, wrecks, beacon stations, pirates and undocked shuttles leave no echo. The player sees a green port strip or a marker, and empty water where the hull is | `C/Items/Components/Machines/Sonar.cs:1520`–`1557`, `:1766` | `view/machines.rs:1962`–`2069` (contacts, level lines); `ui/hud/machines/sonar.rs:953`–`961`; the parameter is parsed in `content/outposts/params.rs:254` and unused | medium | yes |
| SN2 [x] | A terminal that uses transducers centres on the transducer's submarine (or on the mean transducer position) and draws the outlines of that submarine's group. The Steering part also takes speed, depth and the maintain-position point from the controlled submarine | Always the submarine the terminal stands in; only the signal strength comes from the transducers. On Kastrull and Remora the drone's terminal, which stands in the mother ship, shows the mother ship's surroundings, speed and depth after undocking | `Sonar.cs:383`, `:491`–`509`; `C/Items/Components/Machines/Steering.cs:345`–`370`, `:707`, `:927` | `view/machines.rs:1849`–`1878`, `:1950`, `:2032`, `:2712`; the simulation has the right rule (`sim/machines/devices.rs:836`, `:1101`) | small | yes |
| SN3 [x] | Outlines are drawn for all connected submarines: docked shuttles and the outpost the sub is docked to | Only the sonar's own submarine. While docked, the shuttle or outpost is missing from the picture | `Sonar.cs:1184`–`1206`, `:500`–`506` | `view/machines.rs:1951`–`1960` | small | yes |
| SN4 [x] | A handheld sonar never draws permanent outlines. In a room, each ping lights the room's four edges; outside, each ping lights the hulls. It also marks the player's own submarine when the diver is outside | Permanent solid outlines, also in passive mode and without a battery: the room's rectangle, or all submarines at once. No ping blips from them. No submarine marker while the diver is outside | `Sonar.cs:946`–`955`, `:1491`–`1518`, `:1150` | `view/machines.rs:1908`, `:1944`–`1949`. Our spec `sonar.md` §13.5 has the right rule | small | yes |
| SN5 [x] | A directional ping is heard inside the 30° sector it was sent into | The interface stores the direction with y up, the ping start flips y once more. The heard sector is mirrored vertically: pinging down alerts monsters above and not those below. Horizontal pings are right | `S/Items/Components/Machines/Sonar.cs:222` (direction with y down there); `S/Characters/AI/AITarget.cs:291` | `sim/machines/sonar.rs:239`; stored in `ui/hud/machines/sonar.rs:866`, `:882`; tested in `sim/ai/targets.rs:202` | small | yes |
| SN6 [x] | The sonar monitor uses the terminal layout, because the item asks for it: large view on the left (1.09 of the frame's smaller side), control box at the top right | The attribute is not read. Medium view (0.7) at the bottom right, control box at the bottom left. Seen on Berilia, R-29 and beacon stations | `Sonar.cs:348`–`358`; `Content/Items/Command/command.xml:203` | `ui/hud/machines/sonar.rs:396`–`427` | small | yes |
| SN7 [x] | Destructible ice has its own blip colours, dull green to pale yellow | The kind is set, but the drawing step prepares three of the four palettes and falls back to the default one: destructible walls look like any wall | `Sonar.cs:107`–`127`, `:1603` | `ui/hud/machines/sonar.rs:1167`, `:1192` | small | yes |
| SN8 [x] | Creatures and items can jam the sonar: orange noise around them, refreshed every 0.2 s, and no echoes in their direction. In the data: Jove (1), black moloch (2), the anomaly and its projectile (1), and the after-effects of nuclear and dirty bombs and two fake explosions (10) | Neither jamming nor its blips exist. (The main report lists level objects only.) | `Sonar.cs:1400`–`1451`, `:1666`–`1678` | parsed in `content/characters/params.rs:108` and `content/prefabs/ai_target.rs:86`; no reader in `view/` or `ui/` | medium | yes |
| SN9 [x] | Moving blips show water currents of level objects and ballast flora spores. Outside the level's left or right edge streaks push back towards it | None of the three. Currents and spores wait for the level triggers; the streaks at the edge depend on nothing | `Sonar.cs:621`–`720` | none; the blip already has a velocity, `ui/hud/machines/sonar.rs:44` | small | yes |
| SN10 [~] | Without directional mode and active mode the two sector lines disappear at once (the fade timer is never set in this version) | They fade out over 1 s | `Sonar.cs:965` | `ui/hud/machines/sonar.rs:965`–`969` | small | yes |

**Compared and equal:** default range 10 000 and clamp 0–100 000; passive power factor 0.1 for sonar and transducer; ping
speed 0.5 per second, 8 slots, slot swap and current-ping rules; loss of power stops new pings and clears the AI flag; sector
30° or 360°; range heard by monsters = range × state ÷ zoom between the target's minimum and maximum; transducer interval
0.5 s, data string, timeout 1 s; zoom 1–4, wheel ÷ 1000 on the slider; ring button ±15°; display border 0.2 and scale;
fade speed 0.5–2 by condition; distortion mirroring; blip size, two-sprite drawing, additive blending; point blips of
characters and items (offset, fade, scales 0.03 / 0.1, clamps 2 and 10, which items count); wall lines (cell depth 7, steps
350 / 3 and 250 / 150, facing test, order); the line routine (throttle 500, 150 px jitter, alpha steps, removal of weaker
blips); explosion and EMP blips; signal texts at 0 and 0.5; port strips and which ports show; docking view, zoom steps and
indicator; location, mission and submarine markers, rim factors, label fade, path distance cache (500 px, 1–5 s, 4–7 s);
handheld centre and "room only" rule for contacts.

**Not reached:** the look of the control box in pixels; the outline builder against `Submarine.HullVertices`; sonar status
effects other than the ping's own; multiplayer messages.

**Coverage:** `S/…/Sonar.cs`, `SonarTransducer.cs`, `C/…/Sonar.cs` in full. Ours: `sim/machines/sonar.rs`,
`sim/sonar_view.rs`, `world/level/sonar.rs`, `ui/hud/machines/sonar.rs` in full (tests partly); `view/machines.rs`,
`sim/machines/devices.rs`, `sim/ai/targets.rs`, `sim/docking/mod.rs` in part (sonar paths). `C/…/Steering.cs` by search only.

**Status (2026-12-22, package S3):** `[x]` = fixed in code and covered by a test; `[~]` = fixed in code, but without a test of its own or not in use yet. None was looked at in the game window. Also added: passive pings and creatures far away, which were missing too
(`machine-interfaces.md` §7.5). Tests: `hud/machines/sonar_ping.rs`, `tests/submarine_parity.rs`.

## 13. Supplies and item spawning

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| SU1 [~] | At round start in an outpost level the outpost's containers are filled from the preferred containers (199 entries with an amount name an outpost container). The synced stream is reseeded from the outpost's name, quality is 0 in friendly outposts, and items taken on earlier visits are removed again | The placer supports all this, but the campaign round calls it with the test-mode input and **no level**, so the outpost step never runs. Outpost cabinets hold only what the module files contain: nothing more to find or steal. The location's list of taken items is written and never applied | `S/GameSession/AutoItemPlacer.cs:45`–`54`, `:220`–`247` | `world/round/mod.rs:668`–`671`; the skipped step is `sim/supplies/mod.rs:492` | medium | yes |
| SU2 [~] | Same call: level difficulty filters the entries (4 with a minimum above 0, 4 with a maximum) and gives wreck, beacon, pirate and ruin loot its quality (weights by difficulty, capped by the biome) | Difficulty counts as 0 and quality is always 0. Visible once wrecks and beacons are loaded | `AutoItemPlacer.cs:258`–`270`; `S/Items/Components/Quality.cs:83` | `world/round/mod.rs:668`; `sim/supplies/placement.rs:298` | small | yes |
| SU3 [x] | Purchased goods go into crates that already stand in the cargo room, including crates on the shelves there (a contained item counts as being in its container's room), and in the cargo rooms of docked submarines of the same type | A crate inside any container is skipped, and only the main sub is searched. Since new crates are put on shelves, each delivery opens new crates beside half-empty ones | `S/GameSession/CargoManager.cs:617`, `:743`–`748`; `S/Items/Item.cs:2206` | `sim/supplies/cargo.rs:104`–`129`, `:132` | small | yes |
| SU4 [x] | A bought ID card (10 mk, all merchants) is initialised for its buyer: job and access tags | It stays blank and opens no door | `CargoManager.cs:819`–`878` | `world/store/campaign.rs:148` ("not modelled yet"); `sim/trade.rs:209` | small | yes |
| SU5 [~] | When a sub is bought in a campaign with more than one owned sub, it gets no start items and no supplies | The number of owned subs is fixed to 1, so a second sub would be filled again. Matters once the shipyard exists | `AutoItemPlacer.cs:20`–`22` | `sim/supplies/mod.rs:366` through `world/round/mod.rs:668` | small | partly: buying a sub does not exist yet |
| SU6 [x] | An item bought with immediate delivery is never put into a health interface or prosthesis slot by itself. After the inventory, only carried containers that show their contents are tried | All allowed slots are tried, and the first container of every carried item | `CargoManager.cs:780`–`824` | `sim/trade.rs:209`–`236`, `sim/interaction/api.rs:316` | small | partly: the automatic put uses every allowed slot (`sim/inventory/mod.rs:1235`); whether it replaces an intact limb and refuses hidden containers was not traced |
| SU7 [x] | A spawn into an inventory that refuses the item leaves it on the floor when the effect allows a full inventory (3 effects: growing eggs). An effect that spawns into "this" or a "contained" inventory looks for the first container that can take the item | The refused item is deleted. The first container is taken without a check | `S/Networking/EntitySpawner.cs:70`–`100`; `S/StatusEffects/StatusEffect.cs:3085`–`3172` | `sim/weapons/spawn.rs:249`, `:369`–`396`, `:469` | small | yes; rarely visible, because the egg frees its own slot first |
| SU8 [x] | Crates and goods appear on the real floor (a ray finds the floor structure when the room reaches below it), raised by half the unscaled sprite height | On the bottom of the room, raised by half the scaled height. In rooms that reach below their floor a crate starts inside or under it | `CargoManager.cs:880`–`906` | `sim/supplies/start_items.rs:350` (noted there as a deviation) | small | yes |

When SU1 is connected, two follow-ups need care: placed items take "may be stolen" and the module index from their container,
and containers from module files have no such record here (`sim/supplies/placement.rs:374`). Without it, items in
outposts that allow taking things would count as stolen, and taken items would never match.

**Compared and equal:** submarine order and flags of the three passes; pool filter (character inventories, non-interactable)
and shuffle; container-first and single lists by numeric id, each shuffled; one draw for the skip chance per prefab; filters for
campaign, non-campaign and PvP; probability and amount defaults; primary, then secondary list; probability, thalamus and amount
order with their synced draws; full, quality and fit checks; new containers join the pool; quality weights (0.15 and 0.35
offsets); start item set choice and fallback, multiplayer-only items, first primary container, crate reuse inside one pass,
crate fallback, shelf placement; unsynced draws for waypoint, room and x position; the "suitable container" order (priority,
primary, secondary, fallback); removals before spawns; purchase, sale, crate limit 100, balance checks per line.

**Not reached:** contained items that spawn with an item (checked only that they are queued); server events; radio teams of
placed Wi-Fi items (marked as a hook in `placement.rs:251`, effect in single player not checked).

**Coverage:** `AutoItemPlacer.cs`, `CargoManager.cs`, `StartItemSet.cs`, `S/…/EntitySpawner.cs` in full; `ItemPrefab.cs`
(preferred containers, price lookup) in part; `C/GameSession/CargoManager.cs` in full. Ours: `sim/supplies/*` and `sim/trade.rs`
in full; `sim/weapons/spawn.rs` in full; `content/prefabs/preferred.rs` in full without tests.

**Status (2026-12-22, package S3):** `[x]` = fixed in code and covered by a test; `[~]` = fixed in code, but without a test of its own or not in use yet. None was looked at in the game window. SU1, SU2, SU5 had been connected by the campaign work already (`world/round/mod.rs`); added here:
the module index and "may be taken" of an outpost's own cabinets (`tests/supplies.rs`).

## 14. Prices, reputation and world steps

| # | Original | Ours | Reference | Our code | Size | Confirmed |
|---|---|---|---|---|---|---|
| EC1 (**done**: `sim/difficulty.rs`, `world/round/mod.rs`) | World hostility shifts the difficulty that selects the event manager settings: low −15, medium 0, high +20, hellish +60 (clamped to 0–100) | Always 0. Easy campaigns get too many monster events, Hard and Abyssal ones too few | `S/GameSession/GameModes/CampaignSettings.cs:84`; `S/Events/EventManager.cs:415`–`424`; `Data/campaignsettings.xml` | `world/round/mod.rs:1338`–`1340`; the receiver works, `sim/events/round_start.rs:581` | small | yes |
| EC3 (**done** 2026-12-22: `Simulation::drop_stolen_goods`, test `stolen_goods_stay_in_the_outpost`) | At the end of a round in an outpost level, stolen items on crew members who are still inside the outpost are dropped and stay there | The character keeps them into the next round; only the reputation loss can apply | `S/GameSession/GameModes/CampaignMode.cs:1007`–`1035` | `world/campaign/round_end.rs:165`; `round-flow.md` §28 item 4 names the gap | small | yes |

**Settings checked.** Applied: preset start money, start item set, tutorial, radiation on or off, level difficulty multiplier,
world hostility for the first levels, maximum mission count, mission reward, experience reward, shop prices. Not applied: EC1.
Fuel, oxygen, repair failure and vitality factors are HANDOFF 0-m (`sim/difficulty.rs` appeared during this audit); husk warning,
pat-down and shipyard settings are named there as open.

**Compared and equal:** price parsing (defaults 1 and 5, cap 100, multiplier truncation, legacy names, sold-elsewhere rule,
lifetime limit, faction and reputation requirements); store lookup over joined keys; buy and sell formula order and minimum
price 1; reputation factor for both directions, merchant faction before location faction; affiliation rule; store defaults
(reputation 0.1 / 1.0 with the minimum's odd default, sell 0.3, special 0.5, requested 2 and 5, balance 5000, modifier ±5 %);
stock creation, +1 per step, removal of items no longer sold, balance +10 % per step, clear after 10 steps, specials after 3
steps and their weights, forced rebuild after a type change, lifetime stock, round-end stock update, save fields; which items can
be sold. World steps: one per 10 minutes, at least 1 on progress, at most 5; order of clearing, type changes, faction
recovery, automatic missions, current location, specials, radiation; type change probability, modifiers, proximity timers,
delays, cooldown, blocking rules, notices; furthest discovered location; killed characters; radiation step, outpost minimum, gate
unlocking. Reputation: metadata key, clamps, nearly-equal rule, per-round limit from the round start, NPC damage 0.025 up to 20,
theft 0.0025 × lowest price between 0.025 and 1, recovery, hostile threshold 0.2. Map effects of all transitions and the four
location metadata values.

**Not reached:** a line-by-line comparison of map generation (`Map.cs` generation part and `MapLocationTypeGenerator.cs`; an
existing test already matches a fresh original save in 138 locations and 209 connections); mission selection weights against
`Location.cs:1770`–`1840`; heal and mechanical costs (no windows yet); old-save fallbacks of the map loader.

**Coverage:** `PriceInfo.cs`, `Location.cs`, `LocationTypeChange.cs`, `LocationType.cs`, `LocationConnection.cs`, `Radiation.cs`,
`RadiationParams.cs`, `Factions.cs`, `Reputation.cs`, `CampaignSettings.cs` read in full; `Map.cs` read up to line 1900 of
2190; `CampaignMode.cs` in part. Ours in full: `world/store/{content,price,stock,sellable,campaign,trade,save,model}.rs`,
`world/campaign/{world_step,reputation,round_end,transition}.rs`, `world/map/{type_change,rules}.rs`; in part:
`world/map/content.rs`, `world/map/missions.rs`, `world/campaign/round_state.rs`, `world/round/mod.rs`,
`content/prefabs/price.rs`, `view/store.rs`. Not opened: `world/map/{generate,save,selection,automatic,round_list}.rs`.

## 15. Specs that are wrong or unclear

To be fixed before the code (AGENTS §8.1): `ragdoll.md` §12.1 step 7 and note 7 (G2); `animation.md` §1.5 (M12), §4.3 (M21), §7.2 (M23,
unclear), §9 step 1 (M3), assumption 13 (M7), §15 with assumption 23 (M10), §16.8 (M22); `ai-enemy.md` line 652 (N5, unclear).
One test holds a wrong rule: `warm_up_scene` in `crates/abyssal-sim/tests/reactor_engine_sonar.rs` (P10).

## 16. Not reached

- Bots' aiming and turret auto-operate (known as missing), latching geometry, circling and ranged attacks beyond the approach, pets.
- Sub-to-sub impacts, limbs pinned against the level, items in impacts (done with package P3); the joint and contact solver itself against
  Farseer: only the rules around it were compared, not `Libraries/Farseer Physics Engine 3.5`.
- Map generation line by line, mission destination weights, heal and mechanical prices, our map and round list files.
- Saves of running reactor, battery and linked sub values; network code of every system; the Home & Harbor DLC.
- Pixel positions of the power, pump, engine and sonar panels.
- Everything that needs the running game: strength of physics differences (G2, M1, M12, M33) and sounds.

## 17. Leftovers of phase 5, simulation (2026-12-22)

Tests for rows that had none: N4 `people_in_an_outpost_are_prey_in_outpost_levels_only`, N5 `a_monster_sticks_to_its_target`, N37
`a_creature_in_the_deep_rises` (`abyssal-sim/tests/enemy_ai.rs`), M30 `the_head_does_not_flip_to_the_other_limit`. O2 stays as
marked: the finding was wrong. The other rows marked [~] are in the code but have no test of their own yet.
Motion sensors see level walls and other submarines (S3's leftover), one call damages one ice wall (S1's leftover).

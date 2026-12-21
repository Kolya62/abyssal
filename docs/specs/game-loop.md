# Game loop and per-tick update order (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
advances the game world: the fixed-step main loop of the client and the dedicated
server, the order in which every subsystem is updated inside one tick, which updates
are throttled or culled, when status effects, power, signals, water and gas take effect,
which random number streams each subsystem draws from, and where network reading and
writing sit relative to the simulation. It is the reference for the order of systems in
`abyssal-sim` (`docs/ARCHITECTURE.md` §8.2); §11 lists what that schedule must change.

Detailed formulas are out of scope and belong to later specs (§14): electricity, water
flow, fire, afflictions, AI, animation, physics. This spec gives their **order**, their
**inputs from earlier steps** and the **time step** they use. Written in our own words;
no code copied. "Derived" = follows from reading the reference source; nothing here has
been traced in the running game yet (§13 says how).

Related: `submarine-format.md` (entity lists and their order after loading, entity ids),
`world-rendering.md` (draw side of interpolation, camera), `audio.md` (sound updates),
`docs/ARCHITECTURE.md` §3 (our threads), §8 (our simulation), §12 (networking).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`F/` = `Libraries/Farseer Physics Engine 3.5/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Timing.cs` (step, accumulator limit, interpolation factor)
- `C/GameMain.cs` (`Update`, `Draw`, pause rules, loading screen, physics settings)
- `V/GameMain.cs` (`Run` loop, sleep, slow-server warning, physics settings)
- `S/CoroutineManager.cs` (coroutine stepping, `DeltaTime`)
- `S/Screens/GameScreen.cs`, `C/Screens/GameScreen.cs` (`Update`, `UpdateProjSpecific`)
- `S/GameSession/GameSession.cs`, `C/GameSession/GameSession.cs` (`Update`)
- `S/GameSession/GameModes/GameMode.cs`, `S/GameSession/CrewManager.cs` (`Update`)
- `S/Events/EventManager.cs` (`Update`, its own generator, client early-out)
- `S/Map/MapEntity.cs`, `C/Map/MapEntity.cs` (`UpdateAll`, `UpdateAllProjSpecific`)
- `S/Map/Hull.cs`, `C/Map/Hull.cs`, `V/Map/Hull.cs` (`Update`, wave step, network status)
- `S/Map/Gap.cs` (`Update`, update interval, room-to-room / room-to-outside, oxygen)
- `S/Map/Structure.cs` (`Update`)
- `S/Map/FireSource.cs` (`UpdateAll`, spreading)
- `S/Map/Submarine.cs`, `S/Map/SubmarineBody.cs` (`Update`, `SetPrevTransform`)
- `S/Map/Levels/Level.cs`, `S/Map/Levels/LevelObjects/LevelObjectManager.cs` (`Update`,
  synced seed resets)
- `S/Items/Item.cs` (`Update`, `IsActive`, `AddComponent`, condition setter,
  `UpdatePendingConditionUpdates`, `SendSignal`, delayed signals)
- `S/Items/Components/ItemComponent.cs` (`Update`, `UpdateBroken`)
- `S/Items/Components/Power/Powered.cs` (`UpdatePower`, `UpdateGrids`, grids, priorities)
- `S/Items/Components/Signal/RelayComponent.cs` (cross-grid example, signal forwarding)
- `S/Items/Components/Signal/Connection.cs` (`SendSignal`, `SendSignalIntoConnection`,
  changed power connections)
- `S/Items/Components/Signal/ArithmeticComponent.cs`,
  `S/Items/Components/Signal/BooleanOperatorComponent/BooleanOperatorComponent.cs`
  (per-tick output pattern of logic components)
- `S/Items/Components/Wearable.cs`, `S/Items/Components/Quality.cs` (synced draws)
- `S/StatusEffects/StatusEffect.cs`, `S/StatusEffects/DelayedEffect.cs` (`UpdateAll`,
  duration and delay lists, intervals), `C/StatusEffects/StatusEffect.cs`
- `S/Characters/Character.cs` (`UpdateAll`, `Update`, `UpdateAnimAll`,
  `UpdateAnimAllAfterPhysicsStep`, `DisabledByEvent`)
- `S/Characters/AICharacter.cs` (simple physics distances, AI update)
- `S/Characters/Params/CharacterParams.cs` (distance defaults)
- `S/Characters/Health/CharacterHealth.cs` (`Update`)
- `S/Characters/Animation/Ragdoll.cs` (`UpdateAll`, `UpdateRagdoll`),
  `S/Characters/Animation/HumanoidAnimController.cs` (CPR synced draw)
- `S/Physics/PhysicsBody.cs`, `C/Physics/PhysicsBody.cs` (active body list, smoothing,
  previous transform, draw position)
- `F/Dynamics/World.cs`, `F/Settings.cs` (one step, iteration counts, continuous physics)
- `S/Networking/EntitySpawner.cs` (spawn/remove queue)
- `V/Networking/GameServer.cs` (`Update`, write cadence, round seed),
  `C/Networking/GameClient.cs` (`Update`, write cadence, round seed),
  `S/Networking/NetworkMember.cs` (`UpdateInterval`), `S/Networking/ServerSettings.cs`
  (`TickRate`), `S/Networking/NetConfig.cs` (hull/condition intervals)
- `S/Utils/Rand.cs`, `S/Utils/MTRandom.cs`, `L/Extensions/RngExtensions.cs`,
  `S/Extensions/IEnumerableExtensions.cs` (random streams and helpers)
- `S/Map/Map/Map.cs`, `S/Map/Levels/LevelData.cs`, `S/Map/Outposts/OutpostGenerator.cs`,
  `S/GameSession/AutoItemPlacer.cs` (where the synced stream is reseeded)

## 1. Main loop

### 1.1 Constants

- Fixed update rate **60 Hz**; one step is **1/60 s** (double precision). All simulation
  code receives this step as its delta time, with the exceptions in §1.6.
- Accumulator limit **0.25 s**.
- The physics world uses gravity (0, −9.82) in simulation units, one velocity iteration
  and one position iteration per step, sleeping allowed, continuous collision detection
  off (§5.3). Both executables set this up the same way.

### 1.2 Client frame (MonoGame, variable frame rate)

The client runs MonoGame with its own fixed step disabled: the framework calls the
game's update once and then its draw once per frame, with the real elapsed time.

One frame:

1. Add the real elapsed frame time to the accumulator. If the accumulator now exceeds
   the limit, set it to exactly **one step** (the lost time is dropped; the game slows
   down instead of trying to catch up).
2. Run tasks queued for the main thread; update variable-rate input; set the listener
   gain (muted when the window is unfocused and the setting asks for it).
3. While the accumulator holds at least one step, run **one tick** (§1.3) and subtract
   one step.
4. If the game is not paused, set the interpolation factor **α = accumulator / step**
   (clamped to [0, 1]). While paused α keeps its last value.
5. Once per second, record the measured update rate (statistics only).
6. Draw (§1.5).

Consequences: at most 15 ticks run in one frame (0.25 s / step; floating-point rounding
may make the 15th tick fall into the next frame, UNVERIFIED and unimportant). A frame
that took longer than 0.25 s runs exactly one tick.

### 1.3 Client tick

In this order:

1. Total time += step; if not paused, unpaused total time += step.
2. Plugin pre-update hooks (the DLC plugin interface).
3. MonoGame components update; fixed-rate input update (key hits, mouse state for this
   tick); social overlay; plugin unload checks.
4. If the **loading screen** is open: the accumulator is reset to zero (so exactly one
   tick runs per frame and no backlog builds up during loading), sound and message boxes
   update, the network client updates. No world simulation.
5. Otherwise, if content has loaded:
   1. Pending connect command; music/sound player; global keys (Escape handling,
      overlays, pause menu toggling).
   2. Decide **pause** (§1.4).
   3. Build the GUI update list; debug console update.
   4. If not paused: **update the selected screen** with the step. In a round this is
      `GameScreen.Update` (§2). If paused during a running tutorial video, only the video
      and tutorial update; otherwise only the camera may move (free camera only when
      paused from the debug console).
   5. **Network client update** (§9): read incoming messages, apply them, send at its
      own rate.
   6. GUI update.
6. Coroutines step once (§1.6). Steam callbacks; task pool completions; sound manager.
7. Accumulator −= step; plugin post-update hooks.

### 1.4 Pausing (client)

The world is paused when any of: debug console open, debug pause, pause menu open,
settings menu open, tutorial content (video/objective popup) running in a tutorial
mode — **and** no multiplayer round is running. Independently, a game mode may request a
pause itself (campaign map screens in single player and in multiplayer campaign);
then the game is paused and the mode gets a "while paused" update instead. In release
builds, single player also opens the pause menu (and pauses) when the window loses
focus, if the setting asks for it and the current screen is a gameplay screen.

While paused: no screen update, so no simulation; total time still advances, unpaused
total time does not; coroutines still step and receive the normal step as their delta
time (so delayed signals and timed coroutines continue); α is frozen.

### 1.5 Drawing and interpolation (client)

- With a frame limit set and vsync off, the draw call sleeps in 1 ms slices until the
  frame has taken at least 1/limit seconds.
- The loading screen or the selected screen draws with the real frame time.
- Moving bodies store a **previous transform** once per tick (§2, step 9) before the
  physics step. Drawing places them at `previous + α × (current − previous)` plus the
  network correction offset; rotation interpolates along the shortest angle and snaps to
  the current value when the two differ by less than 0.02 rad. Submarines interpolate
  their position the same way. So the picture lags the simulation by up to one tick.

### 1.6 Coroutines and their delta time

Coroutines are stepped once per tick **after** the screen and network updates. Their
delta time is the step (it is the value passed in that tick; before the first tick it
is zero). A coroutine started during a tick first runs up to its first yield in the
coroutine stage of the **same** tick. Simulation code that reads the coroutine delta
time instead of its own argument (duration status effects, §3.6) therefore also sees
the step.

### 1.7 Dedicated server loop

A plain loop with a high-resolution stopwatch:

1. Add the real elapsed time since the last iteration to the accumulator; same 0.25 s
   limit and reset-to-one-step rule as the client.
2. Run main-thread tasks.
3. While the accumulator holds at least one step: plugin pre-update hooks; total time
   and unpaused total time += step (the server never pauses itself); debug console;
   **update the selected screen** unless the game mode requests a pause; **server network
   update** (§9; stop if the server shut down); Steam; task pool; coroutines (never
   paused); plugin post-update hooks; accumulator −= step.
4. Command-line refresh.
5. Sleep for half of the time left until the next step (rounded down to whole ms).
6. Every second, keep the update rate; after ten samples, if the average is below 98 % of
   60 during a round that has lasted more than 1 s, warn the console and every client
   with permissions ("running slowly").

Note the small difference: the client increments total time before the pre-update hooks,
the server after them.

## 2. One world tick (`GameScreen.Update`)

Shared code unless marked **[client]** or **[server]**. "Server" here also means single
player where the rule is "not a multiplayer client"; such rules are marked
**[authority]**.

1. **[client]** Light manager update.
2. Game time += step.
3. **Body smoothing**: every active physics body (enabled, not static; in the order they
   became active) decays its network position/rotation correction offsets. Then every
   character's main collider does the same if it is disabled or not static (so ragdolled
   characters keep a valid draw position).
4. Clear entity highlighting.
5. **Game session** (§2.1).
6. **[client]** Particle update.
7. **Level** (§2.2).
8. **[client]** HUD update of the controlled character's selected item (if it can still
   interact with it) and of each equipped item in its inventory.
9. **Characters** — `Character.UpdateAll` (§4.1, §4.2), including health, afflictions,
   input, interaction and AI decisions.
10. **Status effect lists** — `StatusEffect.UpdateAll` (§3.6): **[client]** looping-sound
    housekeeping, then delayed effects, then duration effects.
11. **[client]** Camera target (the view target, with offsets for open health/command/
    conversation windows and turret barrels), camera movement, local cursor.
12. **Previous transforms**: every loaded submarine stores its current position, and
    every active physics body stores its current position and rotation (§1.5).
13. **Map entities** — `MapEntity.UpdateAll` (§3): hulls, structures, gaps, power,
    pending condition messages, items, **[client]** sprite states, spawn/remove queue.
14. **Character animation** for every enabled, non-frozen character (§5.1).
15. **Ragdolls** (§5.1).
16. **Submarines**, each in load order (§5.2).
17. **Physics step**: one world step of exactly 1/60 s (§5.3).
18. **Post-step animation** for every enabled, non-frozen character.
19. **[client]** Fade-to-black state, release of inventory drag when the mouse button is
    up, speech bubbles.

On the server, steps 7 and 9 receive a stand-in camera; there is no particle, HUD,
light or camera work.

### 2.1 Game session

1. Round duration += step.
2. Event manager: on its first update it initialises all selected events. It updates
   the intensity on every machine (clients use it for music). **[authority]** Then it
   advances its own round timer, starts pending event sets when cooldown, intensity and
   conditions allow, updates active events, and may create new events from its own
   generator (§8.3).
3. Game mode: crew manager (order fade-outs and removals, bot conversations, ready
   check), mode-specific update, plugin game-mode hooks.
4. Missions, iterated **from last to first** (missions may finish and remove themselves).
5. **[client]** Tab menu, talent notification, lobby customisation widgets.

### 2.2 Level

Level objects (triggers update and choose the active property override; physics
bodies follow their trigger), extra walls (synced and unsynced; destructible walls),
**[server]** level wall and level object network events at their own intervals,
**[client]** background creatures (`level-creatures.md` §12.5), water scrolling, level
renderer.

## 3. Map entities (`MapEntity.UpdateAll`)

Fixed order inside the step:

1. **Hulls**, in hull list order (§3.1). **[client]** Then debug cheat input for hulls.
2. **Structures** (walls), in list order: only refresh the AI sight range of their AI
   target from the submarine's speed.
3. **Gaps**: first reset every gap's "water moved this tick" counter; then copy the gap
   list, **shuffle it** with a Fisher–Yates pass drawing from the **unsynced** generator
   (§8), and update the gaps in that shuffled order (§3.2). The shuffle prevents water
   from always draining through the first gap of a room.
4. **Power**: `Powered.UpdatePower` (§6.1).
5. **[server]** Flush pending item condition messages (§9.2).
6. **Items**, in item list order (§3.3).
7. **[client]** Sprite state updates (animated sprites, decorative sprites) of the
   entities visible in the current view (all map entities if visibility has not been
   computed yet).
8. **Spawn/remove queue** (§3.7).

List orders: every list appends on creation (hulls, gaps, structures, items, characters,
physics bodies, submarines), so after loading it is the load order of
`submarine-format.md`, and entities created later go to the end. Removal keeps the
relative order of the rest. Exception: a monster disabled by an event is removed from the
character list and appended again when the event spawns it.

### 3.1 Hull update

Formulas: `hull-water.md` §3.

1. Count down the "avoid staying" timer; ballast flora update (`ballast-flora.md` §5).
2. **[client]** Ease the drawn water surface toward the real level (factor 10 × step);
   as a multiplayer client, apply the latest server state when its delay has passed and
   send pending console-made changes every 0.2 s. **[server]** If any client (character
   or spectator position) is within 20 000 px, create hull status events when water
   changed by > 10 % of the volume, oxygen by > 5 points or the fire count changed, at
   most every 0.5 s, and at least every 5 s; decal and background-section events at
   most every 0.5 s.
3. Oxygen −= 0.3 × step (deterioration).
4. Fake (psychosis) fires: removed if the controlled character no longer has
   psychosis; then updated. Real fires updated, then overlapping fires merged
   (`FireSource.UpdateAll`; fire spreading uses the unsynced generator; fires go out
   only with authority).
5. Decals: update fade; **[authority]** remove decals that faded out or reached their
   lifetime.
6. AI target: sight range from submarine speed; sound range decays by 1000 per second.
7. If the hull is not flagged for water update, reset lethal pressure to 0 and stop.
   The flag is raised whenever water volume becomes positive.
8. Surface: ease toward the water level (factor 10 × step); a depth under 1 px counts as
   empty.
9. Waves: **per tick, not scaled by the step** — apply velocity, bounce at top and
   bottom, spring acceleration (stiffness 0.01, damping 0.02), two spreading passes
   (0.02). Then for each connected horizontal room-to-room gap that this hull is the
   **first** linked hull of, couple its last column with the other hull's first column
   (this writes into the other hull's wave arrays). Then apply the spread deltas.
10. If water is below the volume: lethal pressure drops by 10 × max((100 − water %)/10, 1)
    × step. If the hull is empty and the waves have settled (client: and the drawn
    surface reached the bottom), clear the water-update flag.

### 3.2 Gap update and throttling

Formulas and linking: `hull-water.md` §4–§8.

Each gap keeps a tick counter. Its **update interval** in ticks is chosen every tick:

- **1** if it links two hulls and exactly one of them has lethal pressure;
- otherwise **8** if its last flow force has squared length below 1;
- otherwise **1** if it links two hulls and the squared flow force exceeds 10;
- otherwise **4**.

The counter increments; if it is still below the interval the gap does nothing this tick
(its flow force and smoothed flow force keep their last values and keep pushing items
and characters). Otherwise the gap runs with **delta time = step × counter** and resets
the counter. Disabled gaps never update.

A running gap: refresh overlapping-gap data if dirty; clear its flow force; count down
the outside-collider raycast timer; rebuild the outside collider if it changed between
room-to-room and room-to-outside. If closed or unlinked, zero the smoothed force and stop.
Else equalise **oxygen** between its two hulls (limited to 30 000 × dt, blocked for
horizontal gaps whose water level is above the gap), then move **water** room-to-outside
or room-to-room (formulas: later spec; flows are proportional to dt and the force
written is normalised back to one step), clamp the force to ±500 per axis, smooth it
(immediate when the gap was just opened and the new force is larger, otherwise lerp
with 5 × dt), count down the opened timer, **[client]** emit particles.

Water moves are applied to the hull volumes **immediately**, so gaps later in the
shuffled order see the result of earlier ones.

### 3.3 Item update

An item is updated only while its **active flag** is set (and it is not disabled and not
queued for removal). There is **no distance-based culling** of items: every active item
in the whole world updates every tick. The flag is cleared by the item itself (step 9)
and set again by: a physics contact (collision callback), a component becoming active
or gaining reasons to update, being dropped/moved, spawning, an event enabling its
owner, and similar actions.

Steps:

1. Process impacts queued by collision callbacks during the previous physics step.
2. A dropped-stack owner pins the other stacked items to its own body.
3. AI target update if it needs one.
4. Status effects of type **Always**, then **OnContained** or **OnNotContained**
   (depending on whether it sits in an inventory; the owning character is passed when the
   inventory belongs to one).
5. **Components**, in the order of the item's **updateable component list**: prefab XML
   order of the component elements, then any additional components; a component is in
   the list while it is active, updates when inactive, has a parent component or has
   activity conditionals (it is appended again at the end when it regains a reason, so
   the order can change at run time). Per component:
   1. Re-evaluate activity conditionals (AND or OR) unless the parent it inherits from is
      inactive.
   2. **[client]** Sounds (Always sounds, loop updates, stop use sounds when not used).
   3. Clear the "used this tick" flags.
   4. If active or updating when inactive: if the item is broken (condition 0) and the
      component does not update when broken, run its broken update (clients stop the
      active sounds); else run its **update**. The default update applies the
      component's **OnActive** effects; powered components apply OnActive only when their
      voltage exceeds the minimum voltage or they consume no power (§6). **[client]**
      Active sounds start after 0.02 s of activity.
6. If the item was removed during its update, stop.
7. If it has an enabled body: when moving faster than 0.01 or its transform is dirty,
   refresh its hull and submarine from the body (and clamp the body speed to 64), and
   queue it for **removal** if it fell below the level's maximum entity depth outside any
   hull; network position update; in water: buoyancy and drag, then the hull's gap flow
   forces.
8. Water check (when there is a body or water-dependent effects): splash and slow-down
   on entering water from above; **InWater** / **NotInWater** effects while condition >
   0.
9. Deactivate the item if nothing needs it any more: no water check needed, no
   updateable components, no AI target needing updates, no Always / contained effects
   of the current kind, no enabled body.

The item list must not change while items update (the original throws). Items created or
removed during this phase go through the spawn/remove queue (§3.7), except removals the
code performs directly, which are bugs in the original.

### 3.4 Conditions

The condition setter stores the value clamped to [0, max]. When the unclamped new value
is nearly equal to the last recorded condition (relative tolerance 10⁻⁶, absolute when
one side is 0) the value stays stored but the bookkeeping below is skipped (no broken
transition, no network message, the recorded value is not advanced), so many tiny writes
still accumulate (`repair.md` §1.2 step 6). On reaching 0
from above it flags the item's power connections (and their recipients) as changed
(§6.2), plays the broken sound **[client]**, runs every component's broken handler and
applies **OnBroken** effects once. Rising above 0 again also flags the connections.
**[server]** Changes to the minimum or maximum, changes of more than 1 point, or a change
of the "full condition" state queue a condition message (§9.2).

### 3.5 Throttling summary

| What | Rule |
|---|---|
| Items | Active flag only; no distance or interval throttling in the loop. Some components keep their own timers (e.g. oxygen generators rebuild their vent list every 5 s — the random start offset is discarded at the first rebuild, `pumps-vents-oxygen.md` §5.3 — motion sensors with their configured interval, AI checks every 0.2 s). |
| Gaps | Every 1, 4 or 8 ticks by flow and pressure (§3.2), dt scaled. |
| Hulls | Water/wave part skipped while the hull is dry and settled. Server network events only near clients. |
| Characters | Disabled beyond the disable distance (default 25 000 px) from the sub/players, re-enabled within 90 % of it (§4.1). |
| Character physics | Simple physics (collider only) beyond 2000 px indoors / 10 000 px outdoors, off again within 90 % (§4.2). |
| Sprite states [client] | Only for visible entities. |
| Power | Every tick (an interval mechanism exists but is disabled). |
| Network writes | At the server tick rate, wall clock (§9). |

### 3.6 Status effect timing

- **Types per tick**: items apply Always, OnContained/OnNotContained (§3.3 step 4),
  OnActive (step 5), InWater/NotInWater (step 8). Characters apply Always, InWater/
  NotInWater and OnActive inside their own update (§4.2); limbs apply Always and
  OnActive in the ragdoll stage (§5.1). OnUse/OnSecondaryUse happen when a character uses an item (character
  stage) or when a signal arrives at a connection with effects (any stage, §6.3).
  OnBroken, OnSpawn, OnDamaged and similar fire at the moment of the event.
- **Immediate effects** (no duration) change properties, deal afflictions, spawn,
  explode, etc. at the moment they are applied, in whatever stage applied them.
- **Duration effects**: applying one runs its immediate actions (spawns, explosions,
  …) but **not** its property changes or afflictions; it adds an entry to the duration
  list instead (or, when not stackable and an identical entry exists for the same targets,
  only refreshes that entry's timer). The duration list is processed in step 10 of §2,
  **from last entry to first**: drop entries whose conditions fail (when conditions are
  checked every time) or whose targets are all gone; skip entries whose targets are all
  waiting for an event spawn; otherwise apply property changes (delta time = coroutine
  delta time), afflictions and affliction reductions (delta time = step), animations,
  client visuals; timer −= step; remove when the timer reaches 0. Consequence: a duration
  effect applied by an **item** (map entity stage, after step 10) first changes its
  targets in the **next** tick, while one applied by a **character** takes effect in the
  same tick.
- **Delayed effects**: queued when applied; processed in step 10 **before** the duration
  list, from last to first: timer delays count down by the step and run when ≤ 0 (the
  stored position keeps following the targets meanwhile if configured); "reach cursor"
  delays run when the entity has moved far enough. Running applies the effect (which may
  add a duration entry processed in the same pass).
- **Intervals**: an effect with an interval keeps a timer per applying entity; every
  attempted application counts it down by the delta time and the effect runs when it
  reaches 0, then restarts the timer. A randomised initial interval is drawn from a
  generator seeded with the **entity id** (so server and clients agree). Exact counting
  (the timer may be decremented twice on the application that fires) belongs to the
  status effect spec (UNVERIFIED in detail).

### 3.7 Spawn and remove queue

One FIFO queue holds spawn and remove requests together, in request order. It is
drained at the end of the map entity stage, **[authority]** only (clients spawn and
remove what the server tells them). A removal first sends the item's pending network
updates, creates a remove event (unless the id was already freed), removes the entity
and calls its callback. A spawn creates the entity (which takes the next free entity
id), creates a spawn event, calls its callback and tells the event manager. Requests
added while draining are processed in the same drain. So entities spawned during a
tick exist before that tick's physics step; their ids follow queue order (this matters
for id parity when Abyssal is the server).

## 4. Characters

### 4.1 Enabling and disabling **[authority]**

Before updating, the character list is scanned (AI characters only; remote players are
left to their client): the local player and living bots are always enabled; characters
flagged to stay enabled are enabled. Others:

- multiplayer server: distance to the closest player; beyond the character's disable
  distance (default 25 000 px) disable it (and queue dead enemy monsters for removal);
  below 90 % of it enable it;
- single player: the smaller of the squared distances to the main submarine and to the
  controlled character (or the camera when none); same thresholds and removal.

### 4.2 Per-character update

Characters update in list order. Each character, in this order: client-specific update;
chat volume and invisibility timers; targeting and knockback timers; (a multiplayer
client stops here for its own character until it is synced); despawn timer; stop if
disabled; disable and kill (pressure) below the level's maximum entity depth; **Always**
effects; move inventory items with the character when it moved; sight and sound ranges;
attackers; talents; stop if dead; network input; impact-damage timer; pressure (organ
damage and death in a high-pressure hull; implosion below crush depth **[authority]**,
a branch that never fires in 1.15.40.0, `character-health.md` §12.4);
**InWater/NotInWater** and **OnActive** effects; controlled-character work; oxygen;
health (afflictions update and expire, speed multipliers, damage reductions); stop if
incapacitated (forced stun, deselection); ragdolling decision (stop if ragdolled or
unable to move); **control** (input, item use and interaction, which apply OnUse
effects); remote player interaction; forced deselection.

AI characters then (after the shared part): pet behaviour; simple-physics choice:
beyond 2000 px (indoors) or 10 000 px (outdoors) from the closest player (server) or from
the controlled character or camera (client) the ragdoll is reduced to its collider, and
restored within 90 % of the distance; on clients an on-screen character is never
simplified; an off-screen distance parameter (off by default) can override this. Then,
**[authority]**, unless controlled: **AI decision update**. AI controllers run their own
internal timers (e.g. target updates every 1 s, enemy checks every 0.2 s); details belong
to the AI spec.

So AI decisions are **interleaved** with other characters' updates, not a separate pass,
and they run before items, power, water and physics of the same tick.

## 5. Physics in the tick

### 5.1 Before the step

1. Previous transforms are stored before the map entity stage (§2 step 12), so anything
   items do to bodies is part of the interpolated motion, while teleports done by
   characters earlier in the tick are not.
2. Character animation: every enabled, non-frozen character's animation controller
   computes limb targets and forces for this tick.
3. Ragdolls, in creation order: skip disabled, frozen or invalid ones; network position
   handling; collider/limb distance check; collision categories; hull detection (with
   teleport-out for characters that cannot enter subs); level barrier clamps; collider
   speed clamp; standing on floors and water surface; hull flow forces; water forces;
   limb updates (limb Always and OnActive effects).
4. Submarines, in load order: connected-sub refresh; layer position modifiers (the shake
   offset uses the unsynced generator); wreck AI and turret AI; below the maximum entity
   depth (world y < −1 000 000, level loaded, body enabled) the body is stopped and
   disabled, its crew killed and disabled, and this sub's update ends for the tick
   (`physics.md` §6.8.4); then the submarine body: process its queued impacts from the
   previous step in record order (level, structures, other subs, limbs — one queue,
   `physics.md` §6.8.6); clients apply server position; **[authority]** buoyancy, level
   edge barriers and currents, drag, dislodge, depth damage (`physics.md` §6.4.1,
   §6.8).

### 5.2 Collision callbacks

Contacts are reported during the world step. The game queues impacts (items, submarine
bodies) and handles them in the **next** tick's item or submarine update; items hit by a
contact are reactivated immediately.

### 5.3 The step

One call per tick with dt = exactly 1/60 s; no substeps. Inside: pending body/fixture
changes, new contacts, controllers, narrow phase, solver (1 velocity, 1 position
iteration, warm starting), no time-of-impact pass (continuous physics is off). Details:
the physics spec maintained alongside `ledger/physics.toml`.

### 5.4 After the step

Post-step animation for enabled, non-frozen characters (logic that needs the solved
positions).

## 6. Power and signals

### 6.1 Power solve (every tick, before items)

Skipped while the round is ending. Otherwise:

1. **Grid maintenance** (§6.2).
2. Reset every grid: clear its source groups, power = 0, load = 0.
3. For every powered component, in creation order: voltage −= step (decay for devices
   without a live grid); for its power input (unless input and output are the same
   connection): ask its current consumption; a non-negative value is its load (zero if
   powered by tinkering) and is added to the grid load; a negative value makes it a
   **source** of its grid; without a grid it is resolved alone. For each power output:
   the same, with power-transfer components (junction boxes, relays) storing the value
   as their transfer load and batteries keeping their own output value.
4. For every grid: process its source groups **by ascending priority** — default (0,
   status effects and extra loads), reactor (1), relay (3), battery (5). For each group,
   sum the minimum/maximum output of every powered component of every connection in the
   group given the grid load, then ask each for its actual output given the group range,
   the power already on the grid and the load, and add the total to the grid power.
5. Grid voltage = power / max(load, 10⁻¹⁰), capped at 1000, negative → 0.
6. Tell every powered component on every connection of the grid that the grid is
   resolved (devices store voltage, charge buffers, etc.).

Items then update with the voltages of this tick. Their consumption changes (turned on,
damaged) affect the **next** tick's solve.

Grid order: grids live in a hash map keyed by random ids from the **unsynced**
generator; iteration follows insertion order with reuse of freed slots (.NET dictionary
behaviour, UNVERIFIED: confirm with a trace). Order matters only for components that sit
on two grids. Settled by `power.md` §4.8 (registry slot order: `power.md` §2.5): relays
do **not** depend on it (both sides use the previous tick's buffer and the buffer update
is symmetric); power distributors and, slightly, batteries do.

### 6.2 When grids are rebuilt

Connections are flagged as changed when: a wire is connected or disconnected, a
connection is cleared, an item's condition reaches 0 or leaves 0, a power-transfer item
can or can no longer transfer, a docking port docks or undocks, or a powered component is
removed. At the start of each solve:

- if no grids exist (e.g. first tick of a round): clear all grid references, then for
  every powered component in creation order with condition > 0, flood-fill a new grid from
  its input (unless shared with an output) and from each output that has recipients and
  no grid yet;
- otherwise, for the changed connections only: delete their grids, then flood-fill new
  grids from each changed connection that still has no grid, has recipients and whose
  item has condition > 0.

The flood fill follows wire recipients that form a valid power link (both power, both
items intact, neither a power-transfer item that cannot transfer, and either one side is
a junction box or docking port or the two sides have opposite directions). A device alone
(no recipients) has no grid. The changed set is cleared after maintenance.

### 6.3 Signals

- Sending a signal is a **synchronous call chain**: the sending component (usually in
  its update, sometimes while receiving a signal) passes it to its connection, which
  calls every wire's other end; the receiving item's components get it at once (all
  components of that item, in component order, unless they ignore signals), and
  connection status effects (OnUse) apply when the value is not "0". A receiver that
  forwards immediately (e.g. a relay passing its signal input to its output) extends the
  chain within the same call.
- So a signal reaches its receivers **in the same tick**, during the sender's update.
  Whether a receiver **acts** on it in the same tick depends on the receiver: most logic
  components only store the input and emit their output in their own update. If the
  receiver comes later in the item list it emits in the same tick; if earlier, in the
  next tick. Signal latency through a circuit therefore depends on item list order.
- Loop protection: each pass through an item counts a step. After 5 steps, a signal is
  dropped if it was already sent to the same connection more than twice in the current
  chain. After 10 steps its count resets and it is **deferred**: unless an identical
  signal is already waiting for that connection, a coroutine is started that sends it
  one tick later — it yields once in the coroutine stage of the current tick and is
  delivered in the coroutine stage of the **next** tick, i.e. after the screen and
  network updates, outside the world tick.
- Wires: a wire removed while its connection is iterating is removed after the
  iteration.

## 7. Water and gas: order and time step

Per tick, in order:

1. Characters consume hull oxygen in their update (§4.2).
2. Status effect lists may change hull values (§3.6).
3. Hulls: oxygen deterioration, fires, waves, pressure decay (§3.1), step = 1/60 s.
4. Gaps in shuffled order: oxygen equalisation and water flow, dt = step × ticks since the
   gap's last run (§3.2). Hull volumes change immediately.
5. Items: pumps, oxygen generators/vents, water detectors and so on read and change the
   hulls after the gaps, dt = step.
6. Item and character bodies feel the gap flow forces (item update, ragdoll stage).

Detailed flow and pressure formulas: `hull-water.md`. Constants seen here:
oxygen deterioration 0.3/s, oxygen distribution 30 000/s, maximum compression 1.05,
pressure build-up 15, pressure drop 10, maximum gap force 500, wave column width 32.

## 8. Random numbers

### 8.1 Streams

- **Unsynced**: one process-wide .NET `Random` with an unpredictable seed (it can be
  reseeded locally). Default for all helpers. Used per tick by: the gap shuffle, grid
  ids, fire spreading, submarine layer shake, monster event spawn details, particles and
  most component randomness. Its values differ between machines; nothing synchronises
  them. Abyssal may use any generator here.
- **Server-and-client**: a Mersenne-Twister generator (the game's own implementation)
  shared by name, reseeded at defined points so both sides produce the same sequence
  during **generation**. Reseeded with: the round seed (server: the current
  millisecond of the clock at round start, sent to clients), the map seed, the level
  seed (several times during level generation, plus per-step resets from a level hash),
  the level object seed, outpost generation, the submarine name (automatic item
  placement), character names. Values in the float helpers come from `NextDouble`;
  integers from `Next`. Bit-exact reproduction is compatibility-critical for generation
  (`ARCHITECTURE.md` §8.3) and belongs to the RNG/level specs.
- **Client-only** [client]: a second Mersenne-Twister generator, reseeded together with
  the synced one, for visuals that clients want to agree on without the server
  (background creatures, some level visuals).
- There is no separate "server" stream. A thread check reports synced draws from a
  thread other than the one registered during campaign loading.

### 8.2 Synced draws that happen during a round

These consume the server-and-client stream outside generation, so its state drifts
apart between machines after the round has started: CPR revive chance (authority only),
malfunction event target choice, mission setup and cargo/character spawning, event
set selection, waypoint choice when requested synced, item quality of spawned items,
character names, and **every construction of a wearable component** (it picks a sprite
variant). The last one also means: during generation, the **number and order of items
with a wearable component created** shifts every later synced value. Abyssal must create
such items in the original order during generation, or level/outpost parity breaks.
No per-tick simulation step relies on the synced stream staying aligned between server
and clients; results reach clients through network messages.

### 8.3 Dedicated generators

- Event manager: its own Mersenne-Twister seeded with the level seed hash XOR the hashes
  of the level's event history; used when choosing events at round start and when event
  sets restart during the round (authority only).
- Per-entity seeded generators: randomised initial status effect intervals (seeded with
  the entity id), item body density between min and max (a .NET `Random` seeded with the
  item id: the legacy seeded .NET algorithm, described in `random.md` §5), hidden container conversion during sub loading
  (seeded with the submarine name hash, `submarine-format.md`).

## 9. Networking inside the loop

### 9.1 Order

- **Client**: the world tick (§2) runs first; then the network client update reads all
  incoming messages and applies them (positions go into buffers consumed by later
  ticks' character, item and submarine updates), and sends its own update when its
  timer allows. Hull states are applied inside the hull update after a delay.
- **Server**: the world tick runs first; then the server update: file transfers, karma,
  ping, voice relay, respawn manager, entity event manager, disconnected-character
  handling (from the last character to the first), AFK kicks, then the **peer update
  reads incoming client messages** (inputs are therefore applied by the next tick), then,
  if the write timer has expired, it writes one message per client and updates health
  update timers.
- Write cadence on both sides: every `1000 / TickRate` ms of **wall-clock** time
  (clamped to 1–500 ms; default tick rate 20 → every 50 ms), not every N ticks.

### 9.2 Event sources in the tick

Entity events created during the tick (hull status, item status and condition, level
objects, spawns and removals, …) are queued and go out with the next write. Item
condition messages wait in a pending list and are sent when their 0.15 s timer expires,
checked in the map entity stage (§3 step 5), or at once when the item is removed.

## 10. Errors and edge cases

- An exception from an item update is rethrown with the item's name (the round
  crashes); other update errors are not caught in the loop. Abyssal reports and isolates
  such errors instead of crashing (`AGENTS.md` §3), but must not change the order.
- Changing an entity list while it is iterated is an error in the original; the
  spawn/remove queue, the "remove after iteration" wire list and the delayed-signal
  coroutine exist for that reason.
- A world step started while the physics world is locked reports an error and skips the
  step.
- The first tick after loading: grids are built from scratch, previous transforms equal
  current ones (bodies are created at rest), gap counters start at 0, so every gap's
  first run happens after 1, 4 or 8 ticks.

## 11. Comparison with our planned schedule (`ARCHITECTURE.md` §8.2)

Planned: input/network → scripting → AI → items and components → power and signals →
physics → water/gas → afflictions and status effects → spawn/despawn → network write →
extract.

Mismatches:

1. **Session, events, missions and level** have no phase; they run first, before
   characters (§2 steps 5–7).
2. **AI is not a separate phase**: each AI decision runs inside its character's update,
   after that character's health and control and before the next character (§4.2).
   Splitting it out changes what other characters see (e.g. orders, targets). A separate
   phase is acceptable only if it reads state that no earlier character changes in the
   same tick, which is not generally true.
3. **Afflictions** are part of the character update (before items), not a late phase.
4. **Status effect lists** (delayed, then duration) run after characters and **before**
   items, power, water and physics; planned phase 8 is after physics.
5. **Water and gas come before power and items**, and long before physics; planned
   phase 7 is after physics.
6. **Power is solved before items**, using the consumption left by the previous tick;
   items then read this tick's voltage. Planned order is items → power.
7. **Signals are not a phase**: they propagate synchronously during the sender's update,
   with item list order deciding one-tick latencies, and deferral to the coroutine stage
   of the next tick after 10 steps (§6.3). A queued signal system must deliver depth-first
   in call order and let receivers react before the next item updates.
8. **Spawn/despawn happens before physics** (end of the map entity stage), so new
   entities take part in the same tick's step; planned phase 9 is after physics.
9. **Physics is a sequence**: animation → ragdolls → submarine bodies → one world step →
   post-step animation; collision impacts are handled in the next tick. The planned single
   phase needs these sub-steps.
10. **Previous-transform capture** for interpolation is a distinct point (before map
    entities), not the extract at the end. Extract must keep both previous and current
    transforms with that capture point, or the picture will differ (teleports).
11. **Network**: incoming messages are applied after the tick (equivalent to the start of
    the next tick only if nothing runs between them — the coroutine stage does), and writes
    happen at the server tick rate on wall-clock time, not every tick.
12. **Deferred work stage**: coroutines (delayed signals, timed actions) run after the
    network update and outside the world tick; the plan has no such stage.
13. **Parallelism claims** in §8.2 need narrowing:
    - per-hull water flow: gaps run sequentially in a shuffled order and each changes two
      hulls immediately; hull wave coupling writes into the neighbour hull. Only the
      parts that touch one hull (oxygen deterioration, surface easing, decals) are
      independent;
    - per-grid power: grids are independent except components on two grids (relays,
      §6.1), whose result depends on grid order;
    - per-character AI and afflictions: they read and write shared state (hull oxygen,
      orders, other characters, item reservations) in list order; parallel execution
      changes results unless proven independent;
    - physics islands: unaffected by this spec (see physics spec).

Suggested order for the rewrite of §8.2 (to be done with an ADR or an edit of
`ARCHITECTURE.md`; this spec does not change it):

1. Apply received network messages; scripting pre-update hooks.
2. Body correction smoothing.
3. Session: round timer, events, game mode and crew, missions.
4. Level objects and walls.
5. Characters, sequential in list order: enable/disable, update (health, control, use),
   AI decision.
6. Delayed status effects, then duration status effects.
7. Capture previous transforms.
8. Map entities: hulls → structures → gaps (shuffled, throttled) → power (maintenance +
   solve) → condition message flush → items in list order with synchronous signals →
   spawn/remove queue.
9. Pre-physics: character animation → ragdolls → submarine bodies.
10. Physics step.
11. Post-step animation.
12. Network write (wall-clock rate); deferred work (delayed signals, timers); scripting
    post-update hooks; extract.

## 12. What Abyssal must reproduce exactly vs. may change

- Must: the order of §2 and §3 (it changes results: flows, signal latency, effect
  timing); fixed 60 Hz step; gap intervals and dt scaling; tick-based (not time-based)
  wave stepping; power solve before items; spawn queue order (entity ids); synced RNG
  consumption during generation (§8.2); network write rate.
- May: the accumulator limit behaviour on a slow machine (ours runs the simulation on
  its own thread, `ARCHITECTURE.md` §3; we keep the same "drop time beyond 0.25 s" rule
  so the game slows down the same way); the unsynced generator; client-only visual
  ordering (particles, lights, sprite states) as long as the picture matches.

## 13. Test plan

Unit tests (hand-written fixtures, `abyssal-sim`):

1. Loop: frame times 1/144, 1/30, 0.3 s → number of ticks (0/1 per frame at 144 Hz with
   leftover, 2 at 30 Hz, 1 after a 0.3 s stall) and α values.
2. Schedule trace: a test world with one hull pair, one gap, one powered light, one
   signal chain and one character records the system order of the first 3 ticks; it must
   equal §2/§3 (snapshot test).
3. Gap throttling: flow force below 1 → runs on ticks 8, 16, … with dt 8/60; pressure
   imbalance → every tick; switch from interval 8 to 1 mid-count → runs at once with the
   accumulated dt.
4. Power: a reactor and a lamp; turning the lamp on changes the grid load in the next
   tick, and the lamp's OnActive effect runs in the tick where the voltage first exceeds
   the minimum; grid rebuild only when a connection changes; priority order of source
   groups.
5. Signals: two logic components wired A → B with B before or after A in the item list
   → output latency 1 or 0 ticks; a loop of 11 forwarding steps is deferred to the next
   tick's deferred stage; duplicate suppression after 5 steps.
6. Status effects: duration effect from an item changes its target on the next tick,
   from a character on the same tick; delayed before duration; interval with randomised
   start depends only on the entity id.
7. Spawn queue: spawn/remove interleaving keeps request order; requests added while
   draining run in the same drain; spawned item exists in the same tick's physics step.

Parity traces (`crates/abyssal-parity`, `#[ignore]`, need `ABYSSAL_GAME_DIR`):

- **Update-order trace**: `tools/parity-probe` loads the original assemblies, starts a
  single-player test round with a small vanilla sub, and records a trace of the first
  N = 120 ticks by wrapping the subsystem entry points named in §2/§3 (Harmony-style
  method hooks in the probe process; observation only, nothing shipped). Each record:
  tick number, subsystem, entity id. Compare the sequence with Abyssal's schedule trace.
  This settles the UNVERIFIED grid order (§6.1), confirms list orders and the first-run
  ticks of gaps.
- **Water trace**: per tick, every hull's water volume, oxygen and lethal pressure, and
  every gap's run/skip and dt, for a breached hull scenario (open a hole via a console
  command at tick 10). Tolerances per field; the gap shuffle uses the unsynced generator,
  so compare aggregated per-tick totals and run/skip patterns, or seed the unsynced
  generator in the probe to compare exactly.
- **Power trace**: per tick voltage of every grid and power of every source for a vanilla
  sub with a reactor turned on at tick 5 and a relay chain.
- **Signal latency trace**: a hand-built sub (written by us, `.xml`) with chained logic
  components in both list orders.
- **Synced RNG**: after generating a level and an outpost for a fixed seed, the next 10
  values of the synced stream must match (catches wearable-count drift, §8.2).

## 14. Later specs this one depends on

- Electricity: consumption, min/max output and output of reactors, relays, batteries,
  junction boxes; overvoltage; grid order rule (§6.1).
- Water and pressure: written, `hull-water.md` (flow forces on bodies: ragdoll/item specs).
- Fire: growth, damage, spreading, extinguishing, merging.
- Status effects and conditionals: full rules of application, targets, intervals,
  stacking, delays.
- Characters: health and afflictions, oxygen, pressure, control and interaction.
- AI: human and enemy controllers, objectives, timers.
- Animation and ragdolls; physics (Farseer behaviour, `ledger/physics.toml`).
- RNG: the Mersenne-Twister variant, .NET seeded `Random`, helper semantics
  (`Range`, `Int`, `GetRandom`, weighted selection).
- Networking: entity events, position updates, write contents.

## Open questions / UNVERIFIED

- Grid iteration order after partial rebuilds (§6.1): rule in `power.md` §2.5, §4.8;
  confirm with the power trace.
- Whether the 15th catch-up tick runs at exactly 0.25 s of backlog (§1.2): irrelevant
  for behaviour; no test needed beyond curiosity.
- Seeded .NET `Random` algorithm for item density (§8.3): check the .NET 8 runtime source
  (the seeded constructor keeps the legacy subtractive generator) and compare a few
  values in the probe.
- Exact interval counting of status effects (§3.6): status effect spec.
- Whether the shipped 1.15.40.0 build differs from the reference commit in any of these
  loops: compare the update-order trace with this spec.

Abyssal (2026-12-20): `TickSet::Items` is one exclusive loop over items in list order with every component per item and synchronous signals (`crates/abyssal-sim/src/sim/items.rs`); deferred signals run in `TickSet::Deferred`, and a deferral made inside the deferred stage yields immediately (`signals.md` status).

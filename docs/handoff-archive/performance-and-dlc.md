# HANDOFF archive: performance and the Home & Harbor DLC (2026-12-22 – 2026-12-24)

Moved here unchanged from `HANDOFF.md` on 2026-12-25 (state of the commits up to `8d9badc` and the work
after it). "Now", "not yet", "uncommitted" and test counts mean the time of writing. What was still open is
listed in the live [`HANDOFF.md`](../../HANDOFF.md).

## State

**The Home & Harbor DLC is done in code (2026-12-24)**: a player's own outpost (found or taken over, built from modules, furnished from
catalogs), its resources, people, workstations, research, animals, shop and world steps, the singularity reactor and the other devices, travel
by shortcuts, the DLC's event actions and ending, saves in both directions. Accepted by tests and test pictures, **not yet played**: 0-t has
the list of what to watch.

## Steps

0-v. **Optimizations without loss of picture (user asked for ideas 2026-12-22)**. **Order (user, 2026-12-22 night)**: first
   points 19–24 of 0-x, then every optimization of this item except PGO (phase 9); measure and build only while the user does
   not play. Facts: recording and submitting a frame
   takes 1 to 4 ms even in Ridge and Great Sea; the simulation tick (one thread, budget 16.7 ms) takes about 6 ms in a full
   level, with ticks of 17 to 24 ms in event journeys (measured while others compiled). So the simulation comes first.
   The user's own game, campaign start at an outpost, release, 2026-12-22 19:24 (frame limit 300, no vsync): thread `client`
   99 % of a core (simulation and interface share it, so a long tick also holds up the interface: check whether it is
   saturated or waits actively), `render` 59 %, everything else below 6 %; graphics card 98 % at its 60 W limit, 2.1 GB of
   its memory; 2.1 GB of memory, 2.5 GB at most.
   **Started 2026-12-22 (user: "do the optimization, the DLC, small fixes", in this order).** Measured again in an outpost,
   21 minutes in: `client` 99 %, `render` 68 %, card 64-87 %, 2.4 GB. The client thread does not spin: it sleeps when a frame
   is done early (`viewer.rs`, end of the loop). The user's settings (no vsync, limit 300) ask it for 300 interface updates
   a second, and `sim.snapshot()`, which copies the whole drawn world, is called several times in each for one list.
   **How to measure**: CPU per cent at a frame limit is worthless (the processor changes its clock with the load). Count new
   frames at full speed: `RUST_LOG=abyssal::pace=debug` logs them every 5 s; vsync off, limit 2000, Dugong at a generated
   outpost (`play --sub Dugong --reactor-on --outpost 7 --seed 1 --supplies-seed 1 --biome coldcavernsoutpost`). `samply` needs
   `perf_event_paranoid` 1 (the user's password); without it: `gdb` starts the game and samples the thread `client`.
   Results (same build flags): commit `564c346` **98 frames/s**; steps 1 to 3 **216 frames/s**:
   1. Precise queries instead of whole snapshots (`Simulation::hull_snapshots`, `wall_snapshots`, `drawn_characters`, ...);
      a snapshot of the characters no longer gathers all rooms and gaps (`Env::submarines`).
   2. `crew.rs`: order targets are looked for only when the command interface is or can be opened. `items/mod.rs`: item
      states, wires and lights are read once per tick, not per frame (`FrameInputs::fresh`).
   3. Tick: no copies of the holdable, projectile and conditional definitions of every item in every tick.
   4. Texture lookup without allocation (`texture_ids`, `sprite_of`), closed tab menu reads the crew four times a second:
      **250 to 300 frames/s** (2872 ordinary tests pass; the picture is the same but for the walking bot).
   The biome is drawn at random in this mode and changes the speed: give the run `--biome coldcavernsoutpost`.
   The simulation's tests with the game's files pass on this state (161, 2026-12-22 23:15). In the user's own game: 129 to
   328 new frames per second, median 170.
   **Night of 2026-12-23** (same scene; frames *shown* per second, `render:` in the log, not frames made): commit `7f2211b`'s
   code about **243**, now **315 to 330**; the client makes a frame in 1 ms instead of 3.4, renderer thread 65 % to 53 %.
   5. `abyssal_core::collections::{HashMap, HashSet}`: `rustc-hash` everywhere (new maps: `HashMap::default()`). A tick 9 %
      faster. The order of iteration is fixed now, nothing may depend on it.
   6. Tick: no strings and copies per component (`ComponentEffects::wearable`), armour only when what is worn changes
      (`armour.rs` `WornBefore`), no scan for connection effects where there are none. Humpback with crew and monsters
      2.65 ms to about 2.4 ms; `ai_install` `a_full_crew_and_monsters_keep_the_pace` prints a digest of the world: equal.
   7. Frames between two ticks reuse what the tick decided: item, door and wire sprites (`items/mod.rs` `Drawn`), labels,
      lights, doors, shots, descriptions of inventory items, who hears whom. One character is asked for alone
      (`snapshot_one`, `character_brief`).
   8. `scene_list.rs`: only the scene sprites the camera can see go to the graphics card, neighbours merge. Not a pixel
      differs (`level_gpu` `leaving_out_unseen_sprites_changes_no_pixel`).
   9. `logging.rs`: `log` records of the graphics library stop at the shown level (they took 19 % of the renderer thread).
   10. Without a frame limit the client begins a frame when the renderer took the last one (`pacing.rs`).
   Tools: `RUST_LOG=abyssal::gpu_times=debug` gives the time of each pass on the card (`gpu_times.rs`): 1.87 ms a frame in this
   scene (background 0.51, scene 0.39, light map 0.32, final 0.26, back structures 0.19). `LD_PRELOAD` sampler with 1000 stacks
   per second and thread names: scratch `bench/tick/samp2.c`, `gprof.py`, `gsym.py` (needs `force-frame-pointers`).
   The real release build (fat LTO) shows **370 frames/s** in this scene, client 60 %, renderer 53 %, card 90 %: the card is the
   limit now. From the start of the program to the first world frame 3.1 s (1.0 opening the card, 0.36 pipelines, 0.44 textures).
   Checked on this state (2026-12-23 01:24): fmt, clippy, licence, 2882 ordinary tests, 163 simulation and 65 client tests with
   the game's files. Points 19–25 of 0-x are in the same commit.
   **Early morning of 2026-12-23: the rest of this item** (user: "all optimizations but PGO"). Same scene, same flags,
   nothing else running: **about 325 to 400-410 frames/s**, graphics card 1.68 to 1.44 ms a frame, tick of the hurried
   journey 7.4 to 5.6-5.8 ms (`a_hurried_journey_keeps_the_pace` prints a digest of the world: unchanged), private and shared
   memory together **2198 to 904 MB, peak 2616 to 1114**; the card 2085 to 1829 MB, with texture compression 1061.
   11. Card: what an opaque back wall covers is not shaded (`world/cover.rs`), dark and off-screen lights and the unneeded
      water copy are left out.
   12. Tick: `sim/having.rs` picks the items with a component in one look; the power net is taken out of the world only for
      the parts that use it; rooms are looked at in the physics step only when somebody outside touches a hull (`env.rs`
      `Outside`); motion sensors no longer make a full snapshot of everybody.
   13. Long ticks: `EntityIds` remembers up to where all ids are taken. Each creature and each breach walked through
      thousands: 80 ms of the first tick, 20 ms of a crash. (Measured before the fix: 214 and 60 ms at most in a level with
      monsters, 5 to 19 otherwise.)
   14. View: items are read on three threads of the view's own after a tick (`items/mod.rs` `refresh`); one snapshot of the
      characters per frame instead of eight.
   15. Memory, by size: the blueprint of the status monitor kept 259 MiB of decoded pictures (now baked in the background
      when a monitor is opened, ADR 0027 §4); mimalloc kept what sleeping threads had freed (`memory.rs`, ADR 0024: the
      **only `unsafe`** of ours, three calls of mimalloc's own functions); glyph pages two times and four bytes a pixel (160
      MiB); trees of all outpost modules (170 MiB, now the packed files, `SubFile::pack`); sounds as `f32` (now `i16`);
      about 15 copies of the game's texts (`TextLibrary`); every music file that ever played; textures of the last round.
   16. Sounds decoded in one round serve the next (`KeptSounds`). The launcher's "frames in flight" did nothing, now it does.
   17. Building a level: the mass of a static body was added up again for each of its thousands of fixtures (88 % of the
      time). Kept as a running sum, bit for bit the same (`World::add_mass`): from the start of the program to the first
      picture 3.4 s instead of about 6, and 2.9 instead of 4.6 (`--level seed1`, `seed2`).
   18. Path search with a heap instead of a look through all nodes for each step; same paths
      (`the_heap_finds_what_a_full_look_finds`).
   19. One copy of a picture on the card for the scene, the characters and the interface (`shared.rs`, ADR 0023 §2): 2085 to
      1829 MB without texture compression.
   20. Loading: texts of all languages in parallel, no copies of the module trees, parsed files freed in the background.
   **The rest of the list, measured (user, 2026-12-23: "all of it, but PGO")**, dropped where the numbers show no gain:
   - Level generation on several threads: the generation itself takes about 100 ms after point 17.
   - Physics islands in parallel: the solver is 0.7 % of a tick (0.05 ms); waking threads costs more.
   - Cache and budget for paths: 0.15 % of a tick. Spatial grid: looking for things nearby is 0.05 %.
   - Cache of parsed XML: all XML takes 235 ms of processor time, about 20 ms on twelve threads, of 3 s.
   - Texture arrays (all sprite textures in one binding): written whole, the picture identical to the pixel, frames the same
     (408 against 410) and recording slower (0.31 against 0.28 ms, in a level 0.42 against 0.28): wgpu goes through all
     bound textures again. An earlier test with one white texture had promised 22 %; that was cheaper sampling.
   - Finishing the command buffers on a second thread: 353 against 350 frames/s, more processor time.
   - Smaller GUI atlases: not made smaller; point 19 saves more.
   Already there: BC7 on by default, saves written on their own thread.
   **Second pass (user, 2026-12-23: graphics memory of the interface, heavy scenes, the card by pass, compressed pictures of
   the interface if it does not catch the eye; then the DLC, 0-t).** The user works in another session at
   the same time: build with 4 threads at `nice 19`.
   21. The card's memory is taken in blocks of 32 MiB, not 128-256: at an outpost with compression 1061 to 789 MiB on the card,
       main memory about 900 to 770 (ADR 0023 §2).
   22. Glyph pages take two bytes a pixel; the menu's large pictures leave the card in a round (ADR 0027 §2-3); the interface
       shares the world's textures also when these have mipmaps, and is compressed with the same setting (ADR 0023 §4).
   23. Heavy scenes, scratch `bench/heavy.py` (console commands through `--step`), Berilia in a level with two outposts and two
       wrecks at difficulty 80: with 7-13 crew only 10-30 frames/s, with 32 monsters 7. Every bot looked for broken devices in
       every hull it sees by asking each of all items for its hull (13 % of the thread): now the broken ones first
       (`broken_devices`). `item_hull` uses the kept rectangles; `having.rs` keeps the items sorted by kind while the list of
       items stays (`ItemKinds`; compared with a full look in debug builds); level objects are read into last tick's lists.
       Longest tick 49 to 16 ms; frames with the crew about 22 to 38, with monsters 7 to 20-40.
       What is left is flat: a tick there is 8-10 ms, more than half the walk over all items (signals 15 %, effects 12 %,
       lights 7 %, conditionals 6 % of it), plus 2-3 ms of sounds and views, plus 4-6 ms for the frame after a tick. More would
       need the simulation on a thread of its own beside the frame's (now both on `client`): a large change, the user decides.
   24. The card by pass, usual scene 1.2 ms a frame: light map 0.26, final 0.25, background 0.17, scene 0.16, post 0.14, back
       structures 0.11, the rest under 0.05 each. Nothing stands out. (In heavy scenes it shows 6-8 ms: with so few frames it
       probably lowers its clock; not checked.)
   25. Result in the usual scene, the user's settings (compression, mipmaps), before to after the second pass: card 1061 to
       565 MiB, main memory 920 to about 790 MiB, frames the same. The compressed copies are made at the first start.
   Checked after the second pass (2026-12-23): fmt, clippy, licence, i18n, 2903 ordinary tests, all 381 with the game's files (with
   `abyssal-sim` checking `ItemKinds` against a full look), 31 on the graphics card.
   Checked before the second pass (2026-12-23): fmt, clippy, licence, i18n, 2898 ordinary tests, all 370 tests with the game's files, 28
   on the graphics card.
   Longest ticks in levels with monsters: first tick 94 to 39 ms and 214 to 83 ms, a crash 60 to 31 ms.
   Tools, scratch `bench/`: `run.py` (frames), `mem.py`, `memline.py` (memory by kind, over time), `spikes.py` (what long ticks
   did), `lvl.sh` (loading a level). Never compile while measuring. PGO: phase 9.
   Frame limit (user, 2026-12-22): without vsync there is none by default (`settings.md`); game view and renderer run freely,
   a frame is drawn once (`GuiRate::game_tick`, `render.rs` `IDLE_REDRAW`).
   Nothing here may change results (RNG order, item order, floats: no FMA) or pixels (render check "identical").
   1. Simulation: a span per tick stage and per component type, then the hot spots; path searches (cache, search budget,
      off-thread only if the answer arrives at a fixed tick); spatial grid for entity lookups; skip idle items without
      signals or power; read-only passes and physics islands in parallel with sorted merges; no allocations per tick.
   2. Graphics card: timestamp queries per pass first (there are none); then draw only what is on screen, scissor lights to
      their circle, skip full-screen passes with nothing to do, bindless textures against bind group changes.
   3. Memory: BC7 on by default after a comparison by the user, unload textures of the last round, smaller GUI atlases.
   4. Loading: cache parsed XML (keyed by hash and version), pre-decoded sounds, level generation stages in parallel.
   5. Build: PGO with a campaign round as training, fat LTO for players. Not x86-64-v3 (ADR 0024).
   6. Smoothness: frame pacing, lower latency (`frames_in_flight` 1 as an option), save writing off the tick.
   When: the tick spikes too are **not** part of phase 5 any more (user 2026-12-22: finish quickly; last measurement: longest
   254 ms, while others compiled); **all of it right after the commit of phase 5, before the DLC (user decision
   2026-12-22)**, starting with the simulation; PGO stays in phase 9.
0-u. **Exact comparison with the original (user idea 2026-12-22: "bit for bit")**: comparing machine code or bytecode is
   pointless (C# against Rust); compare the *results* of the same input. There: random streams, an unchanged submarine
   and save written back byte for byte, the campaign map of a seed against a fresh save of the original
   (`map_install` `generate_a_fresh_1_15_save`). The probe of ARCHITECTURE §15 does not exist; it must not load the DLLs
   of the install in Downloads (rule: its executables are never run). Reference data therefore comes from saves the user
   makes in the original. Run 2026-12-22 16:59 on `Abyssal-test.save` (seed `GqfhZXJo`): 138 locations and 209 connections equal
   in every field, except the secondary faction of 6 locations and which mission a place gets: the original draws both on
   its unseeded stream, so they differ between two runs of the original too. Expected numbers in `map_install` now come
   from the save (they were those of the 1.13.4.0 one). Wanted (user: "later", do not ask again
   before phase 5 is committed): 2 or 3 fresh campaigns with other seeds, and one after a finished round. Network
   messages byte for byte: phase 6. Physics is compared with tolerances, not bit for bit.
0-u1. **Needless copies in memory (user, 2026-12-23): DONE 2026-12-24.** Measured with the save `Harbor` (DLC on), private
   and shared memory with what is swapped out: 709 to **580 MB**; what our code holds: about 420 to 276 MB (of the difference some 30 MB
   were pictures being compressed in the first run only). Found with a watching allocator that remembers a call stack every 128 KiB (scratch
   `bench/heap/`: `mkheap.sh NAME`, `heap.py`, `sum.py`; `regions.py` for the whole process: **count swap too**, else the numbers
   depend on what else runs).
   - Item definitions were copied for the simulation (all) and the wiring in every round: `MapPrefabs::items` is a list of `Arc`s.
   - GUI styles and fonts were copied for each of 17 windows: `Content::styles` and `fonts` are shared.
   - Letters stayed in memory after they were on the card (47 MB): `AtlasPage::forget_uploaded` (ADR 0027 §2).
   - Music files were read whole (49 MB, up to 30 MB on the client thread at once): read while they play (`spawn_stream`).
   - All 13 languages lay unpacked, English twice: `PackedTexts`, `Language` (`abyssal-l10n`).
   - Saved DLC resources kept their XML: only what we do not know (`Held::unread`).
   Left as they are: 275 decoded sounds of a round (104 MB, no copies), XML of definitions (27 MB, read by many parts).
0-u5. **User report 2026-12-24, 06:55 (build `8d9badc`, new campaign "Сохранение 4", DLC on)**: the text to leave the station ("Покинуть
   станцию") does not appear. So far: the rule is the original's (`CampaignMode.cs`, `AllActiveObjectivesCompleted`): with the tutorial on it waits
   until the first tasks are done (a mission from the manager; a fuel rod **and** welding fuel bought), then the character has to be in the
   submarine or the airlock. `the_way_out_opens_after_the_first_lessons` plays this through with the DLC and passed today. The report came three
   minutes after the campaign began, so the tasks may have been open. The user's picture shows all of them ticked (only "leave the station" is open, as it
   should be): **a real bug, fixed** (built 07:03, its
   install test passes; the other tests and clippy not run since, not committed, the user has not seen it in play yet): the label asked for the crew's own submarine or the airlock; in the original an outpost with a friendly team counts as well, so it is
   there all over the station (`round-flow.md` §7.6 said so, the code did not). `Simulation::on_friendly_sub`.
0-u4. **Lights (user, 2026-12-24: "speed up the light", "what else could the graphics card draw", "can the steps of shadows made on the card not
   be removed"): DONE.** Shapes of lights are kept until something moves, not made for lights nobody sees, and computed faster with
   the same bits. Berilia at an outpost 104 to 231 frames/s, crew of 13 64 to 100. Answers with numbers in ADR 0016 (addition): shadows on
   the card would have no steps with a test per pixel, but differ from the original and win nothing any more; nothing else is worth moving.
   User decision 2026-12-24: shadows stay as in the original.
0-u3. **All results are written down for the comparison with the original (user, 2026-12-24): `docs/MEASUREMENTS.md`**, with conditions, how
   the scenes are started and empty columns for the user's numbers of the original (saves `Harbor` and `Abyssal-test`). In short, commit
   `2330ef3` to now: 32 monsters 14 to 41-59 frames/s, crew of 13 15-50 to 54-118, `Harbor` 409 to 422-476; memory about a quarter less, the
   card 1061 to 597 MiB. **Next to look at**: the 1100 MB while loading. Measure while the computer is quiet, and
   only one game at a time (`pgrep abyssal`, the measuring builds have names of their own).
0-u2. **Spread the load over all cores (user, 2026-12-23): DONE 2026-12-24 (ADR 0031).** In heavy scenes the ticks fill 60 % of
   the `client` thread, what is left makes the frames. Now beside each other: sounds and reading the items after a tick, particles;
   in a frame the items, and the interface with labels. Drawn only near the view; submarines more than 6000 px away are not read. Twelve
   more kinds of items in `having.rs`, marked turrets, only level objects that can change. Numbers: 0-u3.
   Not done, with reasons in the ADR: the tick on several threads, the simulation on a thread of its own. Already tried without gain: a
   second recording thread, physics islands, level generation.
   What is left on the client thread is flat (profile with `hprof.py`, `heap/tickdeep.py`): it still waits about 6 % for the reading.
   **Checked 2026-12-24**: fmt, clippy, licence, i18n, 2982 ordinary tests, all 472 with the game's files (`abyssal-sim` with debug
   assertions; the speed test of the DLC's video only on a quiet computer).
0-t. **Home & Harbor DLC (user asked 2026-12-22)**: its data loads as a package (items, creatures, outpost modules, events,
   missions, talents); plants work. Its **own mechanics do not**: they live in its C# plugin. Nothing in our code for the
   outpost building and management screens, resources and economy, technologies, dwellers, item catalogs, singularity
   reactor, rocket launch, map shortcuts; 14 item components and about 20 event actions are only recognised and reported.
   So its story cannot be played to its end. The plugin's source is public in the reference repo (164 files, `DLC/`),
   nothing needs decompiling. Steam ownership (`checksteamappownership`) is read but not checked yet (no Steam layer).
   **Plan (2026-12-22)**, sized by the public source (`DLC/Home & Harbor/`: 164 files, 38,400 lines; the largest are the
   outpost builder, resources and their generators, dwellers, workstations, the management windows). Each step: spec
   (`docs/specs/home-harbor/NN-*.md`), code, sounds, layout tests in en/ru/de, saves both ways.
   1. Content files of its own (resources, technologies, purchasable modules) and the campaign data it saves
      (`PersistentOutpostData`, `CampaignSaveLoadHooks`): read, keep, write back unchanged first.
   2. Resources and economy: kinds, generators, limits, the daily step, log; its event actions (`ModifyResourceAction`,
      `CheckResourceAction`, `TryTriggerResourceMissionAction`, ...).
   3. The player's outpost: founding or taking it over, building and removing modules, item swap; crew start inside the
      submarine for its missions (below).
   4. Dwellers, workstations, facilities, creatures and ranching.
   5. Technologies and research.
   6. Windows: management, overview, resources, builder, dwellers, technologies, item swap, map tooltip and shortcuts.
   7. Item components: singularity reactor, item catalog and blueprints, link tool, turret control panel, infestable vent,
      launch button; the ending.
   **State 2026-12-23**: step 1, spec `docs/specs/home-harbor/01-data-and-saves.md`; code `abyssal-content/src/home_harbor/`:
   all nine content types (resources only their common fields), research state with saving, a module file's openings, the storage
   of exchanged items. 11 tests, and `home_harbor_install` on the DLC's files (120 resources, 34 technologies, 165 modules of
   which 45 are sold). **Not connected yet**: nothing in the game reads `HomeHarbor`; campaign and locations do not take their
   part of the save (they keep it unchanged as unknown data).
   **User 2026-12-23**: read the public source directly and write the code from it (own structure, nothing copied); only short
   notes in `docs/specs/home-harbor/` instead of long specs.
   Step 2 begun, notes `02-resources.md`: definitions `home_harbor/economy.rs`, behaviour `abyssal-world/src/home_harbor/`
   (amounts of all kinds, conditions, changes, indicators, prices, tax, temporary effects, log, save; which items an amount
   stands for; generators and recipes in a world step); 16 tests, and `home_harbor_install`: 100 world steps at six kinds of
   outposts, all 35 generators and 68 recipes of the DLC. New for all packages: `ItemExtensions` files are read
   (`prefabs/extensions.rs`), their components stand in `ItemPrefab::added` and are not made by the simulation yet.
   Missing in step 2: placing and counting items in the live outpost (second half of `ItemResource.cs`), workstations and
   inhabitants (`WorkstationComponent.cs`, `OutpostDwellerManager.cs`), sending the missions (`Stock::world_step` only reports the
   triggers), the event actions `ModifyResourceAction`, `CheckResourceAction`, `TryTriggerResourceMissionAction`.
   **Connected (2026-12-23)**: `MapContent::with_home_harbor`; every `Location` has an `outpost` (`home_harbor/outpost.rs`: whose it
   is, wallet, resources, devices, generators, log), made with the map, read from and written to `PersistentOutpostData`, moved on by
   `campaign/world_step.rs`; what is not known yet (dwellers, creatures, pending modules, the built outpost) stays as it was.
   Connected too (2026-12-23, second part): prices and stock of the stores (`LocationStores::set_market`), wealth from money spent
   (`outpost::money_spent`, called by `services::pay` and the store window), research in the campaign and its save
   (`home_harbor/progress.rs`, `GameSession::home_harbor`), events `ModifyResourceAction`, `CheckResourceAction`,
   `CheckTechnologyAction`, `UnlockTechnologyAction` (`home_harbor/events.rs` in content and world; a question waits one tick for the
   campaign's answer). A new campaign equals the original's: all 128 locations and every amount that is not left to chance.
   Missions outposts send (`home_harbor/sending.rs`), by the world step and by `TryTriggerResourceMissionAction`.
   The live outpost is counted when a round starts there and when it is left: people, light, furniture, devices
   (`abyssal-sim` `sim/census.rs`, `home_harbor/counting.rs`; test `home_harbor_round_install`). `Harbor.save` was made before the
   original counted anything; `Harbor2.save` (standing in a city) has counts of three outposts: all fixed devices of the city equal ours
   (`the_devices_are_the_originals`), what differs can be carried. `ABYSSAL_DLC_JOURNEY` = a folder with copies: `before.save` (backup 0),
   `after.save` (backup 1), `there.save` (the save itself).
   The goods lie in the outpost's cabinets while the player is there, and what is taken or brought changes the stock
   (`abyssal-sim` `sim/supplies/stock.rs`, `home_harbor/stocking.rs`, `counting.rs` `arrive`/`depart`): 963 things against 967 in the save
   of the original. Not seen in the game yet.
   Events that resources start (`counting.rs` `start_events`; the DLC has three, all for outposts of the player).
   **Outposts of the player** (`docs/specs/home-harbor/03-ownership.md`, `ownership.rs`): an event makes one the player's and gives it back;
   try it with the console: `triggerevent testoutpostownership`. Shortcuts of a new map (`shortcuts.rs`) equal the original's, all 54.
   11 of the DLC's 28 event actions run now.
   **The outpost stays as it was built** (`03-ownership.md` §5–§6, `home_harbor/building.rs`, `abyssal-sim` `outpost/saved.rs`; test
   `the_players_outpost_stays_as_it_was_built`). The crew may rewire, take off and use everything there.
   **Devices that make resources, dwellers, workstations** (`04-makers.md`; `sim/makers/`, `dwellers.rs`, `neglect.rs`, `claims.rs`): ids and
   generators equal the original's (24 of 24 in the city of `there.save`); people keep their places over a save, work there, learn, produce
   while the player is away. Components of `ItemExtensions` are now parsed with the item (`ItemPrefab::added` is gone).
   Found on the way, for every campaign: an item made during a round could be written over the element of one that was gone when it got its
   id (`ItemSave::made_later`); items of an `<Override>` prefab were saved without `isoverride`, so mods' items lost their settings.
   **Building** (`05-building.md`; `abyssal-sim` `outpost/extend.rs`, `home_harbor/{orders,plan,moving,shop}.rs`): modules are bought,
   given up, joined, moved and taken down, devices exchanged, a module's faction changes shops and hires. Devices are exchanged when the
   outpost is saved and loaded again (the original: at once). Tests `a_module_is_built_and_taken_down`, `modules_are_moved`,
   `modules_and_devices_are_bought` in `home_harbor_round_install`.
   **Windows** (`06-windows.md`; `abyssal-ui` `screens/harbor/`, `screens/campaign_map/outpost.rs`; the client fills them:
   `view/services/harbor*.rs`): management with overview, modules, resources, people, research; the box on the map. Letters are now made
   at their size (ADR 0029). Tests `view/services/tests/harbor.rs` (en/ru/de, pictures with `ABYSSAL_SHOTS`).
   **Events** (`07-events.md`): every event action of the DLC, the services in talks, expeditions, the Descendants' spreading over the map,
   the DLC's ending.
   **Devices** (`08-devices.md`): turret lines, torpedoes with engines, cutting laser, Thales cannon, control panel of turrets, launch
   button, nests in vents, the shop at a workstation of one's own outpost (`store/own_shop.rs`).
   **Animals** (`09-animals.md`; `sim/makers/animals.rs`, `home_harbor/animals.rs` in content and world): pens, fences, growing, young,
   starving; creatures left in an outpost are there again. New for all: `SelectiveColliderComponent` (`misc_items/fence.rs`).
   **Link tool** (`08-devices.md` §9; `misc_items/link_tool.rs`, `view/link_tool.rs`) and **singularity reactor** (`10-singularity.md`;
   `machines/singular.rs`, `misc_items/singularity.rs`, window `hud/machines/singularity.rs`, picture bent around it
   `abyssal-render/src/world/pulls.rs`): tests `tests/singularity.rs`, `view/device_tests.rs` (install, pictures).
   Catalogs of furniture and devices (notes `11-catalogs.md`): buttons in the builder tab, window `hud/machines/catalog.rs` filled by
   `view/machines_catalog.rs`, buying in `home_harbor/catalogs.rs` (world), blueprints and taking back in `misc_items/furnishing.rs`, the
   preview while aiming in `view/placing.rs` (for every attachable thing, the client had none before). **Found on the way**: an outpost now
   belongs to the team its location type names (`outpostteam`: the player's own `Team1`, abandoned ones none); before, every outpost
   counted as `FriendlyNpc`, so the crew could put nothing up in its own outpost and its bots saw it as a stranger's. The team changes at
   once when the outpost is taken over, with the rules for theft and the crew's orders (`Simulation::set_outpost_team`). Materials in the
   player's own outpost now count for upgrades, modules and catalogs. **To watch in play**: how bots behave in owned and in abandoned outposts.
   Since then also (each with a test): ranchers feed animals and play with pets (`ai/objectives/ranching.rs`), the alert about too many
   animals, titles and talks of people at workstations (`makers/talks.rs`), travel by shortcuts (map marks, list
   `campaign_map/shortcuts.rs`, `home_harbor/shortcuts.rs`), the placing rules of `MissionActionExtended`, `forceteam1spawninsidesub`, no
   radiation with the DLC (setting greyed out), the hint about nests, creatures break fences in their way, and who joins or leaves by
   `NPCChangeTeamAction` gets or loses the crew record (this was wrong in the base game too: they were not saved).
   **Left of the DLC**: nothing known. The catalog opens in ~0.2 s in a debug build; to be measured in a release build.
   Nothing of this has been seen in the running game yet.
   **User report 2026-12-23**: the text in the box for the outpost's new name ("Port Abyssal", picture at 1280x720) is not in the
   middle of its height. Measured: 3 px above the letters, 6 below (1920x1080: 6 and 7). The original's own formula gives the same
   there (box 25 px, line 16.2 px, each cut to whole pixels), so it stays; not compared with a picture of the original. Found on the way
   and fixed for every window: a block's middle and half the line height were cut to whole pixels together instead of one by one
   (`abyssal-ui/src/text.rs` `first_line`), which put other labels a pixel too high.
   **User report 2026-12-23 (second), pictures of the management window at 1280x720, all three fixed (seen on new test pictures)**: (1) the heading "Пища" of a shelf in the
   resources tab lights up only between its icon and its arrow, its number "20" is small and off the line of the name; (2) the box with
   the balance: "1,073,741,823 КРЕД." is squeezed into it; (3) text is smeared at 1280x720, in every window: text that is made smaller
   to fit stretches ready letters (`abyssal-font/src/gpu.rs`, `scale`) instead of drawing them at the smaller size.
   **User report 2026-12-23 (third), picture of the list of modules at 1280x720, fixed (seen on new test pictures; three equal names are the
   game's own translation)**: the tick box "Показывать только изученное" lies on
   the heading "Администрация"; the places for the modules' pictures are empty (the painter of test pictures could not draw made
   pictures; to be checked on a new one); three modules in a row are called "Базовый модуль".
   **User report 2026-12-23 (fourth), picture of the pen in the filter of the modules, fixed (seen on a new test picture)**: in the original a cross that clears the
   text stands right of the pen (`createClearButton`); the ragged edge is the painter of test pictures (nearest texels).
   **User report 2026-12-23 (fifth), picture of the control panel of turrets (window being written, not in any build yet), fixed (seen on new
   test pictures in three languages)**: the
   button "Огонь" lies over the panel's name, and the knob on the left is missing. The name's block had no height of its own; the knob's
   picture was not found because `%ModDir%` in the kept elements of components was never expanded (`prefabs/item.rs`, now `with_paths`):
   this hit every picture and sound that the client reads from a component of the DLC or of a mod.
   **User report 2026-12-23 (sixth), test pictures of the link tool (not in any build yet)**: the lines look wrong. Compared with the
   source: the original draws links and squares in the world (3 px at zoom 1, larger when the camera is nearer, lit like the room) and
   tints the whole thing under the mouse; ours were 3 px on the screen, unlit, with a rectangle for the thing. The links of the test
   room lay almost on each other. Fixed, seen on new test pictures at two zooms (`view/link_tool.rs` `add_to`, `items/mod.rs`
   `tinted`; test `a_link_tool_joins_cabinets_and_machines`); not seen in the running game. Asked again (user, same night): why the
   lines have stairs. The picture was made without anti-aliasing; the original has none either (`PreferMultiSampling = false`). Our
   setting for it (off by default) works on the finished world, so now on these lines, too (seen on a picture with SMAA). Offered to
   the user: soft edges for these lines in any case.
   **User report 2026-12-24 (seventh), picture of the warning buttons of the singularity reactor's window (not in any build yet)**: at
   1920x1080 "Стабилизатор" is torn in the middle of the word, three lines stick out of the button. Also seen there: the labels beside
   the warning lights are far too small. Cause: the shrinking of wrapped labels counts the lines of the larger size. Fixed for this window
   (`Ui::fit_words`: the largest size at which every word is whole); `text_problems` now reports torn words in every layout test.
   **User report 2026-12-24 (eighth), picture of the same window at 1280x720, no words**: seen on it: labels beside the lamps cannot be
   read; letters of small text stand unevenly ("Интенсивность подпитки"); the wanted curve in the right half of the field can hardly
   be seen. Fixed: small letters stand on quarters of a pixel (ADR 0029, every window); lines and areas that are partly transparent
   took their opacity twice (`widgets.rs` `line`), so the wanted curve, the docking strips of the sonar and the red zone of the
   ordinary reactor's temperature were fainter than in the original. The tiny label of the power lamp is as small in the original.
   **User report 2026-12-24 (ninth), the same window at 1280x720**: the lamps and switches look coarse (large pictures are shrunk to a
   third with four texels a pixel, thin parts get lost), and the label "Энергия" over the power button cannot be read. The user wants
   both better than in the original. Fixed: shrunk pictures count all their texels in every window (ADR 0030, `sprite.wgsl`, test
   `shrunk_gpu`); the power lamp's label takes the width it needs (`reactor_parts.rs`, both reactors). Seen on new test pictures; what
   the shader costs has not been measured in the running game.
   **User report 2026-12-24 (tenth), picture of the power button after the ninth fix**: the label is wider than the button's frame and lies
   on its upper line. Fixed: the frame is as wide as the label, lamp and label stand inside it over the button (both reactors, checked in
   en/ru/de by `power_problems` and `drawn_over_the_row`; the frame's picture is cut for a square and is stretched as a whole here). Found on the way: small capitals differed in height by a pixel ("STEUERUNG", the R), because each
   letter is hinted by itself and `Exo2-Bold.ttf` rounds the R up at some sizes; such a size now has its height from the nearest even one
   (`RasterFont::even`, test `capitals_are_equally_high_at_every_size`).
   **A save of the original with the DLC on**: the user's `Harbor.save` (2026-12-23, Heroic prefix, seed `rabCO3nB`, new campaign,
   128 locations, 64 with resources). Read a copy only. `ABYSSAL_DLC_SAVE=<copy>` runs `a_new_campaign_is_the_originals`
   (`home_harbor_map_install.rs`). `Home.save` (seed `bKUFE0lH`) is without the DLC: good for a fresh vanilla map (0-u). In the
   original's settings the DLC button names what it will do ("Включить" = it is off), and needs "Apply" and a yes to the warning.
   Gotcha: the original sorts identifiers in capital letters (invariant globalization), so `_` comes after `Z`; new outposts draw
   their amounts in that order.
   Not read yet by the round builder: `forceteam1spawninsidesub` (11 missions, all of the DLC: the crew starts in the
   submarine also at a friendly outpost).
   **User decision 2026-12-22: after phase 5 and the optimization pass (0-v), before multiplayer** (`docs/ARCHITECTURE.md`,
   phase 5b).

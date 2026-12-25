# HANDOFF archive: phase 5 (2026-12-21 – 2026-12-23)

Moved here unchanged from `HANDOFF.md` on 2026-12-25 (state of the commits up to `8d9badc` and the work
after it). "Now", "not yet", "uncommitted" and test counts mean the time of writing. What was still open is
listed in the live [`HANDOFF.md`](../../HANDOFF.md).

## State

**Phase 5 is done in code (2026-12-22)**: a single-player campaign from the new-campaign screen to its end and the next run:
map, outposts with services and NPCs, missions of every single-player class, events, monsters, enemy crews, talents, gardening,
genetics, prostheses, saves in both directions (tried in the original), tutorials UI, hints, music. Accepted by tests and test
pictures; **much of it has not been seen or heard in the game window**: every package under 0-f has a "To see" list.
Checks: see 0-w. Known gaps are the "Left" lines of 0-f, items 6a to 7e. Start: `abyssal play` (main menu).

## Steps

0-f. **PHASE 5 COMPLETION (user decision 2026-12-22): finish phase 5 completely, small leftovers included; only then
   commit, push to GitHub (public repo, main) and launch the game for the user.** No commit before that. At most four
   code agents at once (user). Rules for reading the original: AGENTS §2.1, §8.1 as changed 2026-12-22. Editors are
   phase 8, multiplayer phase 6, mods phase 7: not part of this. Tick items here when they are accepted.
   **User, night of 2026-12-22 (asleep): finish phase 5 alone; after it commit, push, release build, clean the old
   `target` folders.** Check then: the mineral scanner upgrade is sold for scout and transport subs only.
   Gotcha: the NVIDIA card can fail to wake from power saving (Xid 119, desktop crash 2026-12-22 06:47); then only a real
   reboot helps.
   **Queue for free agent slots, in this order** (four at most, CARGO_BUILD_JOBS=2 each):
     1. SAVES: DONE by the coordinator for the submarine (`sim/live_save.rs`, `campaign/live.rs`, `submarine-format.md` §4.9
        steps 3b, 3c; test `live_save_install`: doors, reactor, batteries, pumps, lights, labels, memory, wiring, circuit
        boxes, wall damage, water, oxygen, decals, flora, autopilot flags). To check with the user: such a save in the
        original. Left: crew orders, creatures, state of items in inventories (headset channel), distributor groups,
        plants, painted walls; Abyssal does not resume a fabricator's half-made item after loading.
     2. P1 bots (0-k): DONE.  3. S3 submarine (0-n): DONE.
     4. talents: DONE (ADR 0028; accepted 2026-12-22 by tests and pictures, not seen in the window). 171 of 173 vanilla talents
        have every trigger and stat they need; experience, choosing, reset, saving, prices, rewards, recipes. Left:
        `genesplicer` and `geneticgenious` (need genetics, 0-r); talents of the NPC `jacovsubra` (custom `<Character>` elements
        of NPCs); messages show in the player's HUD, not over the crew member; an Abyssal save with talents not loaded in the
        original. To see: `giveexperience 7250`, choose and apply; showcase popup; reset by holding; the "+N" of a mission
        reward; a blueprint, then the fabricator row. Gotcha: temporary stats live in the health container, so a fixture
        without afflictions loses them silently.
     5. P3 loose items (0-k), armour hit sounds, impact damage, remaining physics, G3: DONE.
     6a. Campaign end, prompts, map and mission leftovers: DONE in code (accepted 2026-12-22 by tests and pictures; not seen in
         the window). The end: heal, map reset §10.6, stores, metadata, save, slides, credits, next run; camera, shake and collapse
         in the last level. Prompts: fuel, danger, no mission, left behind, hostile outpost, forced map, terminal's undock question.
         Chat over the map, summary over the running next round, hidden subs, destination requirements, boss bars, `LayerAction`.
         Fixed on the way: buttons stuck out of message boxes; the terminals of Kastrull and Remora did not know what was docked.
         **Left**: the Home & Harbor ending has no trigger; limbs do not blink (the sleeping boss's lids); wires, lights and
         shadows of the ruin do not collapse; summary: job icons, reputation bars, summary over the world after the crew died;
         teleports and the "same" transition when leaving; `onsubmarinehelpedagainstattacker`; background creatures.
         **To run at the final gate**: `mission_classes_install` whole, level-events budget, `monsters_come_on_the_way`,
         `pirates_come_aboard_in_pods` (all in release).
         To see: the whole last level with slides and the new run; arriving (the summary stays, the cursor too); typing in the
         chat over the map; undocking at a terminal, also in Kastrull; a boss bar; beacon stations with nests.
     6b. Rest of the saves, red interaction notices, C11, a person in the deconstructor: DONE in code (accepted 2026-12-22 by the
         agent's tests; nothing seen in the window, nothing loaded in the original). Contents of drones and shuttles, headset
         channels, water, walls, orders, both marks and half-made items come back; known creatures are in our own
         `creature_metrics.xml`. Fixed on the way: on a change of submarine items lost settings changed in that round.
         As in the original: a crowbar in the hand does not open a door by a click, it must be forced with Use.
         Rerun by the coordinator 2026-12-22 16:11 in release: `live_save`, `occupant`, `shuttle_save` install tests 9/9.
         **Tried in the original by the user 2026-12-22: `Abyssal-full.save` loads and "everything works"** (where
         its saves are: `LOCAL.md`).
         Its console warned about the location type `DescendantOutpost`: the test save was made with the DLC enabled
         (`selectedcontentpackagenames`), the user's original runs without it. The user wants the test saves with the DLC (2026-12-22).
         **Left**: `campaignsaveonly` upgrades and `unlockrecipes` of saves older than 1.10; a shuttle inside a shuttle keeps
         its place in the file; no install test for a drone left behind; attach limits (no vanilla item uses them).
         **To run at the final gate**: every ignored install test of abyssal-world, abyssal-sim and abyssal.
         To see: red text at a locked door and cabinet; characters behind seats and on ladders; a person in the deconstructor
         (icon, texts, blood, sounds).
     6c. image quality options (ADR 0026): anti-aliasing, supersampling, mipmaps, all off by default, **in the game's graphics
         tab and in the launcher** (user 2026-12-22): in code. Renderer tests pass on the GPU (`quality_gpu`, `lighting_gpu`).
         Found by the pictures and fixed 2026-12-22: with ×1.5 and ×2 the sight shadow and the water were drawn in the wrong
         place (`los.wgsl`, `water.wgsl` did not know the scale; test `a_larger_world_image_shows_the_same`); mipmaps on ran out
         of the 4 GB of graphics memory in the check (now the plain BC7 cache serves until the one with mipmaps is made).
         Pictures of all seven variants looked at 2026-12-22 15:24: right. Fastest of 80 frames, Humpback 1920×1080, read-back
         included, agents compiling meanwhile (compare only with each other): off 10.4 ms, FXAA 11.7, SMAA 12.5, ×1.5 13.2,
         ×2 14.3, mipmaps 12.8 (while encoding them), SMAA+×2+mipmaps 16.7. FXAA blurs text on labels; SMAA does not.
         Memory: 2.7 of 4 GB with everything on and two renderers alive, so one game fits. The crash at the end of that run
         was the test's own uncompressed comparison, now skipped there.
         **Open**: timings on a quiet machine at the final gate; trying the settings in the window.
         Test windows are now titled "Abyssal [automatic test]": the user took them for a hung game twice (2026-12-22).
     7a. The unconnected effects of 0-j, husk transformation, pets, sprayer, G1, F1, F2 of 0-n: DONE in code (accepted 2026-12-22
         by tests, `creatures_install` in abyssal-sim 13/13 and abyssal-world; nothing seen or heard in the window). Spec
         `pets.md`. Fixed on the way: `OnDamaged` effects of characters never fired, effects on limbs never ran, creatures ate
         60 times too slowly. As in the data: vanilla husk infections do not give the player control of the husk.
         **Left**: a turned husk loses "ignored by enemy AI"; paint lies under sprites of depth 0.8 to 1 (a deviation);
         `triggerPets`; bots may try to rescue people hidden by a psychosis; no test for `setactive`, DisableControls,
         AITurretPriority, IsDangerous, CameraShake. Not run by the agent: `misc_items_install`, abyssal-world library,
         abyssal-ui after its HUD changes.
         To see and hear: an infection up to the turning, a pet (icon, sky blue name, sounds), sprayer colour and cloud, steam of
         extinguished fire, camera shake in a breach, psychosis (water film, blows, broken-looking devices).
     7b. Gardening and genetics (0-r): DONE in code (accepted 2026-12-22 by the agent's tests and pictures; mouse and sound not
         tried in the window). All 15 plants grow to fruit; genes are researched, refined, combined, worn and torn out; both
         survive a save; talents `genesplicer`, `geneticgenious`. Specs `genetics.md`, gardening in `ai-objectives.md` §17.8.
         Fixed on the way: attributes with the value `Infinity` were refused (`abyssal-xml/src/values.rs`).
         As in the original: bots water, fertilize and pull out dead plants, but do not sow or harvest, and only in their own
         submarine. A dead plant's name in the planter panel is dark on dark, also as there.
         **Left**: networking (phase 6), sub editor parts (phase 8), the Home & Harbor resource generator; deconstructor:
         `timeinoutposts`, OnDeconstructing/OnDeconstructed effects, combining into the output slot; idle NPCs do not turn to
         who uproots a plant; console lines are `# review` drafts except en/ru.
         **To run at the final gate**: `gardening`, `genetics`, `gardening_install`, `gardening_genetics_install`.
         To see and hear: dragging a seed onto a planter and its panel slot; Uproot and Empty with their bars; the goggles panel;
         the research station's sound and texts; when beak and spikes of a weak gene appear (UNVERIFIED).
     7c. Leftovers A (client): DONE in code (accepted 2026-12-22 by tests and pictures; not seen in the window). Summary with job
         icons, reputation bars and over the running world after the crew died; blinking limbs and lids; ice fragments (edges of
         destructible ice were not solid: no rim, no sonar echo; fixed); background creatures; HUD marks turn with the camera;
         saved light ranges; more hints; slot icons, tooltips, store names; full-screen submarine preview; dead Thalamus fade.
         The "10 ms of recording" did not reproduce: 0.3 to 0.75 ms recording, 0.6 to 1.4 ms submitting at the busiest places.
         **At the gate**: `store_install` and `the_summary_fits_in_every_language` again (both passed for the agent).
         To see: the crew dies (summary over the world: Quit, Load, Escape); Tab, submarine, click the picture; shooting ice in
         Great Sea; a dying Thalamus; a turret order's icon; marking an item for deconstruction; "frame stats" in the log.
     7d. Leftovers B (simulation): DONE in code (accepted 2026-12-22 by tests; nothing seen or heard in the window). Monsters
         (circling, patrol, playing dead, held weapons, cave walls, pets defending their owner, automatic turrets), bots and
         guards (pat-downs, wall damage as an offence, handcuffs, relocation, breaking free), weapons, shields that block
         others, price and visibility events, money on corpses, give-in button, flash and ringing ears, propeller wake, reaching hands.
         **Deviation**: a bot on a ladder whose path is finished may weld 10 px beyond its reach (`ladder_slack`,
         `ai-objectives.md` §2.2); with the original's 186 px a leak under the ballast ladder was fixed only by luck.
         Tick spikes: breaches in many places at once took 223 ms, now 37 ms; the first tick of a round still takes 110 to
         190 ms; averages of the three journeys 2.1, 8.3 and 10.4 ms. The rest belongs to 0-v.
         **Left**: audit rows I9 (distributor and button terminal panels), H11 (tooltips, tag editing), six `[~]` rows without a
         test; flying rounds pass cave crystals; pins of `AutoOperate` turrets; non-human shooters aim like humans; interface
         elements linked to a property. No test of their own: patients hidden by a psychosis, Examine and Cargo line of sight,
         captain at the helm, using worn items, aim assist, toggle run, motion sensors at real level walls.
         To see and hear: riot shield, give-in button, flash and ringing after an explosion, charge whine, bubbles, hands
         reaching for cabinets, crawlers on cave walls, sonar beacon switch, money on bodies, guards at a damaged wall, guardians.
     7e. Leftovers C: DONE in code (accepted 2026-12-22 by tests and pictures; not seen in the window). Prostheses in the health
         window (panel, dragging, quick action, sound, drawing); preview in the new-campaign screen; glow of held items (A1) and
         limbs facing left (A2); deconstructor joins half-used outputs; clinic, husk chatter, idle NPCs at an uprooted plant;
         `togglecampaignteleport`; saves older than 1.10 (tested on a changed new save, no real old one tried).
         Fixed on the way: a prosthesis acted on both sides at once; treating by double click never worked.
         **Left**: the swappable arm (`prosthetics.md` §5.7, only `prostheticbikehornarm`); tests for the hint conditions
         autopilot at an outpost, checkpoint, helped submarine, relocation; the fade of limb lights in the fish death animation.
         Deviation: a teleport without a new level also renews the shops' daily specials.
         To see and hear: fitting a prosthesis by dragging and by double click; the preview in a new campaign; a glowstick both
         ways; the teleport with and without Alt.
   - **Wave 1 (running)**: [x] mission unlocks + event actions (accepted 2026-12-22; not yet seen in the window); [x] autopilot + nav terminal + sonar docking ports and markers (accepted 2026-12-22; not yet seen in the window); [x] campaign map screen
     (accepted 2026-12-22 by the pictures its install tests write with `ABYSSAL_SHOTS=<dir>`; not yet seen in the window).
     **User report 2026-12-22: strong white noise on the map.** DONE, matched to the user's two screenshots of the original
     by numbers (`campaign-ui/01` §5.2): alpha 12 instead of 19, and a new pattern in every drawn frame
     (`DrawCmd::Noise`). `ABYSSAL_SHOTS_GPU=1` beside `ABYSSAL_SHOTS` gives pictures through the real renderer; the
     plain ones exaggerate the grain. Gotcha: the original's sprite batch blends straight alpha by default.
     Compared with the original on the same save (test `saved_maps_are_drawn`, `ABYSSAL_SAVE_DIR`): fixed the missing
     faction icons and the news title's alignment. The original also keeps the chat button (bottom left) over the map; ours
     hides it with the HUD: to do. Faction icons and title checked on a picture: match.
     Left there: the navigation terminal's undock prompt must open the map (`CampaignHud::open_map()`), reward and faction
     colour of submarine encounters, icons of ended missions vanish at once, the party marker's start under the news
     strip (compare with the original, spec check U6);
     [x] level rendering (accepted 2026-12-22 by screenshots; `level-rendering.md` §20 is its status). Left: wall fragments
     (computed and dropped in `RuntimeWalls::damage_walls_in_range`), background creatures, collapse effect (end mission),
     world-anchored HUD turning with the camera, 10 ms of recording per frame in Ridge and Great Sea (old problem).
   - **Wave 2** (level contents and missions running): [x] level contents and triggers
     (accepted 2026-12-22 by its install tests, not yet seen in the window): resources, wrecks, corpses, beacon stations,
     Thalamus, triggers; spore clouds infect running ballast pumps (Humpback after 53 s). **Left**: generation compared
     only with our older version, not with the original; dead Thalamus colour fade; splash of items entering hull water;
     plants pushed aside; turrets' own `AutoOperate`; mirrored barrel position; background creatures; corpses carry no
     money; [x] **monster, artifact and malfunction events and the remaining
     mission classes** (reported 2026-12-22 by install tests, run in a snapshot of the tree from 09:59 plus the agent's last
     edits; six of its files changed since: **rerun `missions_*_install`, `level*`, `round*` on the finished tree before
     accepting**; nothing seen in the window). Salvage, beacon, nest, mineral, abandoned outpost, scan, clearing ruins or a
     Thalamus, end boss, pirates (`docs/specs/ship-command.md`; 2 turrets manned, 96 shots in 90 s). Everything but multiplayer
     combat can be won and lost. Fixed: every ruin mission got a level without a ruin (`ismissionready` default).
     Tick: full level 6.3 ms, living Thalamus 5.3 ms (release profile); single spikes of 99 and 222 ms untraced.
     **Left**: the end of the campaign: map reset (`campaign-map.md` §10.6), camera moves, shaking, collapse
     effect, `endcollapse` sound; submarines that start hidden, faction of the vessel and its crew, reputation for helping,
     `OutpostDestroyed`; commander speaking its orders and choosing better ammunition; destination requirements of events
     (§9.1), `ignorebyai`, boss health bars, `LayerAction`; status sections of `level-creatures.md`, `level-resources.md`;
     rerun `every_biome_chooses_its_monsters`. To see in the window: target icons, progress bar and sonar markers in a ruin
     scan; eggs, artifacts, minerals hanging in caves; a pirate fight; pylons and boss of the last level; [x] ballast flora in saves; [x] event metadata, `CheckMoneyAction` and
     playing missions (accepted 2026-12-22 by tests and pictures, not yet seen in the window): cargo, monster, escort,
     go-to, custom; rewards, experience, reputation, automatic faction missions, multi-level paths. **Left**: summary marks one after another; a stable key in `MissionMarker` (sonar
     distances can swap for up to 7 s, since DONE); summary header loses a line at 1280×720 with a very long location name;
     (was: `missions.md` §6-§7: cargo, monster,
     salvage, escort first); [x] talents (ADR 0028); [x] campaign windows: hiring,
     clinic, upgrades with exchanges and repairs, shipyard (accepted 2026-12-22 by install tests and pictures, not yet seen
     in the window; the mineral scanner is sold to scouts and transports only). Fixed on the way: every load refilled the
     submarine with starting supplies. **Left**: replacing lost shuttles (Abyssal leaves none behind yet), the clinic's exception for who started a fight, full-screen submarine preview. To see in the window:
     portraits, the upgrade list's glow, tooltips on the plan, the terminal closing when walking away. As in the original:
     extinguishers stay behind when changing the submarine, a cancelled paid exchange returns no money.
   - **Wave 3**: [ ] campaign end, summary running behind the next round, fuel/safety/left-behind prompts, crew
     orders/creatures/hull water/doors/wiring in saves; [ ] image quality options (ADR 0026); [ ] sonar docking ports,
     indicator and markers, docking view, passive sonar; [ ] red interaction notices (2b) and StatusHUD check;
     [ ] remaining physics (items in ApplyImpact, pinned limbs, sub-sub impacts).
   - **Small leftovers**: [ ] guards: pat-downs, structure damage, instigators, spawned handcuffs; [ ] held items
     dropped on death; [ ] prisoner/escort handcuff escape, bots breaking free of dragging, turret auto-operate;
     [x] fire in outposts; [x] outpost powers the docked sub, outpost oxygen; [x] talent progress line; [ ] deconstructor output tooltip; [ ] revolver held 9 px low; [ ] artifacts install
     test; [ ] `Examine` line of sight, `Cargo` icons, NPC follow order; [ ] cargo scooter; [ ] store: "БОЕПРИПАСЫ ДЛЯ" cut,
     category count; [ ] `map_install` tests: thread safety, and counts written for the one 1.13.4.0 save (the user's
     "Сохранение 0/1.save" of 2026-12-21 were written by Abyssal, no missions in them; initial depths match 316/316 and
     339/339); [x] an Abyssal save loads in the original 1.15.40.0 (user, 2026-12-22: campaign, crew,
     items in place, took a mission and left the outpost; no save error in the console); [x] the original's fresh
     1.15.40.0 save (user's Abyssal-test) round-trips, and its seed gives the same map in Abyssal: all fields of 138
     locations and 209 connections (test `generate_a_fresh_1_15_save`; the secondary faction is unsynced); [x] Linux .desktop file, 16 px icon;
     [ ] every other "Left:"/"Not done" note in this file that belongs to phase 5.
   - **Final gate**: fmt, clippy `-D warnings`, all tests, the ignored install tests, license-check, i18n-check; a save
     round trip on a copy of the original's save; look at every user-reported fix in the game window (handcuffs, lamp,
     cursor, notice board, leave-outpost menu); specs, ledger and this file current. Then commit, push, launch.
0-k. **Parity audit (user request 2026-12-22): `docs/audits/2026-12-22-parity.md`**, 67 findings by reading both sources,
   none seen in a running game; the submarine systems were hardly compared. All belong to phase 5. Tick them in the
   report when fixed. Work packages for the next agents:
   - **P1 bots: DONE in code** (accepted 2026-12-22 by tests, `abyssal-sim/tests/bots.rs`, `ai_install` 32/32,
     `missions_pirates_install` 4/4; not seen in the window): turrets for bots and enemy crews, all 16 orders, rescue and first
     aid, tidying, chairs, outpost duty, spotting outside, crouching, chatter, boarding pods, and the hook-ups P6, P12, D4,
     R5, R6. Fixed on the way: controllers of items created during a round never worked (bought pods too).
     **Small leftovers done by the coordinator (user request 2026-12-22: "fix the small ones yourself")**; code written, tests
     `the_crew_says_when_rods_run_low`, `a_commander_loads_the_best_ammunition`, `a_trip_outside_ends_at_home`,
     `dragging_a_victim_brings_the_guard`, `overlapping_holes_look_again_when_one_changes`: fuel rods and welding fuel running
     low (A10); no exploring outside while a monster or vessel mission is open (`Simulation::forbid_trips`); radiation lines;
     the commander's first ammunition; reaction to dragged victims (A13); overlapping holes (G4). Found on the way:
     `botpriority` of items was never read, so bots did not prefer any item (now `ItemPrefab::bot_priority`), nor did they
     avoid items inside tools.
     **Left**: loading ignores tag conditions; known creatures are not saved (`Simulation::known_creatures`/
     `set_known_creatures` are ready: item 6b); the husk exception of chatter; relocation of items (`ai-human.md` §7.6).
     **To run**: `cargo test -p abyssal --bin abyssal bot_line`; one tick measurement on an idle machine (2.2-2.9 ms
     against 2.4 before).
     As in the original: a submarine with a launcher only boards, never rams; an unconscious crew member nobody has seen is
     found only on the order "rescue". Gotcha: bots in test scenes need an ID card (`initialize_crew_member`).
     To see: a bot at the coilgun, a doctor dragging and treating, idle bots tidying and sitting, chatter, the greeting in an
     outpost, a pirate boarding (the look of pod and passenger is not checked at all).
   - **P2 presentation: DONE** (accepted 2026-12-22 by tests and pictures; nothing heard, not seen in the window): music by
     biome and intensity, blood and gib particles, splashes, impact sounds, suit lights as real components, opening and
     closing camera pan, wounds and burns, hints (`docs/specs/hints.md`), muffled hearing, masks hiding names, thermal
     goggles. **Left**: about 15 hint triggers (listed in `hints.md`); with P3: hit sounds of armour (C10, data in `LimbHit`)
     and impact damage of dropped items (I4, `ItemContact::Impact`). To listen to: music in an outpost, at sea, near a
     monster, at a round's end; dropped tools; items falling into water; a suit's muffled hearing; a welded door. To look
     at: the start of a new campaign, leaving an outpost, splashes, a husk's head, the suit lamp when its wearer dies.
     Notes: event sets now use the real intensity; scripted runs show no hints and no opening unless `ABYSSAL_OPENING=1`;
     set `XDG_DATA_HOME` to a scratch folder for campaign test runs.
   - **P3 loose items and physics: DONE in code** (accepted 2026-12-22 by tests: `tests/loose_items.rs`, `tests/gap_barriers.rs`,
     `loose_items_install` 6/6; nothing seen or heard in the window): water, currents, leaving and entering subs, impacts
     (nitroglycerin, contents too), armour's own hit sounds (C10), items in ApplyImpact, pinned limbs, impacts between subs,
     drop depth (I11), a person put into a machine (I16), held items dropped on death, plants pushed aside, barriers at openings
     against rock (G3). Specs: `physics.md` §6.7.10, §6.9, `hull-water.md` §5.4. 500 loose items: 1.39 ms per tick (1.49 before).
     **Final gate**: repeat the install tests of weapons, dragging, docking, supplies, hold poses, worn containers, live save,
     sub level, cargo, salvage, minerals (they ran before G3).
     **Left**: a deconstructor holds a person but does not harm them (I6, `linkedcontrollercharactercomponent`), hover texts for
     putting someone in or taking them out, seats drawn in front of their user (C11), a thrown item ignores the hand's spin.
     The revolver 9 px low needs no change (the arm sags as in the reference).
     **User decision 2026-12-22, a deliberate difference from the original**: things dropped aboard must not get lost through the
     floor or a wall (by its source the original lets tiny ones through, 24 of 543 revolver rounds). They leave a submarine only
     through an open hatch or a breach: `physics.md` §6.9.3, `kept_aboard` in `sim/item_bodies.rs`. As a network client Abyssal
     must follow the server instead (phase 6).
     To see: things drifting in a flooded room, a tool dropped by a diver, dropped nitroglycerin, a hit on a diving suit, a
     ramming, plants bending, a stunned person put into a deconstructor, a breach against rock.
   - DONE in code (build and neighbouring tests pass; no test of their own yet, not seen in the window): health bars of
     everybody damaged, by the setting (H2); friendly outposts for autonomous tasks (A9); weapons and medical skill from
     fighting and healing (C6, `info/skills.rs` `hostile_damage_gain`, `healing_gain`).
   - **Small, coordinator**: report icons in the world (H4) DONE (not yet seen in the window), stolen look, quality and ID card owner
     (H6) DONE, left: order icons on slots, recipe and skill hint lines; doors pushing characters and reopening for another sub: DONE (`sim/door_push.rs`).
   - Second audit pass: DONE, see 0-n.
0-s. **Unlocked talents were pure green (user report 2026-12-22, images/67.png)**: `StyleRegistry::color` did not know the
   `gui.` prefix, so about 60 places in the HUD, tab menu, health window, summary and labels used their fallback colour
   (0,255,0 / 255,0,0) instead of the style's (154,213,163 / 245,105,105). The user saw the same on the hints shown when
   pointing at an NPC (bright green): same cause. Fixed in the lookup; the talent picture is right
   (checked 2026-12-22), the hints over characters too (pet picture). Colours written by hand were compared with the original as well.
0-r. **Systems that do not exist yet** (found 2026-12-22 by comparing the ledger, the item data and the code; single player, so
   part of phase 5):
   - **Gardening**: `growable`, `planter` (spec `growables.md` done, no code; bots' gardening objective has no targets).
   - **Genetics**: `geneticmaterial` (12 items): research, combining, refining, tainted genes, splicer; no spec of its own.
   - **Pets**: `petbehavior` (7 species: feeding, happiness, products, eggs, saving); only read from saves.
   - Done by the coordinator 2026-12-22 (code and tests written, see the test names for the state): `entityspawnercomponent`
     (gas vents in ruins; `misc-item-components.md` §13, test `a_spawner_fills_its_area`), `<conditionalsprite>` (dead molochs,
     hammerhead matriarchs and guardians kept their living look; test `the_dead_show_their_conditional_sprites`).
     Also written 2026-12-22: `remotecontroller` (the engineer's reactor PDA: `misc-item-components.md` §14, `sim/remote.rs`, test
     `a_remote_control_reaches_the_reactor`), decorative sprites on limbs (rotors of the defence bot, Jove, leucocyte; test
     `limbs_carry_decorations`). All their tests pass (13:35). To see in the window: a dead moloch or
     guardian, a defence bot's rotors, gas vents in a ruin, the reactor panel with the PDA in hand and its fuel slots.
     Mental states of escorted people: written (`sim/ai/mind.rs`, test `passengers_lose_their_mind`).
   - Open: `linkedcontrollercharactercomponent` (1; item 6b). `sprayer`: done with item 7a.
   - The ledger is out of date in places (many `todo` entries are implemented under another name): clean up at the end.
0-j. **Written but not connected (user request 2026-12-22; script + manual check).** Part of phase 5, fix all:
   - Effects nothing carries out (`HookKind`, uses in vanilla data): HideLimb 40, TriggerEvent 36, SpawnCharacter 26
     (pet eggs, bosses), GiveSkill/GiveExperience/GiveTalentInfo (DONE with talents), AITrigger 12, RemoveCharacter 8,
     DropContainedItems 3, DropItem 1. `UnlockRecipe`, `TalentTrigger`: DONE with talents. `ForceSay`: open.
   - Husk: `HealthEvent::HuskTransformation` and `HuskAppendage` have no consumer: an infected human never turns.
   - Containers: `InventoryEvent::AutoInject`, `SetContainedActive` have no consumer.
   - Properties effects write and nothing reads: `ObstructVision(Amount)` 12 (diving suit view), `LowPassMultiplier` 9
     (muffled hearing in a suit), `HideFace` 13 (masks hide the name), `Indetectable`, `InvisibleTimer`,
     `IgnoreMeleeWeapons`, `DisableControls`, `ShowMessage` 25, `DontCleanUp` 10, `AITurretPriority` 12, `IsDangerous` 9.
   - `StatusHUD` thermal goggles (`view/status_hud.rs` `thermal` is read from the data and never used; 15 uses).
   - Campaign saves: DONE except upgrades from the sim (see the queue in 0-f).
   - Radiation damage to characters outside (`radiation_damage_{amount,delay}`), `regenerate_loot`,
     `clean_hull_section`, local psychosis (`set_local_psychosis`, `start_fake_fire`): written, never called.
   - Door failure sound (`InteractionEvent::DoorFailed`).
0-i. **Idle NPCs and ladders (user report 2026-12-22)**: preferred outpost modules (weight ×10–100) and docked outpost
   parts were missing in `objectives/idle.rs`; DONE. Install test `idle_npcs_use_the_ladders` (city, 4 game minutes):
   17 of 26 NPCs change rooms, 9 use ladders. Not compared with a count from the original.
0-h. **Sonar docking ports (user report 2026-12-22): DONE** in code (`machine-interfaces.md` §7.7), not yet seen.
   **Autopilot**: `sim/machines/autopilot.rs`; Humpback "go to level end": 4 of 8 seeds arrive (abyssal, 1, 3, 6), 2, 4, 7
   stop at ice spires (formula as in the reference), 5 dithers below the start outpost (the reference makes path
   nodes of an outpost ten times as expensive) and stalls later: compare seeds 5 and 7 with the original. Left: flags in saves
   (`Simulation::steering_saves()` → `campaign/capture.rs`), `showsonarmarker` of location types, bot sonar report,
   flashing docking button, sonar markers for AI targets, caves, minerals; manual steering ignores the helm skill;
   **Bumps outposts at 1–3 m/s: by its source the original does the same** (`engine-steering.md` §9.7; an install test
   recomputes the original's formulas up to the contact, largest difference 0.0006 m/s²: avoidance starts 334 px away at
   3.8 m/s, stopping needs over 2000 px). It contradicts the user's memory: one try in the original is needed. User 2026-12-22, from memory of the original: its autopilot also gets
   confused at ice spires and does not always find a good path, but does not seem to hit outposts. Coordinator compared
   by reading, no difference found: exit point (outpost centre), usable waypoints, node reached and skip rules, wanted
   velocity, avoidance of other subs, speed cap, submarine borders. Not compared yet: engine force and ballast while
   braking, contact between subs, where exactly the hull touches (run `autopilot_install`, it prints every contact).
   Trace 2026-12-22 (Humpback, seed abyssal, end outpost only 1545 × 723 px at 66048,46600): the path's last node is
   66040,46591, i.e. inside the outpost, the one before the hit 65498,45965, 285 px below it, while the sub's top is
   487 px above its centre; avoidance starts about 200 px before contact at 1.5–3 m/s, too late to brake. Next: who
   owns those nodes (outpost ring, tunnel end), whether the original's links there are obstructed
   (`level-generation.md` §21.5), and the same run with a full-size campaign outpost.
   `enemy_ai::disabled_enemy_ai_does_nothing`: FIXED in the test. The fixture's light human is seen from about 290 px only,
   and a monster drops a target beyond that range (as in the reference); the test measured the drift, not the switch.
0-o. **Lighting, shadows, shaders (user request 2026-12-22): DONE, accepted by pictures and tests, not yet seen in the
   window.** `docs/audits/2026-12-22-parity-lighting.md` (§12 = state of each fix; the light limit A10 works since S3). The user's whitish line at the hull:
   turret lights were drawn a second time without the barrel's rotation and lit the white rim of the shell texture;
   fixed, sea and hull near turrets are darker now, as in the original. No reflections or normal maps exist in the
   original. **Left**: sight fade at round start needs the opening camera pan (C3,
   with P2); worn sprites not clipped under suits (E5); greyed DLC covers in the settings (E6); helmet lights are drawn
   but no simulation parts (power, signals, fade at death; `exosuit`, `clownexosuit` dark); saved light ranges; to look at
   in the window: breach glow, docking, half-open door, ruin walls, turret beam across the hull, text labels on racks.
   `humpback_conditionals_evaluate` (vent fans) failed because nobody switched the reactor on (batteries off in the
   file; the last commit measures the same, no regression): the test now powers the reactor up.
0-q. **User request 2026-12-22: the launcher looks like AI slop; redesign it visually** — DONE, look accepted by the user
   2026-12-22 (ARCHITECTURE §14 describes it). Green enamel, engraved plates, a red start key on every tab, the boat
   from the icon on the Play tab; the original's title art is no longer shown. Layout and contrast tests in
   `abyssal-launcher`. Also fixed: debug builds of the launcher panicked on the first frame (texture deltas not cleared).
0-p. **Code mods (user question 2026-12-22, phase 7; Workshop survey: 635 items from the most-subscribed and code-mod
   searches, public Steam pages).** LuaCsForBarotrauma 729k subscribers. Of the 130 most subscribed about 30 name Lua,
   C# or LuaCs; 4 name C#: LuaCs itself, Soundproof Walls 2.0 (247k), Item IO Framework (60k), Material IO (50k).
   Next C# ones: ConditionBarsForInteractionLabels 35k, Hull Deformation 22k, In Game Character Customizer 20k,
   BaldFix 17k, Hunter's Genetics 17k, Barotrauma 3D 13k, Advanced AI 11k. Descriptions only, files not looked at, so
   C# use can be higher. Some new mods use the game's own C# plugin system (1.15, no LuaCs).
   **Decided by the user 2026-12-22, order inside phase 7** (ARCHITECTURE §18): content mods, one hook registry, Lua,
   Rust/WASM, C# last for a list of mods (first candidate: Soundproof Walls 2.0). Rust mods: folder `mods/`.
   Every code mod (Rust, Lua, C#): a switch in the launcher, off by default (user, ARCHITECTURE §7.5).
0-n. **Second parity audit (user request 2026-12-22): `docs/audits/2026-12-22-parity-submarine.md`**, 152 findings, 143
   confirmed by reading both sources, none seen in a running game. All belong to phase 5; tick them in the report.
   Packages for the next agents:
   - **S1 weapons: DONE** (accepted 2026-12-22 by tests, not yet seen in the window; `tests/weapons_parity.rs`). Left: shots at
     level objects with wall damage (no solid body), one call for a single ice wall in `round/level.rs`, `OnUse` of motion
     sensors (`clown.xml`). To see in the window: flak next to monsters, depth charges, loaded railgun shells, thrown grenade
     in water, one hit per crowbar swing, stronger knock-back, harpooned targets slowing down, spear taken out of a wall,
     chaingun barrels, charge glow, frame rate in big explosions (75 sparks per frag grenade instead of 19).
     Gotchas: delayed effects without `disabledeltatime` apply 1/60 of their value; a recovered spear keeps acting on its
     last victim until it hits something else; both as in the original.
   - **S2 bots and monsters, with A7 and A8: DONE in code** (accepted 2026-12-22 by tests, not yet seen in the window; the
     audits mark `[x]` tested, `[~]` without a test of its own: 32 entries). Left: circling (A14), patrol and play-dead
     poses (A15), held weapons of monsters, return from the abyss, pets; bots spotting enemies outside (A11) and
     crouching (A12) went to P1. To see in the window: crawlers leaping, spinelings shooting; the crew following into a
     docked outpost and back; a bot washed out coming back; bots reloading and not hitting friends; aiming in water and on
     ladders. Gotchas: with waypoints about 4 m apart a bot paces at an open door (the original's 2 m rule), so test
     scenes need dense waypoints; two workspace copies must not share one cargo target folder.
   - **S3 submarine: DONE in code** (accepted 2026-12-22 by tests, `tests/submarine_parity.rs`; not seen or heard in the
     window; W2's dust and O2 were wrong findings). **Left**: **the contents of linked submarines (drones, shuttles) are not saved**, only place and "left behind";
     motion sensors ignore level walls and other subs; G3 (item 7c); G1, F1, F2 are in item 7a.
     Also fixed: outpost corridors started with 30 % air, `play --outpost` had no power, shuttles stayed behind in a level,
     an effect without an inventory dropped its item in the world. Confirmed by tests: fire spreads in outposts (flames,
     smoke, damage), an outpost powers a docked sub (0.96 of nominal) and refills its oxygen.
     To see and hear: a breach, a wrecked door, weld seam, crowbar; sonar layout, pings, passive mode, jamming; docking shake;
     reactor alarm, fabricator hum; the light limit at a low value.
   Specs to correct first: report section 15 (`ragdoll.md` §12.1, `animation.md`, `ai-enemy.md`; test `warm_up_scene`).
   Not compared: the Farseer solver, sub-to-sub impacts, pets, network, DLC.
0-m. **Difficulty settings and Jovian radiation (user question 2026-12-22).** Compared with the reference. Fine: start
   money, shop prices, mission reward and experience factors, mission limit, start items, hostility in map generation,
   the radiation's advance per world step, radiated outposts, locked gates. Had no effect: vitality of crew and
   others, oxygen, fuel, repair failure harm, `WorldHostility`/`LevelDifficulty` conditions (infections from bleeding
   on High+): `sim/difficulty.rs`, DONE and tested; event difficulty by hostility too (EC1). Radiation harm on the way:
   `campaign/radiation.rs`, written, tests pending. Left: husk warning setting (no husk messages yet), pat-down probability (no pat-downs yet),
   shipyard price factor (with the shipyard).
0-l. **Feature request (user 2026-12-22): an autopilot that goes round ice spires.** The original's path ignores them
   and the sub is only pushed back, so it gets stuck. Plan: a separate setting beside the original's behaviour: path
   costs from damaging cells near the route, a detour through side tunnels, and a stop with the warning where nothing
   fits; needs an ADR (own behaviour, single player and host only). Default on or off: ask the user.
0-g. **Characters moved faster than in the original (user report 2026-12-22): DONE** (not yet seen in the window).
   Bare speeds were right; nothing slowed anybody down. Now: suit gaits (`<TriggerAnimation>`, animation.md §3.9),
   foot/hand injuries, limping, afflictions, `DisableRunning`, worn stats (combat suit +20 %, abyss suit −20 %):
   `characters/slowdown.rs`, `CharacterHealth::worn_stats`; test `a_suit_and_injuries_slow_a_human_down`.
0-x. **User reports from play, 2026-12-22 (after the commit of phase 5)**:
   1. Tab menu, mission tab: the location's type lies on its name (Russian, 1920×1080). Cause: heights came from the default
      font, not the text's own; the location's picture at the right was missing too (`tab-menu.md` §6.2). Changed in
      `hud/tab_menu/{build,campaign,mod}.rs`, `view/tab_campaign.rs`; test `the_mission_tab_shows_the_place`.
   2. Store: after "Purchase", the window that asks "buy now or deliver to the submarine" closes by itself as soon as the
      cursor moves onto it. Cause: not the cursor; the store recounts the items aboard every 1.5 s, and a changed count
      rebuilt the screen without the box. The rebuild now waits for the answer (`screens/store/mod.rs`; the shipyard had
      the same fault).
   3. Starting outpost of a new campaign: buying welding fuel and a fuel rod does not complete the task, and the player
      cannot leave the outpost. Cause of the first: `CheckPurchasedItemsAction` always answered no (never connected to
      the store). Connected now (`sim/events/campaign.rs`, `campaign/facts.rs`). Why the label to leave stayed away: point 12.
   4. Leaving while skipping the tutorial tasks: the question stays after the first click on its answer and closes only at
      the second, or never lets the tutorial be skipped (the text does not change, user's picture). Cause: a released
      mouse button counted as a click in every part of the interface that got the release, also where it was not pressed.
      The terminal below the question still had its mouse on "undock" and asked again. A release now counts only where the
      press was (`ui.rs` `input`, `viewer.rs` `hits`); this concerns **every window above another one**.
   5. HUD message on a reputation change shows a placeholder: "Репутация: [value] Коалиция Европы -1". The number now takes
      the placeholder's place (`view/campaign.rs`).
   6. People of the outpost walk into the player's docked submarine, put on the player's things and take them. **Fixed.**
      **When (user, 2026-12-22 20:1x)**: the outpost's walls are shot through and its rooms fill with water; then they take things.
      Reproduced with every outpost room 85 % full: the water carries residents through the docking port into the dry
      submarine. There they stayed for good: `idle.rs` `suitable_subs` accepted any submarine the bot stood in, and rooms
      farther than 2500 (weight 0) were no candidates at all. Now they go home as in the original (`ai-human.md` §13.2 step 8,
      §13.3; test `a_resident_goes_home_from_the_players_submarine`: 7 s). While the outpost is under water they stay aboard.
      **Ban (user decision 2026-12-22, deviation)**: aboard a player's submarine they find nothing to take, not even diving
      gear (`AiTweaks::dwellers_leave_players_items`, `ai-objectives.md` §11.2; test `a_resident_aboard_finds_nothing_to_take`,
      which also shows that the original's rule finds the player's things). Escorted people are exempt.
      Also fixed: "refuel items" (`objectives/loading.rs`) chose from every docked submarine. `npcs.rs` logs who of the outpost
      comes aboard or takes something there (`RUST_LOG=info`, lines "outpost:").
   7. Messages about skills, experience, money and reputation belong above the character, floating, not at the top of the
      screen with the red notices. Written: `hud/character/floating.rs` (`character-hud.md` §10.7; the numbers of one
      kind add up), used for all campaign messages. Also wrong before: a skill message showed the new level ("+17")
      instead of the gain ("+1").
   8. Conversations cannot be clicked on any more (**regression** of the fix of 4: the press never reached them, only the
      release). Cause: a conversation clears the held buttons every frame; the viewer now remembers the pressed mouse buttons by
      themselves (`mouse_down`). The camera no longer follows the mouse while a conversation or the command interface is
      open, and the character sits at 40 % of the height during a conversation (`camera.md` §3 step 4, §5).
   9. The discharge coil could not be heard. A status effect's sounds are only decoded when the effect first runs, and that
      first time stayed silent (`audio/weapons.rs` `effect_sounds`), so rare one-shot sounds were affected. Now such a sound
      waits up to a second for its file (`Waiting`). `a_vanilla_coil_draws_its_arcs` checks that the discharge asks for its
      sound; hearing it in the game is not checked yet.
   10. The hint box did not close at "Hide" when "disable hints" was ticked: with the hints off, `HintView::frame` stopped
      before the box had slid out. Fixed (`HintBox::visible`); test `a_hidden_hint_slides_out_with_hints_off`.
   11. Vertical corridors of outposts had no ladder (picture: a tall shaft with a fan, a person sits at its bottom). Ladders
      were never extended to the module above: the hatch cover that the generator disables still counted as a wall
      (`outpost/build.rs` `align_ladders`, spec `outpost-generation.md` §12.8). Fixed; `vanilla_outposts_generate` checks it.
   12. Coming up to the submarine, the yellow "leave the station" label did not appear at the top of the screen (user,
      2026-12-22 20:5x). Cause: the first outpost's objective "leave the outpost" is marked `canbecompleted="false"`; the mark
      was lost between the event engine and the interface, so the label waited for it for ever. Fixed
      (`ObjectiveView::can_be_completed`, `SyncRow::can_complete`); tests `what_cannot_be_completed_is_not_waited_for`,
      `the_way_out_opens_after_the_first_lessons` (install, plays the lessons through).
   13. The tutorial's task "man a gun" is not completed although the player used a turret and fired it (user, 2026-12-22).
      As in the original it waits for an **order** (`operateweapons`) to anybody of the crew. The original shows this by
      flashing the order in the command interface; ours did not. Written: `CommandWheel::highlight` (`event-actions.md`
      §11.6; test `an_event_points_at_an_order`); not looked at in the game yet, the nodes do not bounce.
   14. The tutorial's task "move the submarine" is not completed either (user, 2026-12-22 21:1x). In a real level the whole set
      of tasks runs and this one completes 42 m from the outposts (`leaving_the_outpost_completes_the_move_task`): **not
      reproduced**, cause unknown.
   15. Soft blue-green moving patches of light on the back walls inside an outpost (picture, user, 2026-12-22 21:1x): the glow
      of background creatures behind it. It was drawn with the characters' lights, after the rooms are closed off from outside
      light. Fixed: `CharacterFrame::background_lights`, before the hull fill (`world-rendering.md` §4.5 step 3); test
      `creature_light_stays_behind_the_hull`.
   Where the crew starts (user's question, 2026-12-22): as in the original the whole crew starts in the outpost if the submarine
      is docked to it, it is not hostile and its parameters allow it; else in the submarine (abandoned outposts, the last ones).
   16. The plasma cutter's working sound is not heard in water (user, 2026-12-22 21:4x). By the game's data it has one, in air
      and water alike; with the head under water every sound is muffled (600 Hz low-pass, same as the original), the cutter
      from -16 to -25 dB, so quieter but audible. Found by reading and fixed, not listened to in
      the game yet:
      - `sim/audio.rs` `item_audio` took the place of an item that was once picked up from the floor from its switched-off
        body, which stays where the item lay: its loop is out of range as soon as the holder is 7.5 m away. Whether this is
        the user's case depends on where the cutter came from. Test `a_tools_sound_goes_with_its_holder`.
      - `audio/mod.rs`: only `Holdable` and `RepairTool` played `OnUse` for a use; underwater scooters, the sprayer, buttons,
        levers and switches were silent (`sounds_on_use`, `world-audio.md` §6.6-§6.7).
   17. Circuit box window: only zooming works (user, 2026-12-22 22:0x). The middle button pans, but it is also the default key
      of the command interface, which opened over the box: the item flag `disablecommandmenuwhenselected` was not read. Alt +
      left button pans too; the movement keys of the original were missing. Fixed, not tried in the game yet: the flag and
      "mouse on an inventory" (`CrewModel::command_key_off`, `crew-and-orders.md` §7.1), the keys (`circuit_box.rs`,
      `circuit-box.md` §8.1).
   18. The arrows of the markers at the edge of the screen are wrong (picture: the red medical cross has its arrow above it,
      pointing left; user, 2026-12-22 23:0x). The arrow's picture points up and the original turns it a quarter further; ours
      did not (`indicators.rs` `place`, used by every such marker: orders, broken items, events, crew). Fixed; test
      `the_arrow_points_at_its_target`.
   Points 19–21, 24 and 25 are built and their tests pass (2026-12-23 00:2x); not seen in the game yet.
   19. Deconstructor and fabricator windows: dragging an item out moved the window; the expected results did not refresh after
      more was put in (user, 2026-12-22 23:4x). The press on a slot also started the window's drag, so the window followed the
      mouse and the item fell back into its slot: `MachineInput::on_inventory`. The result list was vertical, so only the first
      kind was seen: now a row, counts as `campaignstore.quantity`. Tests `a_press_on_a_slot_does_not_drag_the_window`,
      `deconstruction_results_stand_in_a_row`.
   20. Full output (user remembers that the original stops). By the reference the original's **deconstructor does throw the
      results on the floor** and goes on; only the fabricator refuses to start. Ours is the same, except that condition and
      quality were set after placing, so an item could miss its stack and fall: fixed (`spawn_prepared`), test
      `good_items_stack_in_the_output`. Stays as in the original (user, 2026-12-22 23:57).
   21. Bots did not react to a plasma cutter or a welding tool: damage of status effects was never reported to the AI
      (`effects/apply.rs` `report_hurt`), and the attacker's memory did not count and fade as in the original
      (`reactions.rs`, `ai-human.md` §6.4–§6.5). Test `cutter_damage_is_reported_as_an_attack`.
   Points 22 and 26 to 39: built and tested 2026-12-23, in the same commit as the rest of 0-v; not seen in the game yet.
   22. A suit or mask put on by the player stays on after switching to another character (user, 2026-12-22). Measured on
      Humpback (`gear_comes_off_after_the_player_switches_away`): a free bot takes a suit back in about 30 s, a mask within
      5 s. **With an order or a priority of 50 and more (steering) the suit stays for good**: the original drops it there,
      ours keeps it by the user's earlier decision `return_diving_gear`. A wait order keeps the suit in both. The mask goes
      into the pocket always, unless the inventory is full. **Decision of the user
      (2026-12-23)**: a busy bot too puts it into a free locker; without one it drops it. Fixed.
   23. In a diving suit not all sounds are heard (user, 2026-12-22). By the code the rule equals the original's: a worn suit
      sets `LowPassMultiplier` 0.2 and every world sound is muffled at 600 Hz (`world-audio.md` §4.5), same filter. **Open**:
      find out which sounds, with `RUST_LOG=abyssal::view::audio=debug`.
   24. Flames and muzzle flashes are apart from the barrel (tools and weapons; user, 2026-12-22 23:5x: as in the original).
      Two causes found by reading: the place was measured before the submarine moved in the tick but turned into the
      submarine's frame after it, so in a moving submarine every flame lagged (`viewer.rs` `before`, `weapons.rs`,
      `repair_tools.rs`); the light of a tool stood at the end of the tick while the tool is drawn between ticks
      (`drawn_pose`). Not seen in the game yet. On a submarine that does not
      move the place equals the drawn barrel to 1 px (`the_flame_starts_at_the_drawn_barrel`).
   25. A bot said of itself that it is hardly wounded and repeated the line all the time (user, 2026-12-22 23:59). The
      original never says it of itself and once per wounded; fixed (`rescue.rs` `first_word`), test
      `small_wounds_are_mentioned_once_and_never_ones_own`.
   26. Characters an event wants examined had no yellow mark with an exclamation mark (user, 2026-12-23 01:5x). The mark is for
      near by (range -100 to 500), ours used the range of the other icons, which are seen from afar, so it never showed
      (`markers.rs` `visible_range`). Fixed, test `the_examine_mark_is_seen_near_by`.
   27. The deconstructor shows which materials will come out but not how many (user, 2026-12-23 02:0x, with a picture). The
      number's box was too narrow with the style's padding. Fixed, install test `deconstruction_counts_are_shown_whole`.
   28. The output slot of a fabricator blinks while it works, once at least one finished item lies in it (user, 2026-12-23
      02:1x, with a picture: steel). In the original it flashes only while the machine stands still; ours kept the flag when it
      started (`fabricator.rs` `flash_output`). Fixed, test `the_output_flashes_only_while_the_fabricator_stands_still`.
   29. A mineral mission shows `[resourcename1]`, `[resourcequantity1]` and `[handoverpercentage]` in its name and description
      (user, 2026-12-23 02:3x, picture of the mission list). The rule (`missions.md` §7.6) was never coded. Now in
      `missions/texts.rs` (`resources`, `name`, `header`, `plain`) for the map, the Mission tab, messages, the summary and the
      sonar. Fixed, tests `mineral_missions_name_what_they_want`, `no_mission_text_shows_a_variable`.
   30. The status monitor shows a piece of the outpost beside the submarine (user, 2026-12-23, with a picture). The blueprint was baked
      from the whole scene; now only from the sprites of the monitor's own submarine (`blueprint.rs` `baked`). Fixed, test
      `only_the_monitors_own_submarine_is_baked`. A docked shuttle is still not shown (known gap, spec §4.2).
   31. Characters sometimes pick up empty fuel rods of the reactor for no visible reason (user, 2026-12-23). Tidying is
      as in the original: the reactor's operator drops the spent rod, then somebody puts it into the reactor cabinet. Ours also
      took the reactor itself for the best storage (`unequip.rs` `find_container` read what fits, not `containablerestrictions`),
      so a rod could go back in and be dropped again without end. Fixed, install test
      `a_spent_rod_is_not_put_back_into_the_reactor`.
   32. The welding tool is not heard at all in a diving suit (user, 2026-12-23; the first example for point 23). **Not
      reproduced**, cause unknown. Checked link by link: the tool reports a use in each tick, with and without a suit
      (`a_tool_works_in_every_tick_with_and_without_a_suit`); our mixer plays its loop at -25.5 dB, muffled at -33.1
      (cutter -17.7 and -27.0; `a_muffled_tool_is_still_heard`), what a 600 Hz filter must leave. So it is duller and
      quieter, as in the original, and small loudspeakers hardly play what is left. Next: the user listens in the new build;
      if it is still silent, `RUST_LOG=abyssal::view::audio::out=trace` shows whether the voice starts.
   33. There is no sound when an item is picked up (user, 2026-12-23). The original plays the interface sound `PickItem` for the
      own character; ours only in the inventory window. New event `InteractionEvent::Taken`. Fixed, test in
      `picking_from_containers_and_the_floor`. The interface sounds are not muffled by a suit.
   34. The swimming sound is missing too; the user asks to check **every sound and the music in a diving suit** (2026-12-23,
      with points 23, 32, 33). **Open.** Compared by reading: muffle rule and 600 Hz filter, pool of 32 voices, water ambience (the
      swimming sound is this ambience, louder with the speed of the body while the head is in water), compression: all equal
      to the original; music is never muffled. The filter leaves the welder at -31.9 dB instead of -24.3, so audible.
      Next: a run that lists every voice with its gain while a suited character swims and welds (needs a build).
   35. A character floating in water does not turn after the mouse, it hangs stiff (user's question, 2026-12-23). Compared by
      reading: as in the original. In water the body turns to the mouse only while aiming; without movement only the head follows
      it within the neck's limits, legs and hands float slightly; the facing changes by swimming. Nothing changed.
   36. Do bots change empty tanks in the suit, welder and cutter, and reload weapons (user's question, 2026-12-23)? Compared by
      reading: yes, as in the original. Suit: at 0 % (below 10 % the bot already goes to safety; quirk of the original), own
      spare first, then the submarine's. Welder: before welding. Weapons: from the inventory, then fetched, in combat only.
      Cutter: bots use it only as a weapon, then it is reloaded like one. Fixed: with no good tank left a bot took an **empty**
      one (`diving.rs` `LEAST_AIR`), did not take gear or tanks of others in an emergency, and could not clear a wrong tank
      out of the welder. Fixed, install tests `a_suited_bot_changes_its_empty_tank`,
      `a_welder_without_fuel_gets_a_new_tank`.
      Also compared (user, same night): masks follow the same code as suits; battery weapons (stun baton, coil rifle,
      scrap cannon) are reloaded like others, but not the arc emitter (its weapon component names no battery); an empty
      battery of a scooter is changed from the bot's own pockets only; flashlights and hand-held sonars are never
      recharged by bots, in the original either. No differences found, nothing changed.
   37. **Decision of the user (2026-12-23)**: bots also change the empty battery of the arc emitter; the original's do not (our
      deviation, `AiTweaks::recharge_unnamed_batteries`, `ai-objectives.md` §10.12). The headset was meant too, but in this
      version of the game it has no battery. Fixed, install test `a_bot_changes_the_battery_of_an_arc_emitter`.
   38. The health window showed dozens of small icons over the body, and noise instead of the icon in the list (user,
      2026-12-23, with a picture). It was one buff ("Вдохновитель"): its icon is a cell of the talents' sheet (`sheetindex`),
      and `hud.rs` read only `sourcerect`, so the whole sheet was drawn, on the health bar too. One reader for all now
      (`crew.rs` `icon_source`, also used by `machines.rs`). Which conditions the window shows equals the original. Fixed, tests `an_icon_is_one_cell_of_its_sheet`, `affliction_icons_are_cells`.
   39. The texture compression setting says "(recommended)" in the game and the launcher, with a tooltip of ours (user,
      2026-12-23: BC7 saves much and nothing can be seen; the original's text warns of artifacts, which its DXT5 has). Keys
      `settings-recommended`, `settings-texture-compression-tooltip`; layout: `the_graphics_page_fits_in_every_language`.
   40. The effect "Вдохновитель" disappears and an empty circle takes its place (user, 2026-12-23, build `2330ef3`). The circle
      is the original's "+N" button: `hideiconafterdelay` effects move under it after 5 s. Its text was black on black (colour
      of the button instead of the `GUITextBlock` inside its style), and the hidden icons closed while the mouse crossed the
      gap to them. **Fix written, not compiled and not tested** (the user stopped the build): `hud/character/health.rs`
      `button_text_color`, `hover_area`, two new tests; `hud/character/mod.rs`; spec `character-hud.md` §6.5.
      Asked: the talent reaches the captain too (`allowself="true"`; `friendly_crew` includes the owner), read in the code.
   41. The original shows a blue message with the location at the start of a round, ours does not (user, 2026-12-23). True: the
      lines of `round-flow.md` §6.1 steps 1–2 (outpost: "Location: X"; journey: biome, "Destination: X", "Mission: Y") were in the
      spec only. Written: `view/round_lines.rs`, shown once per round by `CampaignHud::notices` through the message queue that was
      there already. Not seen in the game yet.
   42. Found by a test (2026-12-23): two threads that compress the same picture at once wrote one temporary file; an entry of the
      texture cache could fail or be damaged. Fixed (`texture_load.rs` `put`), test `many_can_store_the_same_entry_at_once`.
   43. The original's console remembers the commands that were typed, and what they switched on stays on in the next mission; ours
      forgot both with every round (user, 2026-12-23): ours was made anew with every screen. Fixed: `ConsoleCore::memory`/`recall`,
      `play/console.rs` `ConsoleFeed`, `view/console.rs` `KeptSwitches`; rules: `debug-console.md` §15.5. The line of sight and the HUD
      come back with a new round in the original too. Not seen in the game yet.
   44. The original seems to give more experience for a finished mission than ours (user, 2026-12-23). Compared with the user's
      saves of the original (`Harbor2.save` and its backups): **equal**. One journey: 5300 mk and 490 experience for each, ours computes
      252 + 148 + 90 for the same three missions (test `missions_pay_what_the_original_pays`); the first mission brought 144 in both
      games. Levels (450, then 500 more each) and the other sources of experience are the same too. Nothing changed.
0-w. **Final gate of phase 5, passed 2026-12-22 19:19**: fmt, clippy `-D warnings`, i18n-check, license-check; all ordinary tests
   (2864); every ignored install and graphics card test of the workspace in release, except
   `mods_hash_to_their_expected_hash` (needs a folder of mods, `ABYSSAL_TEST_MODS_DIR`). Parts that later edits did not touch
   ran before those edits. The release build starts: main menu, and Humpback at an outpost (7.0 ms a frame at 1920×1080).
   Gotcha: build many install tests with `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` and in a
   target folder of their own, else 50 minutes instead of 12; the slowest are `ai_install` (16 min) and
   `level_events_install` (14 min): run them beside the others.

0-e. **Cursor audit (user request 2026-12-22)**: `play/input_queue.rs` remembers the pointer, so every new screen
   (main menu, round summary, round HUD) and a rebuilt menu (resolution change) shows the cursor at once; the HUD,
   store and pause cursors follow the pointer whoever takes the mouse; closing a menu hands the position back; a
   crosshair (turret, aiming) gives way to the cursor over every GUI part, not only the inventory; the main menu's
   cursor moves while a campaign is prepared. Loading screens draw no cursor, as in the original. Not yet seen in
   the game window. Asked again 2026-12-22 and checked by reading the code of every window: only the slides at the
   campaign's end had none although the original shows it there; fixed (`play/ending.rs`, `round-flow.md`), its test and
   those of the map, prompts, services and hints pass (29; `the_summary_fits_in_every_language` failed in the 15:22 build
   while leftovers A were changing the summary: run it again after their report). Without a
   cursor as in the original: loading, the slides at the campaign's start, a crosshair, `togglehud`.
0-d. **Quests (user report 2026-12-22)**: DONE below the window: conversation → mission at the location → "mission
   unlocked" box, saved and loaded (`abyssal-content/src/missions/`, `abyssal-world/src/map/missions.rs`,
   `campaign/{mission_action,event_requests}.rs`); reputation, money, skill, path and combat actions work. Checked on
   a copy of the original's 1.13.4.0 save: 9 missions come back, only `worldstepssinceunlocked="-1"` is added, as
   1.15.40.0 does. A mission just taken is not in the Mission tab (original rule); it will be on the map screen.
   Behaviour changes: events are seeded with |seed| (levels with a negative seed hash pick other events than before);
   a missing bool in `CheckDataAction` counts as false. Gotcha: `SetDataAction` metadata still lasts one round only.
   **Notice board** = the outpost flyers (`opdeco_hrflyers`): campaign-gated items could never be focused; now they
   can (`npc-interactions.md` §6.6; prompt, icon, install test `the_notice_board_offers_a_job`). **Encounters** are
   selected as in the original, but events ignored outpost module tags (NPCs and items spawned in random rooms,
   module triggers never fired): the tags now reach the events (`Simulation::set_outpost_module_tags`).
0-c. **"Leave outpost" menu (user report 2026-12-22)**: the frozen cursor over the destination picker is fixed
   (`view/viewer.rs`; the picker took the pointer moves), not yet seen in the game window. **Open: "not all of it is
   translated"**: every text key of the button, picker and round summary exists in the Russian texts, and place names
   such as "Echion Linea" are Latin in the original's Russian too; ask the user for a screenshot.
0-b. **Two lamps on one another (user report 2026-12-22, images/64.png): fixed**, not yet seen in the game window:
   the glow sprite, light-map sprite and light texture of a turned lamp now turn with it (`view/scene.rs`, test
   `light_sprites_turn_with_the_item`).
0-a. **Handcuffs (user report 2026-12-22, images/63.png): done, not yet seen in the game window.** Locked hands
   (`cpr-and-dragging.md` §2.6): `Ragdoll::lock_hands`, pose in `characters/humanoid.rs`, own inventory locked in the
   HUD. Left: turret AI skipping cuffed enemies (no auto-operate yet), escort/prisoner escape (`ai-objectives.md`
   §16), "bots break free of dragging" (not for cuffed ones), held items dropped on death (not done for anybody),
   guards spawning handcuffs when they have none.

P6. **Play-testing fixes 2026-12-21 (uncommitted):**
   - **Phase 5 code:** single-player save format (`abyssal-formats/src/save/`, byte-exact XML in
     `abyssal-xml/src/lossless.rs`; user saves round-trip, U1/U2 pass; not wired into the game loop: needs the
     campaign model, save-format §12.11) and outpost generation (`abyssal-content/src/outposts/`,
     `abyssal-sim/src/outpost/`; 72 vanilla outposts generate; `abyssal outpost --seed 3 --location-type City`,
     `abyssal play --sub Humpback --outpost 3 --location-type City`; level placement and NPC spawning not done,
     outpost-generation §26).
   - **Bots:** idle arrival and go-to arrival now ignore the path's dirty flag and the go-to "arrived in hull" only
     applies to hull targets (fixes bots turning back and forth at a hull centre, the user's "circling bot");
     indoor wander measures wall distances every update from the bodies found every 1 s; spacing between standing
     idle bots (§13.5 steps 2–3); climbing close-enough rules for hatches and static items. Abyssal deviation, user
     decision: `AiTweaks::crew_seeks_safe_hull` (on by default; `Simulation::set_crew_seeks_safe_hull`) lets crew
     bots inside use the best-hull search and walk to a safe hull (the original only escapes in-room, ai-human
     §23 item 1). Specs updated (ai-human §13.2, §14.4, §15.2–§15.3, §23 item 1, implementation status;
     ai-pathfinding §7.6) and ledger notes added.
   - **Diving gear return** (Abyssal deviation, user decision): `AiTweaks::return_diving_gear` (on by default;
     `Simulation::set_return_diving_gear`): gear goes back to the container it was taken from
     (`GearOrigins`, recorded in `items::take_and_equip`), is never dropped while the bot is busy or no container
     is reachable (only when suffocating in a suit); ai-human §7.4. Test `bot_returns_a_suit_to_its_locker`.
   - **Pump water** now skips auto-controlled pumps (signal lock timers, ai-objectives §6, was missing): all
     Humpback pumps are signal-driven, a bot kept switching pump 406 against its circuit. Test
     `bots_leave_auto_controlled_pumps_alone`. Doors with buttons: `follower_opens_a_door_with_buttons` passes
     (no bug found).
   - **Repair targets** now apply "repaired by another" when the loop picks targets (ai-objectives §4.1, was
     only in the repair-item priority): two repair orders no longer send two bots to one box
     (`two_repair_orders_do_not_share_one_box`). Gear origin is recorded when a bot takes the item
     (`items::remember_origin`, also from get-item); `fetched_masks_go_back_to_their_cabinets`.
   - **Idle in forbidden rooms** (Abyssal deviation, user decision): `AiTweaks::leave_forbidden_rooms` (on by
     default) shortens the idle target timer to 1 s in a forbidden room without a path (ai-human §13.2 step 9).
     The install test `idle_bot_leaves_the_ballast_tank_soon` does not tell it apart from the original (both
     leave at once after a teleport); the user's case (Lola after a fix-leak in the ballast) is not reproduced.
   - **Reactor:** an independent re-derivation from the reference reproduced reactor.md §17.1–§17.3; fixed the
     near-zero power epsilon (1e-4) and the f32 form of the failure-timer step (spec §4.2, §8.1, code).
   - **Texts:** duplicate translation keys pick one variant per language load (`TextStore::get_pinned`,
     texts.md §3.2): the diving suit locker's two Russian names no longer alternate.
   - **FPS counter** (`fpscounter`) sits right of the top-left crew/command/tab buttons in game and has the
     original's physics line (simulation ticks in the last second, red below 60, shown once the round ran > 1 s;
     `console-overlay-physics`).
   - **Equipment tooltip lines** (inventory-hud §9.4): damage protection per affliction and skill bonuses of
     wearables, as the original shows them (`abyssal-ui/src/hud/inventory/equipment.rs`; install test
     `equipment_lines_install`).
   - **Wear vs hold** (inventory.md §16.2 c/d): slot rules already matched the spec (a suit dragged to the hotbar
     is worn, as in the original; pick it up with the Use key or double-click a worn suit to hold it). Real bug
     fixed: `OnWearing` effects ran while a suit was merely held (now `Inventories::is_worn`).
   - **Crosshair**: placed from this frame's camera, pose and mouse (`CharHud::place_for_frame`; was one frame
     stale). A settled aim still shows the cross 3–10 px off the ring (barrel line vs cursor, character-hud §13.3,
     UNVERIFIED against the original: check there). Side finding to check: `equip_item` returns true for
     grenadelauncher, hmg, scrapcannon, autoshotgun, assaultrifle, nucleargun, arcemitter but they end up in no hand.
   - **Voronoi** (user decision 2026-12-21, level-generation §31 item 1 (b)): third-party Fortune solver ported to
     `abyssal-core/src/voronoi/` (compared with the public Joukhadar C# upstream; all notices kept, in
     `THIRD_PARTY_NOTICES.md`); the game's additions (VoronoiCell, GraphEdge flags, f32 rounding, area wrapper) are
     specified in level-generation §10 and still to implement. Spec §10.1 fixed (queue ties, .NET x64 int
     conversion, empty input, zero-length border edges, site identity).
   - **Round flow:** ADR 0021 (state machine in `abyssal-world`, background round builds on a staging World
     handed over by move, error rule for every build, menu animates during map generation); `AGENTS.md` §4
     reworded with the user's OK.
   - **User requests 2026-12-21 (in progress):** pause menu on Escape (agent: spec `pause-menu.md` + code for the
     test mode); New Game / Load Game from the main menu (after level generation + campaign map agents finish:
     implement ADR 0021 round flow, campaign session from saves, outpost round start); tutorials (after events
     and the round flow; tutorials.md covers only the menu list, running them needs a spec); sub editor and
     character editor (roadmap phase 8 pulled forward: spec agents writing `sub-editor.md`,
     `character-editor.md`; code after the phase 5 core). Tutorial runtime spec DONE (`tutorial-runtime.md`:
     Basics 38 events, Roles 110; all 33 action types already in event-actions.md; no videos in vanilla,
     D1 (a) no decoder; ADR 0021 addendum adds the Tutorial mode); its ledger notes are still to apply. Events
     engine code agent running. Video player: user decided to build it now (D1 (b)); ADR 0022 + spec
     `video-playback.md` agent running (libvpx/libopus packaging to settle). Further phase 5 spec agents
     running: `npc-interactions.md` (markers, NPC interaction types, dialogue UI), `store.md`, `talents.md`,
     `level-creatures.md`, `campaign-ui/` (map screen, hiring, upgrades/shipyard, medical clinic, round
     summary, disembark perks, campaign settings).
   - **Pause menu** DONE (`pause-menu.md`, `abyssal-ui/src/screens/pause_menu.rs`, `view/pause.rs`): Escape
     opens/closes it, game pauses, Settings overlay, Main Menu; Abyssal "Quit Game" entry (user decision).
     PulseAudio "Client disconnected" errors no longer open the console (`logging.rs`).
   - **Editor specs** DONE: `sub-editor/` (7 parts, phases E0–E10) and `character-editor/` (6 parts + fields);
     D1 (user): own folder + explicit export to LocalMods; other decisions: recommendations. ADR "editor
     sessions" needed before code.
   - **Level generation** stages 1–13 DONE (`abyssal-world/src/level/`, 108 vanilla levels generate; dump:
     `cargo run --release -p abyssal-world --example level_dump -- --seed s --params coldcavernsbasic --out l.svg`);
     stage 14+ (ruins, solid edges, bodies, meshes, spires, barriers) to do. **Campaign map** DONE
     (`abyssal-world/src/map/`; 299/299 `initialdepth` of the user's save match; save round trip byte-identical);
     spec issues §16 items 9–11 (border sites vs the 1.13.4.0 save). Duplicate param/level-data code in
     `level/` and `map/` to merge.
   - **Video** DONE (ADR 0022, `crates/abyssal-video`): rusty_vp9 + vp8-decoder + opus-pure + matroska-demuxer
     (all pass the real-time gate; frames bit-exact with FFmpeg; GPU YUV→RGB = CPU reference). Intros UTG → FF →
     Daedalic before the menu (skip after 0.5 s; `--skip-intro`; launcher Play-tab switch), H&H ending video API
     (`screens/dlc_ending.rs`, not called yet). Audio not checked by ear. Follow-up DONE: tutorial video panel
     (`abyssal-ui/src/hud/events/video_panel.rs`; `abyssal play --video-panel <file> [--video-panel-text]`),
     `abyssal play --dlc-ending-test [FILE]`, `abyssal video-frame --frame N --out DIR [FILE…]` for parity frames.
     Not done: the tutorial info box (`tutorial-runtime.md` §4.6) that opens the panel (`EventUi::InfoBox` is
     logged "not drawn yet"); campaign-end call (round-flow §15). Intro skip by Space fixed by coordinator
     (winit reports Space as a named key; now matched by its physical code).
   - **NPC interactions** spec DONE (`npc-interactions.md`: markers, service NPCs, dialogue box, mission givers;
     decisions: vanilla markers; switches on by default to keep services after event speakers and return
     merchants to their counters).
   - **Level creatures** spec DONE (`level-creatures.md`: event-set scaling, population layout, intensity gating,
     abyss monsters, background creatures complete); its four `events.md` corrections handed to the events agent;
     other cross-spec pointers (level-generation §23/§28, level-objects §6.4, save-format §5.8, game-loop §2.2)
     and ledger notes still to apply.
   - **Store** spec DONE (`store.md`: stock, price formulas incl. reputation/specials/requested goods,
     buy/sell, cargo delivery, world steps, store screen, worked price table); no user decisions.
   - **Talents** spec DONE (`talents/`, 9 files: XP/levels, trees, 45 triggers, 53 abilities, 46 conditions,
     84 stats, UI, examples; vanilla uses 38 abilities / 31 conditions / 27 triggers); an ADR for the trigger
     dispatcher is needed before code; ledger notes and cross-spec findings still to apply.
   - **Campaign UI** specs DONE (`campaign-ui/`: map screen, crew hiring, upgrades/shipyard/maintenance,
     medical clinic, round summary, disembark perks (multiplayer only in 1.15.40.0), settings table). With
     this, every phase 5 spec is written; open work is code plus the cross-spec findings and ledger notes the
     spec agents listed (not applied yet: upgrades.md §13.1/§13.2, round-flow §16.1, gui-layout carousel,
     events.md (given to the events agent), level-generation/level-objects/save-format/game-loop pointers from
     level-creatures, talents findings, sub/character editor findings).
   - **Events engine** DONE (`abyssal-content/src/events/`, `abyssal-sim/src/sim/events/`): content, runner,
     manager, most actions/checks; UI actions go out as `EventUi` (`take_event_ui()`), not drawn yet;
     `abyssal run-event --event tutorial_basic_1 --sub Selkie --sub Content/Tutorials/BasicsTutorial.sub --auto`
     runs the first tutorial step headless; 122/148 tutorial events fully supported (gaps: property registry).
     Not done: campaign/level actions, set selection, saves, network. ARCHITECTURE §4 updated (engine in sim).
     The `abyssal` bin tests did not compile at that moment (`PauseView::new` signature, round-flow agent WIP).
   - **Cross-spec findings + ledger notes APPLIED** (all phase 5 spec agents' lists; 391 ledger entries
     updated, 180 todo→studying, 4 new in utils.toml). Rejected: `DropOnConnect` is not written by 1.15.40.0
     (old vanilla subs carry it from ≤1.15.12.0); `editsubs` uses the plain loader. Still to write: specs for
     the file browser (`FileSelection.cs`) and growables. **Code fix pending:** `abyssal-ui/src/screens/new_game.rs`
     sorts ties lowercase-first; `campaign-setup.md` §10.2 now says ordinal (do it after the round-flow agent,
     which touches the main menu). The events agent's `events.toml` got 9 notes appended: re-read before editing.
   - **Round flow / New Game / Load** DONE (ADR 0021; `abyssal-world/src/flow/`, `session/`, `round/`;
     client `crates/abyssal/src/play/flow.rs`; `abyssal play --save <file>` new). New Game builds a session,
     writes the on-load save (original's folder, numbered name, no backup), generates the start outpost and
     docks; Load restores crew, skills, health, items (prefab/condition/slot only). Pause: Retry, Save and Quit
     (friendly outpost only; **writes the save as loaded, not round progress** until the sub/item writers exist;
     `.bk` backup first), Main Menu. Stubs: `round/level.rs` (until the level agent lands: level-less rounds),
     missions, events at round start, outpost NPCs, purchases, transitions, summary, game over (round-flow
     §28). Loading a save with a destination selected starts in the connection level: confirmed by the
     reference (§28 settled). Not done: docking refusal (LocationType lacks the attributes); crew list slides
     open on a loaded round (unchecked). `new_game.rs` tie sort now UTF-16 ordinal (fixed by coordinator).
   - **Specs `file-browser.md` and `growables.md`** DONE (all "spec not written yet" pointers replaced; fixes
     applied to item-containers §5.3, character-hud §10.4, status-effects OnPicked, character-editor 06 §5).
     Decisions (coordinator): ignore rename events of unlisted entries; growables D1 report+skip broken parts,
     D2 clamp flowers. **Ballast flora** spec DONE (`ballast-flora.md`: infection, growth, targets, power
     drain, damage, defence, toxins, rendering, saves, RNG; many original quirks to reproduce, e.g. stored power
     never drops so it always grows fast; cross-spec fixes in pumps §10, decals §9.1, item-sprites, fire, power).
     Not applied: ai-objectives §17 cleanup skips. **Code DONE** (`abyssal-content/src/prefabs/ballast_flora.rs`,
     `abyssal-sim/src/sim/ballast_flora/`, `crates/abyssal/src/view/ballast_flora.rs`): see it with `play --sub
     Humpback --reactor-on --dev`, F3, `ballastflora infect`, `ballastflora growthwarp 60`. All listed quirks
     reproduced; `water::update_hulls` became an exclusive system (flora runs inside the root hull's update);
     `DoorState::jammed`. Left: network/karma/hints, talents multiplier (0), level spore triggers (hook ready),
     `showballastflorasprite` command, no sub/save writer yet (element kept in memory only).
   - **Level generation stages 14–23** DONE (ruins, walls/bodies, meshes, ice, spires, outposts, barriers,
     level objects, runtime walls; `abyssal_world::level::build_level(&RoundContent, &RoundRequest, …)`;
     108 levels × mirror, 0/105 outposts unreachable). level/map duplicates merged (`level/params.rs`, `data.rs`).
     Missing: wrecks/Thalamus/corpses/beacon, resources, crush depths, outpost power-up, background creatures,
     ruin component flip, level-object grid/triggers. Spec questions in level-generation §33. Suspicious:
     `tormsdale` 156 000 px wide for seed 1537834231 with no location (outpost picks, check in abyssal-sim outpost).
   - **Event UI + tutorial properties** DONE (`abyssal-ui/src/hud/events/`, `crates/abyssal/src/view/events.rs`):
     tutorial message boxes, conversation dialog with options (input → sim verified), objective list sync,
     item/inventory/UI highlights, markers and Talk bubbles, reactor infographic. 148/148 tutorial events have
     no known gap. See: `abyssal play --sub "$ABYSSAL_GAME_DIR/Content/Tutorials/BasicsTutorial.sub" --event
     tutorial_basic_1`. Choices made (unspecified): `UseAutoDocking` stored bool; key-name colour gui.Orange.
     Left: tutorial mode itself (loader with Selkie + outpost, end/death flows), FadeToBlack, info/video panel,
     structure tint, item pulse, some UI highlights. The "hang" the user saw was a slow debug-build window.
     Crew-list shaking (user saw it in an agent window): not reproduced in the tutorial scene; open.
   - **Level in rounds** DONE: campaign rounds and `play --sub X --level SEED [--level-params ID]` run inside a
     generated level (`round/level.rs`, `sim/level.rs` `install_level` + `LevelInfo` depth, runtime walls hook,
     `abyssal-render/src/level/` pass, `view/level.rs`). User's save → coldcavernsbasic, mirrored, 1417 m.
     **`level-rendering.md` DONE** (spec; §20 lists 16 differences of our level renderer: batch grouping,
     destructible wall textures/overlay/fade, 0.8 edge factor, ambient byte truncation + flash + previous-frame
     ambient, backdrop tiling/texel steps, water particle wrap, level objects/background creatures/Background
     particles not drawn, WavePos, top/bottom barriers, aberration share, collapse). Decision (coordinator):
     invisible solid extra walls reproduced. **Queued: level rendering fix agent** (spec §20).
     Left: level objects not drawn, walls not light/LOS occluders, DestructibleWall sprites, body creation order
     (contact-order parity), level impacts/out-of-bounds/depth kill/depth damage, AI on level waypoints, sonar
     level lines (`sonar-level-content.md` §4), docking refusal. Tormsdale 156 000 px = `endoutpostmid` picked
     with unknown locations (§3.2 step 4), not a bug. Side note: some tormsdale outposts lack TurretModuleBottom.
   - **Licence: Barotrauma mods exception** added (user decision 2026-12-21, ADR 0025): `LICENSE-EXCEPTIONS.md`
     now holds two permissions (Steamworks SDK; mods made for the original game, any licence, client or server,
     content/C#/Lua; not Abyssal's own code, not the game's files, not Rust/Wasm mods). SPDX id unchanged.
     README, AGENTS §2.3, ARCHITECTURE §7.4 and the launcher About line (13 languages) updated.
   - **Rust mods in the roadmap**: phase 7 row now lists them (ADR 0007, ARCHITECTURE §7.5). Licence: third
     permission "Abyssal mods exception" (user 2026-12-21, ADR 0025 addendum): any licence; SDK/bindings built
     into a mod do not make it GPL. Multithreaded Rust mods (user 2026-12-21, ADR 0007
     addendum): declared-access mod systems scheduled with engine systems, parallel queries on per-worker
     instances, command buffers merged in list order, pure jobs; no mod-created threads. Core budget for code
     mods: ARCHITECTURE §7.4.
   - **User play-test 2026-12-21 (run7)**: (a) campaign settings window: number rows' "+" clipped ~11 px under
     the list's scrollbar. Cause: the input container is fixed size (spec §5.2, original `IsFixedSize = true`),
     laid out before the scrollbar appears; the description shrinks, the container doesn't. The original seems to
     do the same — ask the user to compare with the original before changing anything. (b) New Game crew page:
     portraits + appearance menu are stubs (`new_game.rs` header) — queued (`campaign-setup.md` §6.3–§6.6; HUD
     portrait drawing exists now). (c) High-pressure warning in the docking passage: FIXED — docking hulls had no
     `GameId`, so snapshots reported "no hull"; now they take a freed id (docking-port §8.1 step 7, same scheme
     as the gap); tests `a_new_campaign_docking_corridor_is_inside_hulls`, `a_test_round_..._is_inside_hulls`,
     `docking_hulls_carry_a_freed_id`. Port centres are 86 px apart = spec (172 × 0.5); the visible "gap" is
     drawing: docking hulls not drawn, no client occluders (§8.2 step 10), hatch red light static (scene lights
     ignore sim IsActive) — goes with the light/scene fix. Also: HUD "in pressure" ignores hull lethal
     pressure; `hull_oxygen_fraction` misses docking hulls (id index). (d) Possible: menu music starts during the intros.
   - **Items audit** DONE (`docs/audits/2026-12-21-items.md`, read-only): flashlight crooked = held item drawn at
     the latest tick while arms are interpolated (+ no real-ragdoll pose test); no light = item lights baked
     static at load (no held/moving lights), static lamps ignore sim power/IsOn; holdable never "active" (OnActive
     never runs: battery never drains, 21 items); handheld sonar: no equipped-item HUD pass, wrong display
     centre; head-worn holdables not drawn; LevelResource wrongly in NOT_COMPONENTS (shifts component indices
     for 35 items); missing components list. Specs DONE: `light-component.md` (new; worn lights DO shine — world-rendering
     §4.1 corrected), `holdable.md` §4.1 active rule, `character-hud.md` §13.8 equipped-item HUD, `sonar.md` §13
     handheld sonar, `item-sprites.md` §6.10 held drawing (position AND rotation interpolated). **Queued: items/
     lights code agent** (audit top-10 items 1–6 + docking hull drawing/occluders, hatch lights following sim,
     HUD lethal pressure, `hull_oxygen_fraction` for docking hulls). 14 H&H component types have
     no behaviour (state of the DLC: item 0-t; its source is public, no decompiling).
   - **Fixed by coordinator (2026-12-21)**: vsync/frame-limit change applies at once (shared `GuiRate` read by
     every client loop; was fixed at window creation); Escape releases a focus-on-selected item (periscope/
     turret) before the pause menu (`pause-menu.md` §1). Harpoon boxes on the Dugong's ammo shelf: ORIGINAL
     BEHAVIOUR — hidden `coilgunharpoonbox_strong` declares `primary="ammoboxcontainer" amount="2"` (probability 1)
     and the placer skips no hidden prefabs; tests `dugong_shelf_gets_the_strong_harpoon_quirk`,
     `no_harpoon_boxes_in_player_subs`; initial-supplies §7 note (UNVERIFIED in game). Russian disclaimer is now
     "неофициальная замена движка игры" and the launcher tagline "Замена движка Barotrauma" (user's wording).
     GitHub repo topics added (13: rust, game-engine, gamedev, 2d-game, barotrauma, reimplementation,
     engine-reimplementation, wgpu, vulkan, bevy-ecs, linux, windows, gpl3). Intro skip by Space fixed.
   - **Queued (user yes 2026-12-21): cargo scooter test** with the items/lights code agent: `cargoscooter`
     propulsion (force 150, water only, battery drain 0.2/s), containment (mobilebattery slot; small/medium items,
     excluded toolbelt/toolbox/bandolier/cargoscooter/largemobilecontainer), its light once item lights are drawn.
   - **Fixed after the commit (coordinator):** the drawn cursor froze while the tab menu was open (the menu takes
     the mouse, so the character HUD, which draws the cursor, never saw pointer moves): `CharHud::track_cursor`
     keeps the position while blocked (`view/hud.rs`, `view/viewer.rs`). Not yet in a running build.
   - **Sonar drawing fixed by coordinator (2026-12-21, user screenshots vs the original; reading the reference
     allowed by the user):** blips are now drawn additively (MI §7.4 step 5 — was plain alpha), the second blip
     sprite at full scale, rotation 0, jitter and distortion mirror redrawn every frame (MI §7.6 corrected),
     only the current ping's circle is drawn (§7.4 step 3; `SonarPingView::current`). Still missing (queued):
     docking-port lines and docking indicator (§7.7), sonar markers (§7.8: AI targets with labels, locations,
     other subs). The light disc around the sub is the ping circle (user: correct).
   - **Outpost brawl fixed by coordinator:** at outposts crew and NPCs attacked each other — the AI's
     `friendly` treated every other team as hostile. Now ai-human §6.1 steps 1, 5 (friendly-team table), 7, 8,
     10 (campaign NPC rule: friendly-outpost service NPCs, hostile-faction aggression) and 11; steps 2/3/4/6/9
     still need data (timer, husks, prisoners, pets, hostile team lists). Test `crew_and_outpost_npcs_do_not_fight`.
   - **Round loading tips fixed by coordinator:** the in-game loading screen picked a tip and then
     `open_for_round` cleared it; now it opens first and picks after (`play/loading.rs`; test
     `a_round_load_keeps_the_tip_picked_after_opening`).
   - **Focus texts fixed by coordinator:** a focused character's name/title keep their case (SubHeading font's
     forced upper case off, as in the original); hint lines on an opaque black background (`focus.rs`,
     character-hud §10.2 updated).
   - **User decision 2026-12-21: code agents may read the reference source for behaviour** (never copy code,
     comments or original-only identifiers; no line-by-line translation; a spec found wrong is fixed first,
     AGENTS §8.1 item 3). The split "spec agent reads, code agent doesn't" is now optional except for behaviour
     learned from decompiled binaries (still mandatory, §8.1 item 4).
   - **Outpost NPCs** DONE (step 1a of the campaign chain): `abyssal-world/src/round/npcs.rs`, `sim/npcs.rs`,
     `sim/events/round_start.rs` (event sets at round start), `view/npcs.rs`. NPCs spawn per OG §18 with AI and
     forced orders, service interactions/markers/bubbles/hints, merchant opens the store with its faction;
     HR/clinic/upgrades/sub shop show a "not implemented yet" notice (`npc-service-*`, 13 languages). Outpost
     events run (city: 27 active — verify vs original). Tutorial/entrance outposts now carry their parameters
     (they had no NPCs). Left: NPC prefab `character` elements, commander, preferred modules in idle, speaker
     follow order, Examine LOS, low-reputation lines, right-click close, campaign-interface tabs, event history
     in saves, the service windows.
   - **Crew portraits + appearance menu** DONE (`abyssal-ui/src/screens/new_game/{crew,portrait}.rs`): CPU-composed
     portraits (tint mask, attachments), gender buttons, head list with preview, sliders, colour grids, randomise in
     the job row; the chosen head/variant reach the first round (`NewCampaignSetup.appearance`, `NewInfo.head`).
     Left: tagged head textures, glow order in the head list, skills/personality rolled at round start, HUD
     portrait box still bare head.
   - **Checked (coordinator): 27 active outpost events in a city are correct.** City start (separatists +
     clowns): 8 Home & Harbor events + 19 vanilla — separatists 2 + triggeralways 1, clowns 3, clowns generic 1,
     city random 1, generic random 3, optional modules 3, missions 3, `outpostevents.research.triggeralways` 2 (no
     `locationtype` in the data, so it applies to every outpost in the original too; its events check
     `ruin_missions_completed` and do nothing otherwise). Our CreateEvents matches the reference; MinPopulation
     and OncePerOutpost are handled. Most of them wait for their triggers.
   - **DONE (user yes 2026-12-21, replaces the 2026-12-20 "baseline x86-64" decision): build for
     x86-64-v2** (SSE4.2/POPCNT, no FMA — v3's FMA could change float results and break parity). Apply after the
     running agents finish (a rustflags change rebuilds everything): `.cargo/config.toml` `-C target-cpu=x86-64-v2`
     for the Linux and Windows targets, CI, `cargo xtask pgo` (it sets CARGO_ENCODED_RUSTFLAGS, which overrides
     the config — add the flag there), ADR 0024 updated.
   - **Campaign mechanics** DONE (step 1b; `abyssal-world/src/campaign/`, `map/type_change.rs`, `sim/campaign.rs`,
     `screens/round_summary.rs`, `play/summary.rs`, `view/campaign.rs`, new spec `reputation.md`): end-round button
     (`LeaveLocation`/`EnterLocation`), destination list (stand-in for the map screen), round summary, transitions
     (outpost → connection → next outpost, docking/end biome auto-transition), game over (Quit/Load), world steps
     (stores, specials, type changes, recovery, radiation), reputation changes (NPC damage, thefts, stolen items
     at round end, per-round limits), skill gain (helm, weapons), HUD notices, **real progress saving** (lossless
     sub regeneration + crew skills/XP/health/inventories, wallet, reputation, map, stores) with `.bk` backup.
     Left: missions/rewards, summary running behind the next round, map screen, fuel/safety/left-behind prompts,
     campaign end, crew orders/creatures in saves, hull water/doors/wiring regeneration, wall-damage/witness/plant
     reputation, more skill-gain sites. `map_install` tests assume the old save folder (new saves there now) and
     need `--test-threads=1` (shared scratch name) — fix the tests.
   - **User reports 2026-12-21 (evening), queue:** outposts dark (coordinator on it: power-up §17 missing),
     guards ignore thefts/attacks + bots path through doors without access + take from inaccessible containers
     (agent running), talent tooltip shows raw `color:gui.orange…color:end` markup, console rows overlap (wrapped
     message height), animated tiles in outposts SOLVED by the outpost power-up (user confirmed 2026-12-22); check that fire works and spreads in
     outposts (burning, spread through gaps, damage, smoke, fire light) — headless test in a city outpost; the
     command wheel's shortcut ("!") node offers "operate reactor" to the mechanic (Orval Hurley) — CHECKED: original
     behaviour (crew-and-orders §7.4.2, situational, not job-filtered); user: keep as in the original. NEW: shadow
     bug — hard black vertical band between two lit rooms / the room beyond a door goes fully dark (this session's
     screenshots images/59.webp and images/60.webp under /tmp/claude-1000/-home-nikolai--------------abyssal/
     12ebf250-1622-45cc-a766-cc9806710e89/); FIXED 2026-12-22: not a regression — body-less `castshadow` structures (the
     Mule's background `piratesub10`) got a sprite-rect occluder; the original builds convex hulls only with wall
     bodies (world-rendering §4.7). `view/scene.rs` `casts_convex_hull`; tests `only_wall_bodies_cast_shadows`, install
     `no_shadow_caster_fills_a_room` (Mule, Azimuth, Berilia, Orca, Wallaby were affected). NEW: at a turret (periscope view) the normal cursor arrow is still drawn over the turret
     crosshair (images/61.webp). Agents running: guards/doors/containers (AI), shadows near docking hulls,
     HUD fixes DONE 2026-12-22 (turret cursor: the end-round controls drew a second cursor, now one cursor drawn
     last; console rows: `Ui::set_abs_size` did not resize fixed nodes; talent tooltip: component tooltips now parse
     rich text only where the original builds rich strings (talents, fabricator, store, load/new game, mod presets,
     mission difficulty; user: plain tooltips stay raw as in the original) + `%` colour extension; talent progress line
     and the deconstructor output tooltip (name + description) not done). Guards/doors/containers DONE 2026-12-22
     (security = three jobs incl. outpostsecurityofficer; witnesses call guards; arrest mode with warnings, handcuffs,
     confiscation; thefts noticed by NPCs/cameras; doors checked for access before pressing; get-item skips locked /
     no-access / illegitimate items). Left: pat-downs, structure-damage reactions, instigators, guards spawning
     handcuffs, in-game visual check of the door fix and a theft in view. App icon (user-supplied picture, 2026-12-22):
     `assets/icon/` (256/512 PNG, multi-size ICO), window icon for launcher and game (`abyssal_launcher::window_icon`),
     Windows exe icon via `crates/abyssal/build.rs` (winresource, MIT). Unreadable at 16 px; no Linux .desktop yet. Coordinator: outpost power-up DONE (power_up.rs, friendly-outpost no-wear,
     no fuel burn while docked); light count check running. open-design MCP server fails: docker not installed.
   - **Work order decided with the user (2026-12-21, after commit b05b99e):**
     1. **Campaign chain** (user: "поставь ту цепочку" — before the visual queue): (a) outpost NPCs
        (`npc-interactions.md`: merchants, quest givers, markers, dialogue) — opens the store properly; (b) campaign
        mechanics: level transitions/world steps, money, reputation changes (missions App. B, stealing, recovery),
        experience; (c) missions (`missions.md`): first those that need no level contents (cargo, rescue, monster),
        then wrecks/beacons/pirates; (d) campaign event actions (MissionAction, Reputation, MoneyAction, GiveExp …);
        (e) talents (ADR for the trigger dispatcher first).
     2. Items/lights fix (light-component.md etc.) + cargo scooter + artifacts tests + **StatusHUD** (user
        2026-12-21: the health scanner's and the engineer's info screens do not work — `StatusHUD` for the health
        scanner and the electrician's goggles; audit top-10 item 8).
     2b. **Red interaction notices** (user 2026-12-21: using a door you may not open shows no red message). The
        plumbing exists (sim `InteractionEvent::MissingItems`/`InsufficientSkills` → `view/hud.rs` red HUD
        message), so find why nothing shows for locked doors/buttons (msg on the button's `RequiredItem`?
        `AccessDenied` of doors.md §… is only a "hook"; the §3.8 rule "only the component whose hit key matches";
        events dropped before the HUD?) and cover every vanilla red notice: missing required item (ID card),
        access denied, insufficient skills, can't use here/now, item msgs — with install tests per case.
     2c. **UI open micro-freezes** DONE (ADR 0027): hitch detector (`RUST_LOG=abyssal::hitch=info`), scripted tour
        (`ABYSSAL_HITCH_TOUR=1`), GUI texture preload thread, measuring-only layout fonts + font warm-up thread,
        status-monitor blueprint decoded at round start. Worst client frame: navigation terminal 293 ms (up to
        1.5 s) → 12 ms, reactor 38 → 13 ms, battery 28 → 7 ms; render reactor 40 → 3.6 ms. Layout cache NOT done
        (worst build 3.5 ms; caching would keep widget state between openings = behaviour change) — coordinator
        decision: keep it off. GUI GPU textures 126–139 → 319 MiB with preload — coordinator decision: no byte
        budget for now (fits 4 GB; revisit if VRAM pressure shows). **Also fixed: later rounds drew the first
        round's textures** (scene generation was always 1; now `Arc::ptr_eq` too, also for the level pass; GPU test).
        `ABYSSAL_WARM=0` disables warm-up.
     3. Crew portraits in New Game; 4. level rendering (§20); 5. physics §6.8.9 fixes; 6. level contents (wrecks,
     Thalamus, beacons, resources); 7. image quality (ADR 0026); 8. editors.
   - **Queued: image quality options** (user yes 2026-12-21, ADR 0026): SMAA/FXAA post-process, supersampling
     ×1.5/×2, mipmaps; all off by default; no TAA/DLAA/MSAA/anisotropic.
   - **Level runtime** DONE (`sim/sub_level.rs`, `level_forces.rs`, `level/sonar.rs`, AI `graph.rs`): depth damage
     to walls (wall-damage §4.5/§14.8; Humpback at 4500 m: 0 → 19 486 in 20 s), `DamageDepth` for hull water,
     character pressure vs real depth, `ai/gear.rs::depth` real, depth kill, nav terminal depth warning; level
     impacts (closing speed ≥ 3, ApplyImpact, sounds, shake, first-10-s rule); body creation order (§26); sonar
     level lines on active pings; level waypoints in the AI graph. **Approximations** (spec had no formulas):
     out-of-bounds forces + dislodge check, depth-kill coordinate — now settled in `physics.md` §6.8 (new:
     impact, out-of-bounds current, dislodge, depth kill, depth damage, one impact queue, sounds); **code fix
     queued: physics.md §6.8.9 list** (OOB F = 0.5·d N from the 30 000 px margin, raw A→B normals for dislodge,
     ApplyImpact with −n (crew is thrown the wrong way now), one record-ordered impact queue, Blunt/Slash sound
     split + unclamped range, depth kill also disables characters and keeps depth damage running, two depth
     timers starting at 10 with grace gating only the wall pass, ranged damage per call). **DONE** (all §6.8.9
     items; one impact queue via a shared record counter; ice particles `view/ice_impacts.rs`; §6.8.2 f32
     rounding corrected from the reference). Left: items in ApplyImpact, pinned limbs (§6.7.6 3–5), sub–sub
     impacts, the "other body is a Structure" level branch. Not done: sub–sub/crushing impacts, pinned limbs, items in ApplyImpact, passive sonar/other
     subs, AI §8.2/§8.3/§3.3 level node rules, waterambiencevolume. l10n test args extended (coordinator).
   - **Queued: level contents agent** (after level part 2): ruins, wrecks + Thalamus (`level-ruins-wrecks.md`
     §5), beacon stations, corpses, level creatures (`level-creatures.md`), resources; ledger WreckAI is todo.
   - **Store** DONE (`abyssal-content/src/prefabs/price.rs`, `abyssal-world/src/store/`, `sim/supplies/cargo.rs`,
     `sim/trade.rs`, `abyssal-ui/src/screens/store/`, `view/store.rs`): records, prices (§14.2 table exact),
     specials/requested goods, buy/sell, cargo delivery at round start, `cargo` save element (round trip), screen
     matched to the user's original screenshot within a few px; layout test keeps every price inside its row.
     Open it: load a save, F3, `abyssal.store [key]` (stand-in until outpost merchants exist). Left: merchant NPCs,
     world steps/transitions (functions ready), talents, money messages text, tooltips' wearable lines.
     UNVERIFIED §17: `merchantoutpost` 129 items vs spec 131; row pitch 80 vs ~76 px; 10 category buttons shown
     by the original vs 11 in the spec. Seen on the final screenshot: "БОЕПРИПАСЫ ДЛЯ" cut without "…" — check.
   - **Queued: artifacts install test** (user question): every artifact outside the case, in the case with a
     battery, with a dead battery, in/out of water; suspect: the case's Voltage may stay 1 after the battery dies.
   - **Queued: campaign mechanics agent** (after level part 2 + round flow): depth damage to walls
     (`wall-damage.md` depth row + §14.8; crush depth already computed with upgrades; ranged damage exists;
     needs the level's real-world depth), reputation changes (missions Appendix B, stealing, kills, recovery per
     world step: campaign-map §10, ai-human), money/mission rewards, then store hookup. Faction/reputation
     loading, saving and the tab-menu display already exist.
   - **Performance pass pulled forward** (user 2026-12-21: "add all the optimizations we discussed"; list in the
     Decisions table row "Performance pass"). Order: (1) texture pipeline DONE (ADR 0023): lazy + streamed
     loading, CPU copies freed, BC7 cache `~/.cache/abyssal/textures/` (1 GiB LRU, background encoder, setting =
     the original's `compresstextures`; dep `texture-compressor` MIT/Apache). Humpback: first frame 4.4 s → ~1.9 s,
     GPU 1055 → 543 MiB, RSS 2.0 → 1.4 GiB, frame 1.6 → 1.1 ms; image identical with BC7 off, 61 dB with it.
     Atlases not done (would change bilinear rounding; bindless arrays later). No PipelineCache (unsafe fn; driver
     cache suffices). Tools: `ABYSSAL_TEXTURES=reference`, `ABYSSAL_RENDER_CHECK=1`, frame stats in screenshot runs; (2) build: DONE (ADR 0024): mimalloc and
     LTO profiles were already there; added `cargo xtask pgo` (instrumented build → scripted Humpback
     training run → llvm-profdata → `dist` with profile-use; own target folders under `target/pgo/`; flags via
     CARGO_ENCODED_RUSTFLAGS because of the space in the repo path). **User 2026-12-21: do not run PGO until
     phase 9 (release)** and the `tracy` feature
     (`--features abyssal/tracy`); baseline x86-64 kept; (3) incremental light/shadow updates
     and deterministic parallel sim + no per-frame allocations — after the level and round-flow agents finish
     (they touch the same code). Measure before/after (AGENTS §4).
   - **Two-handed guns:** `Simulation::hold_item` (player-style equip into both hands); `equip_item` wears guns
     with a `Bag` Wearable (spec §6.10, as in the original). `gloopshotgun` still does not fire (not checked).
   - **LOS darkness** (user: hidden areas darker in the original): measured a Humpback frame with
     `--biome greatseatransition`: hidden pixels 1–5/255, as world-rendering §5.4 gives (background × ambient).
     Waiting for an original screenshot of the same spot to compare; nothing changed.
   - **Find safety** forgets go-to / gear-search handles whose subobjective was dropped while another
     objective was current (a bot hung on the ballast ladder after welding a leak under it);
     `leak_under_the_ballast_ladder_is_fixed_and_the_bot_gets_out`. Wearing a helmet under a diving suit is
     allowed by the data (suit `slots="OuterClothes"` only), as in the original.
   - **Bot trace:** `RUST_LOG=info,ai_trace=debug abyssal play …` logs every bot's position, facing and
     objective chain once per second (`viewer.rs` `trace_bots`).
   - **Name tags** now use this frame's camera and interpolated positions (`CharHud::place_for_frame`).
   - **Turret shots:** `Fired` events re-anchored to the end-of-tick barrel (`turret::anchor_shots`); launch
     particles follow the barrel (Abyssal deviation, user decision; turrets.md §13).
   - Checks: `cargo test --workspace` 1649 passed / 0 failed; clippy, fmt, license-check, i18n-check clean.
P5. **Phase 5 started 2026-12-21** (user: "Этап 5 начинай без меня"). Specs written (not yet implemented):
   `level-generation.md`, `campaign-map.md`, `save-format.md`, `outpost-generation.md` (session notes in the shared
   notes folder). Decided by the coordinator: save-format §16 (legacy in-install saves go to the save folder; unresolved
   records kept verbatim), campaign-map §17 items 1 (a) and 2 (both client and server variants). **Waiting for the
   user:** the Voronoi solver source (level-generation §31.1 / campaign-map §17.3, a licence question) and the
   dedicated-server probe (level-generation §31.2: running an install executable; not with the local install, see `LOCAL.md`).
   Level generation and the campaign map are blocked on the Voronoi decision; save format and outpost generation can
   be implemented. Code agents start after the phase 4 commit and push. Second batch: `round-flow.md` DONE (needs an ADR for the round-flow state machine and the background next-round
   build before code; §25 decided: error → main menu); `level-objects.md` and `level-ruins-wrecks.md` DONE (Perlin rules in the new `perlin-noise.md`: `perlin.rs` now truncates toward zero and builds
   the noise map in f32 (DONE 2026-12-21, spec §6 vectors match bit for bit); outpost placement now in `outpost-generation.md` §16,
   whole-sub flip in `submarine-format.md` §7.2);
   `missions.md` DONE (D1: mission mode only as a dev command; D2: keep missing-prefab missions);
   `events.md` + `event-actions.md` DONE (event set order follows content load order, U1;
   Home & Harbor actions listed only, phase 8). All phase 5 batch 1–2 specs are written.

## Questions answered

- **Voronoi solver source** (`level-generation.md` §31.1): (a) public upstream Fortune port with attribution
  (recommended), (b) port the third-party parts of the game's files, (c) clean-room. Blocks level generation and
  the campaign map.
- **Dedicated-server probe** (`level-generation.md` §31.2): not with the local install.

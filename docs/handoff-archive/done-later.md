# HANDOFF archive: marked open, done later

The entries of this folder are kept as they were written, so some of them still say "open", "left" or "not yet" about things
that exist now. This list, made on 2026-12-25 by comparing the text with the code, says where they are. A number at the
beginning is a line of the `HANDOFF.md` of that day before it was split.

- 446, 466, 470, 431 (doors pushing, fire, characters, per-sub drawing): `sim/door_push.rs`, `view/sub_frames.rs`, later entries
- 579, 2289 icon in rich text: `abyssal-ui/src/text.rs` 304 (`icon_char`)
- 625 and 2006 portraits stubs: `screens/new_game/{crew,portrait}.rs`. 685 audio device lists: line 658
- 800 crew orders, creatures, headset, plants, half-made items: 6b (823). Distributor groups: `sim/live_save.rs` 380. Painted walls: 6b names "walls", not checked
- 805 `genesplicer`, `geneticgenious`: 7b (862). 806 messages over the character: `hud/character/floating.rs`
- 816 DLC ending: 0-t (1590). Blinking lids, summary parts, background creatures: 7c
- 818 `onsubmarinehelpedagainstattacker`: `view/hints.rs` 727. "same" transition has no caller in the original: `round-flow.md` 1429
- 833 `campaignsaveonly`, `unlockrecipes`: `abyssal-sim/src/legacy.rs`
- 854 husk loses "ignored by enemy AI": `sim/husks.rs`, test named in `ai-enemy.md`. 855 bots and psychosis: `objectives/rescue.rs` 188
- 866 `timeinoutposts`, OnDeconstructing/OnDeconstructed: `sim/fabricators/run.rs` 1093, 1120, 1326. Combining, NPCs at an uprooted plant: 7e. Resource generator: 0-t
- 819, 835, 848 part, 869, 877, 925, 935, 1001 "to run at the gate": 0-w (1332)
- 911 chat over the map, 913 undock prompt: 6a. 913-914 reward, faction colour, ended mission icons: `campaign-ui/01-campaign-map.md` status, `MissionIconMemory` (the header of `screens/campaign_map/mod.rs` still says otherwise). U6: compared with the reference, only the running game can tell more
- 916 wall fragments: `view/ice_fragments.rs`. Collapse effect: `view/level_effects.rs`
- 922 dead Thalamus fade: 7c. Mirrored barrel: `prefabs/weapons.rs` 759. Money on corpses: 7d. 923 plants, splashes: P3, P2
- 930 tick spikes: 0-v 13. 931 campaign end, hidden subs, destination requirements, boss bars, `LayerAction`: 6a
- 933 better ammunition: test `a_commander_loads_the_best_ammunition`. `OutpostDestroyed`: `world/missions/encounter.rs` 967. `ignorebyai`: `sim/events/actions.rs` 1478
- 938 summary marks: `round_summary.rs` 1167. Long header: `round-flow.md` 1412
- 944 lost shuttles: `world/services/refit/mod.rs`. Full-screen preview: 7c
- 947-950 whole wave 3: 6a, 6b, 6c, 0-h, S3, P3
- 951-954 pat-downs, structure damage, handcuffs, breaking free, auto-operate, drop on death: 7d, P3. Deconstructor tooltip: `view/machines.rs` 1908. Artifacts and cargo scooter (also 2035, 2176): `abyssal-sim/tests/lights_install.rs`. Revolver 9 px: no change needed (1005)
- 955, 2094 `map_install` thread safety: a folder per thread, `tests/map_install.rs` 85
- 979 known creatures: `view/crew.rs` 366. Husk chatter: 7e. Relocation: `sim/relocation.rs`
- 990 hint triggers: 7c, `hints.md` (rest is phase 6 or unused in the original)
- 1003 deconstructor harm: `sim/occupant.rs`. Seats: 6b. Spin of a thrown item: `weapons/throwable.rs` 266
- 1015 order icons and recipe lines on slots: `view/inventory.rs` 1187, 1532. Skill hints: `view/store.rs` 751
- 1025-1027 gardening, genetics, pets: 7a, 7b. 1036 linked controller: 6b
- 1039-1051 "written but not connected": 7a. Checked: `ForceSay` (`effects/actions.rs` 63), AutoInject, SetContainedActive (`effects/triggers.rs` 471), `DontCleanUp`, `InvisibleTimer`, `IgnoreMeleeWeapons`, `IsDangerous`, psychosis, `DoorFailed`. **Not connected**: `clean_hull_section` (no caller found); `regenerate_loot` is called only from `sim/net/shuttle.rs`
- 1059 autopilot flags in saves: 799. Mineral markers: `view/machines.rs` 2180
- 1079 sight fade: `view/cinematics.rs`. Clip under suits: `view/characters.rs` 1983. Helmet lights, `exosuit`: `light-component.md` 789. Saved light ranges: 7c
- 1102 single ice wall, 1117 motion sensors and walls: submarine audit §17. 1110 circling etc.: 7d. 1116 linked subs in saves: 6b
- 1130 husk warning, pat-down, shipyard price: `world/round/mod.rs` 1940, 1946; `services/shipyard.rs` 183. Radiation: test in `ending_tests.rs`
- 1315 fix of 0-x 40 "not compiled": in commit `9c4dd65`, `hud/character/health.rs`
- 1522-1525, 1543, 1552, 1666 DLC mechanics, `forceteam1spawninsidesub`: later paragraphs of 0-t
- 1686 `SetDataAction` metadata: event metadata, 936. 1700 turret AI and cuffed enemies: `weapons/gunner.rs` 451; the rest 7d, P3
- 1710 alternative layouts: `view/machines.rs` 1025. 1732 'no signal' text: 2249
- 1871 `equip_item` puts guns in no hand: explained at 2197. 1902 level stages 14+: 1967. 1878 Voronoi rest: 1900
- 1926 ADR for triggers: ADR 0028. 1937, 1951 events and round stubs: later entries. Docking refusal (1953, 1991): `world/round/mod.rs` 471. 1979 FadeToBlack: `view/events.rs` 416
- 2013 lethal pressure and oxygen in docking hulls: `view/hud.rs` 2034-2039. 2014 menu music during intros: `play/loading.rs` 444
- 2044 sonar docking and markers: 0-h. 2066 event history: `world/campaign/event_history.rs`; preferred modules: `idle.rs` 520
- 2094 reputation for walls, witnesses, plants: `campaign/round_state.rs` 604, 716; `ai/vandalism.rs` 172
- 2132 red notices: 6b. 2163 items in impacts, pinned limbs, sub impacts: P3. 2166 level contents, 2178 campaign mechanics, 2149 image quality: done later
- 2218 blocked on Voronoi: decided at 1873. 2243 readout hashes: `play/readout.rs` 19 has five

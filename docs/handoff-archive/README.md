# HANDOFF archive

What was in [`HANDOFF.md`](../../HANDOFF.md) and is finished. The live file says how things are now and what is
next; this folder keeps how they came about: reports of the user, causes, measurements, dead ends. Nothing here
is a task: open points stay in the live file.

| File | Content |
|---|---|
| [`phases-7-9.md`](phases-7-9.md) | 2026-12-26: code mods, the editors, the way to the release |
| [`phase-6.md`](phase-6.md) | 2026-12-25 – 26: multiplayer as finished: what was seen working, and with whom |
| [`phase-6-foundation.md`](phase-6-foundation.md) | 2026-12-24: networking foundation, first recordings of the original, how a recording is made |
| [`performance-and-dlc.md`](performance-and-dlc.md) | 2026-12-22 – 24: optimization passes with numbers, memory, lights (0-u … 0-v); Home & Harbor (0-t) |
| [`phase-5.md`](phase-5.md) | 2026-12-21 – 23: the campaign, both parity audits, reports from play (0-a … 0-x, P5, P6) |
| [`done-later.md`](done-later.md) | entries that still say "open" about something that was done later, with the place in the code |
| [`phases-0-4.md`](phases-0-4.md) | 2026-12-20 – 21: content, launcher, menus, view, simulation, AI (0 … 0z, 0aa, 0ab, P4) |

Marks such as `0-t` or `0i` in specs, audits and commit messages are entries of these files; search for the mark
at the beginning of a line. `0i` and `0-i` are different entries.

## Adding to it

When something in `HANDOFF.md` is finished, move its text here unchanged, into the file of the running phase
(newest first, with the date), and leave at most one line in the live file. Do not rewrite or shorten old
entries, and never put a personal path, name or account in them.

## Whole old versions

Every committed version of the file is in git: `git show <commit>:HANDOFF.md`.

| Commit | Date | Lines | Commit message |
|---|---|---|---|
| `8d9badc` | 2026-12-24 | 2120 | perf(render): shadows are computed only when something has moved |
| `9c4dd65` | 2026-12-24 | 2116 | feat: the Home & Harbor DLC; heavy scenes twice as fast or more, less memory |
| `2330ef3` | 2026-12-23 | 1921 | perf: less than half the memory, levels build much faster; fixes from play |
| `2c82ba8` | 2026-12-23 | 1809 | perf: half as many frames again; fixes for machines, bots and muzzle effects |
| `7f2211b` | 2026-12-22 | 1755 | fix(ui): marker arrows at the screen edge point at their target |
| `53f8af9` | 2026-12-22 | 1751 | perf: a frame costs the client thread a third; sound and input fixes |
| `564c346` | 2026-12-22 | 1699 | fix: problems found while playing the first campaign rounds |
| `7ad0e29` | 2026-12-22 | 1630 | feat: phase 5 complete — campaign from start to end, missions, crew and enemy AI, talents, genetics |
| `6a440ca` | 2026-12-22 | 1202 | feat: outpost power-up, guard reactions, shadow and HUD fixes, app icon |
| `d0d7f3a` | 2026-12-21 | 1166 | feat: campaign continues between rounds, outpost NPCs, item lights, x86-64-v2 |
| `b05b99e` | 2026-12-21 | 1077 | feat: phase 5 — events, tutorials UI, round flow, levels in rounds, store, ballast flora, video |
| `ec53ab8` | 2026-12-21 | 808 | feat: finish phase 4 and start phase 5 specs |
| `8594f7b` | 2026-12-21 | 698 | feat: crew AI, wiring, repair tools, supplies, console and loading screen |
| `0fb65e3` | 2026-12-20 | 627 | feat: crew, orders, machine HUD, emulator support and phase 4 progress |
| `ba3c389` | 2026-12-20 | 563 | feat: inventory HUD, weapons, screen effects and phase 4 specs |
| `577e052` | 2026-12-20 | 548 | feat(sim): characters, signals, machines, inventory and fire (phase 4) |
| `9a8903b` | 2026-12-20 | 518 | feat(sim): ECS tick, hull water, doors, power, machines and wall damage (phase 4) |
| `5455df9` | 2026-12-20 | 473 | feat: submarine view (phase 3), physics solver and RNG (phase 4 start) |
| `73d2e8a` | 2026-12-20 | 413 | feat(audio): microphone level meter, PulseAudio host, ambience slot |
| `a90f157` | 2026-12-20 | 405 | feat: audio engine, UI sounds and menu music; cursors; finish phase 2 |
| `e70cd9e` | 2026-12-20 | 372 | feat(ui): Mods tab, list drag and drop, context menus; support block |
| `c753a4b` | 2026-12-20 | 339 | feat(ui): Host Server, Load Game and New Game panels; text box; Abyssal name |
| `a7b32e4` | 2026-12-20 | 262 | feat(ui): message boxes, rich text, XML layouts, credits and tutorials |
| `d4c4c97` | 2026-12-20 | 252 | feat(ui): settings menu, GUI components and key bindings |
| `9bd7ad3` | 2026-12-20 | 241 | feat(ui): phase 2 main menu, GUI framework and client threads |
| `5b83117` | 2026-12-20 | 202 | feat: phase 1 — Vulkan renderer, text, launcher, original settings, mod ordering |
| `50f838d` | 2026-12-20 | 166 | feat: finish phase 0 — verified package hash, enabled set, GPL-3.0 |
| `7bfdd28` | 2026-12-20 | 158 | feat: phase 0 foundation — content loading, hashes, texts |
| `b8274d5` | 2026-12-20 | 119 | docs: project rules, architecture plan and licence |

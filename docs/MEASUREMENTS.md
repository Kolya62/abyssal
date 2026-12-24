<!-- Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md) -->
<!-- SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception -->

# Measurements

For comparing with the original (user, 2026-12-24). Abyssal's numbers are measured; those of the original are the user's to add.

## Conditions (2026-12-24, 04:58–05:37)

- AMD Ryzen 5 5500U (6 cores, 12 threads), 15 GB of memory, GeForce RTX 3050 Laptop (4 GB), driver 620.85.02, Linux 7.3.8.
- Borderless window at the size of the screen, no vertical sync, no frame limit.
- Graphics: texture compression on, mipmaps on, line of sight transparent, light map at full size, 1500 particles, normal maps, chromatic
  aberration and radial distortion on, no anti-aliasing, no limit of visible lights, all interface scales 1.
- "Before" is commit `2330ef3` (2026-12-23), "now" the commit this file came with; both `cargo build --release`.
- Other work ran on the computer the whole time. Each run began at a load average of 3 or less, but the load changed during it: this is why
  the numbers of one scene differ so much. The longer the tick, the busier the computer was. The two versions ran in turns.

## Results

Frames a second over 11 s, 8 s after the first picture (15 s in E and F). "Slow" is the time that 99 % of the frames stay below. Threads: the
client thread and all together, 100 % is one core. Memory counts what is swapped out. Where a cell has two numbers they are the
lowest and the highest of the runs; "before" did not tell its slow frames and ticks, and its frames only in the second pass.

| Scene | Version | Frames/s | Slow (ms) | Tick (ms) | Client / all threads (%) | Memory (MB) | Card (MiB) | Runs with frames |
|---|---|---|---|---|---|---|---|---|
| A. Save `Harbor` (DLC on), standing after loading | before | 409 | not told | not told | 64–70 / 140–150 | 852–983 | 1061 | 1 |
|  | now | 422–476 | 6.7–8.3 | 2.8–3.2 | 65–68 / 159–164 | 643–710 | 597 | 3 |
| B. Save `Abyssal-test` (made without the DLC), standing after loading | before | 450 | not told | not told | 65–70 / 146–147 | 842–896 | 1061 | 1 |
|  | now | 454–460 | 6.5–7.3 | 2.7–2.8 | 63–64 / 158–160 | 673–684 | 597 | 2 |
| C. Dugong at a generated outpost | before | 466 | not told | not told | 66–77 / 142–147 | 789–943 | 1061 | 1 |
|  | now | 392–498 | 7.9–16.1 | 3.5–4.6 | 61–66 / 153–156 | 513–747 | 597 | 3 |
| D. Berilia at a generated outpost | before | 114 | not told | not told | 59–76 / 250–322 | 758–847 | 1061 | 1 |
|  | now | 103–112 | 18.0–22 | 4.8–6.0 | 47–55 / 304–320 | 673–703 | 597 | 2 |
| E. Berilia in a level, crew of 13 | before | 15.0–50 | not told | not told | 94–97 / 152–215 | 1002–1023 | 1061 | 2 |
|  | now | 54–118 | 16.8–72 | 7.7–10.6 | 76–87 / 227–300 | 648–804 | 661 | 4 |
| F. Berilia in a level, crew of 7, 32 monsters | before | 13.9–14.5 | not told | not told | 96–98 / 155–162 | 925–1036 | 1061 | 2 |
|  | now | 41–59 | 32–44 | 10.8–11.7 | 89–91 / 210–239 | 738–814 | 661 | 4 |

- **Better**: heavy scenes (F about four times, E about twice, with a wide spread), a tenth more at `Harbor`; about a quarter less memory
  and about 40 % less memory of the card everywhere.
- **Not better**: B, C (a few percent) and D (103–112 against one run of 114). In D the client thread is only half busy: the shapes of the
  lights were computed for every frame on the worker threads, and the renderer waited for them. Done since: see below.
- **Loading**: the game takes up to about 1100 MB for a moment, more than the build of 2026-12-23 14:15 (977 MB, one run each). Not looked into.

## After the light (2026-12-24, 06:15; not in the table above)

Shapes of lights are computed only when something has moved (ADR 0016). Measuring build (no link-time optimisation, so a little slower than a
release), one run each, load average 4 to 5:

| Scene | Before: frames/s, all threads | After |
|---|---|---|
| D. Berilia at a generated outpost | 104, 321 % | 231, 168 % |
| E. Berilia in a level, crew of 13 | 64, 243 % | 100, 164 % |

## The same in the original

Only A and B can be repeated exactly. Same settings, no vertical sync, no frame limit.

1. Load the save, close the dialog if one opens, do not move for 20 s.
2. Frames a second: `showperf` in the console (F3), or the overlay of the system.
3. Memory of the process and of the card: the system monitor, `nvidia-smi`.

| Scene | Frames/s | Memory (MB) | Card (MiB) |
|---|---|---|---|
| A. `Harbor` | | | |
| B. `Abyssal-test` | | | |

An older number of the user, scene not noted (2026-12): 160–170 frames/s in the original against about 280 in Abyssal then.

## How the scenes are started

`abyssal play --reactor-on --seed 1 --supplies-seed 1` and:

- C: `--sub Dugong --outpost 7 --biome coldcavernsoutpost`; D: the same with `--sub Berilia`
- E: `--sub Berilia --level heavy --level-difficulty 80`, then 12 times `spawn human` in the console (`--step type:…`)
- F: as E with 6 `spawn human`, then at eight places around the submarine 3 `spawn crawler` and 1 `spawn mudraptor`
- A, B: `abyssal play --save FILE --skip-intro` with a copy of the save

`RUST_LOG=abyssal::pace=debug` prints frames, ticks and what the client thread waited for every five seconds.

## Tests

2026-12-24, on this state: 2982 ordinary tests, 472 with the game's files (`abyssal-sim` with debug assertions). The speed test of the videos
passes on a quiet computer: the DLC's ending takes 9.7 ms a frame of 16.7 (11.4 ms on a busy one, above the 10 ms the test asks for).

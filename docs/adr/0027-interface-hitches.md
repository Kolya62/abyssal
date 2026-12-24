# ADR 0027: Interface hitches — hitch detector, GUI warm-up, measuring-only fonts

Status: accepted (2026-12-21). Abyssal's own engineering (performance pass, user
decision 2026-12-21); no original behaviour changes. Extends ADR 0023.

## Context

Opening an interface (machine panels, containers, the health window, the tab menu,
the store, the command interface) sometimes stalled a frame. Measured with the
hitch detector below on `play --sub Humpback --reactor-on` (1920×1080, vsync off,
frame limit 300, GUI at 300 Hz, so the budget is 3.3 ms and a hitch is > 6.7 ms),
the causes were:

- **Glyph rasterisation on the client thread.** Every `Ui` (the machine HUD, the
  inventory, the health window, the tab menu… each has its own) measures text with
  its own `TextRenderer`, and opening a static face rasterises every glyph it has
  into atlas pages, although measuring needs advances only: 25–37 ms when an
  interface first uses a font slot (reactor, battery, tab menu, closing the
  fabricator).
- **The same on the render thread** when the drawn text first uses a face: 26 ms
  (reactor).
- **GUI textures decoded on the render thread** before the frame is recorded
  (`UiRenderer::load`): 13–17 ms per interface (reactor, fabricator, health
  window, navigation terminal).
- **The status monitor blueprint** (`view/blueprint.rs`, opened with the
  navigation terminal, which links the status monitor): the first bake decoded
  every static scene texture of the sub on the client thread, 0.4–1.5 s.
- Layout builds were small: 3.5 ms worst (fabricator recipe list), ≤ 0.5 ms
  elsewhere.

## Decision

### 1. Hitch detector (`abyssal-core/src/hitch.rs`)

- A `tracing` layer installed only when `RUST_LOG` names `abyssal::hitch`
  (`RUST_LOG=info,abyssal::hitch=info`); normal runs create none of its spans.
- Each thread's frame is a TRACE span `frame` (target `abyssal::hitch`, fields
  `thread`, `budget_us`): the render loop (`play/render.rs`) and the view's client
  loop (`view/viewer.rs`), without the frame limiter's sleep. Stages are TRACE
  spans with the same target: `texture_load` (GUI and world textures loaded on
  first use), `texture_upload` (background loads uploaded), `glyphs` (face opened,
  glyphs rasterised, atlas pages uploaded), `font_adopt`, `layout` (interface
  builds), `pipelines`, `sim`, `world_record`, `gui_prepare`, `acquire`, `present`,
  `machine_model`/`machine_ui`/`machine_draw`/`machine_equipped`. A stage's time
  excludes the stages nested in it; the rest of the frame is `other`.
- A frame longer than twice its budget logs `hitch: <thread> frame X ms: stage …`.
- An INFO event with a `phase` field ends a measuring phase; the worst frame of
  each thread in it is logged (`phase "reactor1": worst of N render frame …`).
- **Scripted tour** (`view/hitch_tour.rs`, `ABYSSAL_HITCH_TOUR=1`): after 600
  frames the view opens, one after another, the machine panels and containers of
  a fixed list of vanilla prefabs present in the round (teleporting the
  controlled character to each and selecting it), the health window, the tab
  menu and the command interface; each stays open 150 frames, then 60 frames
  closed; every step is a phase.

  ```bash
  ABYSSAL_HITCH_TOUR=1 RUST_LOG=info,abyssal::hitch=info \
    abyssal play --sub Humpback --reactor-on --screenshot out.png --screenshot-frame 6000
  ```

### 2. GUI warm-up (`play/warm.rs`, `abyssal-ui/src/gpu.rs`)

- At the main menu and at round start the client lists the texture files the GUI
  can draw, in groups: all style textures (`StyleRegistry::texture_files`); for a
  round, the inventory icons (else sprites) of the item prefabs present and the
  `texture` attributes of their interface components (machine panels, container
  slots; not wearables, holdables or lights, which are world textures); then
  the health window sprites of crew species (`<health>`), affliction and job icons. Each group sorted, nothing repeated: a deterministic
  load order. Talent icons and every item's world sprite sheet were left out
  after measuring: listing them tripled the GUI's GPU memory (125 → 436 MiB) for
  interfaces that rarely open. For the same reason files over 4 MiB decoded
  (larger than 1024×1024: menu and death-screen art, outpost art, world sprite
  sheets used as item icons) are left to their first use. Result: main menu 37
  files, Humpback round 81, campaign rounds (Mule, Dugong) 89–91; listing takes
  7–30 ms on the client while the round starts.
- The list travels with the GUI draw list (`UiDrawList::warm`, shared by `Arc`;
  a new list object starts a new preload). The render thread's `UiRenderer`
  starts a `gui preload` thread that decodes the files in list order with the
  same decoder as a first use, through a queue of 2, and uploads at most 2 per
  frame (and stops after 4 MiB in a frame). A texture drawn before it arrives is
  loaded on the spot as before, and the late arrival is skipped, so the image never
  depends on timing. GUI textures stay RGBA8 (ADR 0023 §4).
- **What a list no longer names is dropped** (added 2026-12-23): 600 frames after a new list came, pictures of files that
  it does not name and that were not drawn since leave the card, so the main menu's art is not kept in a round. Drawn
  again, they load again. Between two rounds pictures over 4 MiB stay (the campaign map would stop a frame anew). A
  round's list leaves out pictures that only the main menu's styles draw.
- `ABYSSAL_WARM=0` turns the warm-up (textures, fonts) off.

### 3. Fonts

- **Measuring-only faces.** The `Ui`'s text renderer only measures and wraps
  (`TextRenderer::measuring`): faces open with `RasterFont::open_metrics`, which
  loads a glyph for its advance on first measure and never renders it. Loading a
  glyph without rendering it gives the same advance and metrics (checked by the
  ignored install test `rasterises_install_fonts` for ASCII and Cyrillic). This
  removes the client-side rasterisation completely, in every `Ui`.
- **Font warm-up** (`abyssal-font/src/warm.rs`). The client resolves the nine
  font slots for the language, screen size and text scale and starts a
  `font warm-up` thread (its own FreeType library; FreeType handles cannot cross
  threads) that rasterises each face (main and fallback faces, sorted by file and
  size) exactly as a first use would — a static face every glyph in its order —
  and, for dynamic faces, printable ASCII plus the 1500 most frequent characters
  of the language's texts (and their upper case), ascending. The render thread's
  text renderer takes over one finished face per frame (`adopt_warm`), uploading
  its pages; a face needed earlier is taken over (or opened) on the spot.
  Humpback, Russian: 19 faces in 125–260 ms on the background thread.
- **Atlas gaps at the page edges.** Glyphs keep the 2-texel gap on all four sides,
  also at the page edges (the first glyph used to sit at 0,0), so bilinear
  filtering of scaled text samples the same empty neighbours wherever a glyph
  lands. A dynamic face warmed in a different order than on-demand use then draws
  the same image.

- **Main memory keeps only the row of glyphs that is being filled** (added 2026-12-24). A page grows by rows, and once its rows are on the
  card, those that no glyph can be added to are let go (`AtlasPage::forget_uploaded`): 47 MB for the faces of one language. Who
  needs whole pages (labels, tests) does not call it.
- **Glyph pages take two bytes a pixel on the card** (added 2026-12-23), not four: the coverage and whether a glyph is
  there. The shader makes the white pixel with the coverage in alpha from them (`GLYPHS`, a mark in the sprite's blend
  mode), so filtering gives the same colours.

### 4. The blueprint is baked in the background (changed 2026-12-23)

When a status monitor is opened for the first time, a worker decodes the static scene
textures its bake reads and bakes it; until then the monitor shows itself without the
blueprint. The textures are thrown away with the bake. Before, they were decoded at round
start and kept for the whole round: 259 MiB for a picture of a few hundred pixels
(Dugong), whether anybody opened a monitor or not.

A face that was warmed up moves to the renderer (`FontWarmup::take`), and its pages keep
one byte per pixel; both copies together took 160 MiB.

### 5. Not done, with the measurements that decided it

- **Layout cache** (interface layouts built once and reused). The worst layout
  build measured is 3.5 ms (the fabricator's recipe list), ≤ 0.5 ms for every
  other interface; with measuring-only fonts the builds measure no glyphs. The
  machine HUD rebuilds its `Ui` when the selected item changes; reusing a built
  tree would keep widget state between openings (search text, scroll positions,
  focus), which is a behaviour change, and a reset would cost what a rebuild
  costs. Decision for the user if wanted anyway.
- **Font bitmaps shared between the two threads' renderers**: no longer needed
  (the client side measures only).

## Measurements

`ABYSSAL_HITCH_TOUR=1`, Humpback, 1920×1080, vsync off, frame limit 300, GUI at
300 Hz (budget 3.3 ms), warm OS file cache, RTX 3050 Laptop; worst frame of each
thread while the interface is open, the worse of two runs each. "Before" is the
binary without the warm-up and measuring-only fonts (`ABYSSAL_WARM=0` on the
first build of this change), "after" the final one.

| interface | client before | client after | render before | render after |
|---|---|---|---|---|
| reactor | 37.9 ms | 13.0 ms (not in an interface stage, see below) | 39.7 ms | 3.6 ms |
| navigation terminal (+ linked status monitor) | 293.1 ms (393–1512 under load) | 12.2 ms | 10.3 ms | 2.3 ms |
| pump / small pump | 5.2 / 5.1 | 5.1 / 5.3 | 1.9 / 1.9 | 2.0 / 1.9 |
| fabricator | 11.5 | 13.4 | 12.4 | 2.1 |
| medical fabricator | 6.2 | 6.9 | 2.0 | 2.1 |
| deconstructor | 5.4 | 5.4 | 2.1 | 2.1 |
| junction box | 5.9 | 5.7 | 3.5 | 3.2 |
| battery | 28.0 | 7.0 | 2.0 | 2.3 |
| supercapacitor | 4.8 | 5.2 | 2.0 | 2.0 |
| status monitor | 6.1 | 5.9 | 2.1 | 2.1 |
| large engine | 6.1 | 5.1 | 1.9 | 2.4 |
| cabinets (med / tox / steel) | 5.5 / 5.8 / 6.4 | 5.7 / 6.6 / 7.3 | 2.6 / 2.6 / 4.0 | 2.3 / 2.3 / 3.0 |
| health window | 5.2 | 6.0 | 14.1 | 4.6 |
| tab menu | 14.4 | 5.7 | 2.7 | 2.2 |
| command interface | 5.3 | 7.5 | 2.2 | 2.2 |

Frames of 4–8 ms in both columns are the simulation and the view at 300 Hz
(`sim` 2–4 ms), not the interfaces. What remains above that: the fabricator's
model and layout (≈ 3 ms each, every opening), the status monitor bake itself
(≈ 6 ms, the textures already decoded), the junction box's 13 on-demand glyphs
of a face outside the warm-up (2 ms), and a 13 ms client frame during the
reactor step that no instrumented stage owns (it follows the tour's first
teleport into the reactor room; not an interface cost).
## Consequences

- Opening an interface no longer decodes GUI textures or rasterises fonts on
  either thread in the common case; the status monitor opens without decoding
  the sub.
- Memory: the preloaded GUI textures are resident from the start: a Humpback
  round's GUI textures at the end of the tour went from 126–139 MiB (36–40 files)
  to 319 MiB (106 files) of GPU memory; process resident memory 1.71–1.73 →
  1.77–1.90 GiB (then with the blueprint's textures, see §4). A
  byte budget for the preload would trade some of this back for hitches; a
  decision for the user if the GPU memory matters more.
- Text drawn at fractional scale may differ from before this change for glyphs
  that sat at a page edge (clamping read the glyph's own edge texel instead of an
  empty one); text at scale 1 is unchanged.

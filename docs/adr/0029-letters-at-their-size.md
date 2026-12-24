# ADR 0029: Letters are made at the size they are shown with

Status: accepted (2026-12-23), after a report of the user: text is smeared at 1280x720.

## Context

Many texts of the interface are made smaller to fit their place (`docs/specs/gui-layout.md`, automatic scaling);
at 1280x720 that is every second label. The original draws such a text with the letters of the full size and
lets the graphics card shrink them, and so did we. Small letters then lie between pixels and look smeared.

## Decision

1. **The layout does not change.** Widths, line breaks, scales and positions come from the full size as before,
   so every measured place stays equal to the original's.
2. **Only the picture of a letter is another one.** For scales from 0.25 to 1.5 `RasterFont::letter` makes it with
   FreeType at that size (rounded to a quarter of a pixel, so that texts of nearly one size share letters) and puts it on whole rows and,
   across, on quarters of a pixel. (At first on whole pixels: the gaps between small letters then differed by a pixel, which the user
   saw at 1280x720, 2026-12-24.) Each letter is hinted by itself, and at a few sizes one capital comes out a row higher than the
   others; the height is then taken from the nearest size at which flat capitals agree, the width stays. (FreeType's light auto-hinter is no way out: it makes
   other fonts of the game uneven.)
   Beyond these limits letters are stretched as before.
3. **No new textures.** These letters lie on the pages the face has already. Only the rows of a page that changed are sent
   to the graphics card (before: the whole page of 2 MB).

## Consequences

- Small text is sharper than in the original; this difference is wanted.
- A text whose scale changes with every frame makes letters at up to four sizes for each pixel it grows.
- `cpu_paint.rs` (pictures of tests) uses the same function, so its pictures show letters as the game does.

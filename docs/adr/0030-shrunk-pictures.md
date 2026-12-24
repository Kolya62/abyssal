<!-- Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md) -->
<!-- SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception -->

# ADR 0030: Pictures of the interface are shrunk with all their texels

Status: accepted (2026-12-24), after a report of the user: buttons look coarse at 1280x720.

## Context

The pictures of the interface are made for large screens. At 1280x720 many are shown at a third of their size. The original lets the
graphics card take the four texels nearest to each pixel, and so did we: five of nine texels do not count, thin parts vanish or
flicker.

## Decision

`sprite.wgsl` averages all texels under a pixel (up to 6 × 6 samples), only those of the shown part. Pictures at their own size or
larger are drawn as before.

Not chosen: smaller copies of the textures (mipmaps). In an atlas they mix neighbouring pictures, and they take a third more video
memory.

## Consequences

- Shrunk pictures are smoother than in the original; this difference is wanted. Places and sizes do not change.
- `cpu_paint.rs` (pictures of tests without a graphics card) still takes the nearest texel; look at the pictures with `-gpu` in
  their name.

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Smaller copies of a texture for drawing it far away (the optional
//! mipmaps of `docs/adr/0026-anti-aliasing-and-mipmaps.md`).

/// Smaller levels below the full size: the camera never needs less than a
/// sixteenth.
const MOST: usize = 4;
/// No level gets a side shorter than this (one BC7 block).
const SHORTEST: u32 = 4;

/// The sizes of all levels, the full one first.
pub(crate) fn sizes(width: u32, height: u32) -> Vec<(u32, u32)> {
    let mut out = vec![(width, height)];
    let (mut w, mut h) = (width / 2, height / 2);
    while out.len() <= MOST && w >= SHORTEST && h >= SHORTEST {
        out.push((w, h));
        (w, h) = (w / 2, h / 2);
    }
    out
}

/// Half the size: every texel is the mean of 2 × 2. Colours count by their
/// alpha, so the colour hidden in transparent texels does not bleed into
/// the edges. An odd last row or column is dropped, as GPUs do.
fn halve(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let (w, h) = ((width / 2) as usize, (height / 2) as usize);
    let row = width as usize * 4;
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let at = 2 * y * row + 8 * x;
            let four = [at, at + 4, at + row, at + row + 4];
            let alpha: u32 = four.iter().map(|&i| u32::from(rgba[i + 3])).sum();
            for c in 0..3 {
                let weighted: u32 = four
                    .iter()
                    .map(|&i| u32::from(rgba[i + c]) * u32::from(rgba[i + 3]))
                    .sum();
                let plain: u32 = four.iter().map(|&i| u32::from(rgba[i + c])).sum();
                // Without any alpha there are no weights.
                let mean = (weighted + alpha / 2).checked_div(alpha);
                out.push(mean.unwrap_or((plain + 2) / 4) as u8);
            }
            out.push(((alpha + 2) / 4) as u8);
        }
    }
    out
}

/// The texels of every level after the first, in order.
pub(crate) fn smaller(width: u32, height: u32, rgba: &[u8]) -> Vec<Vec<u8>> {
    let sizes = sizes(width, height);
    let mut out: Vec<Vec<u8>> = Vec::with_capacity(sizes.len() - 1);
    for pair in sizes.windows(2) {
        let (w, h) = pair[0];
        let next = halve(w, h, out.last().map_or(rgba, Vec::as_slice));
        out.push(next);
    }
    out
}

/// The image grown to whole 4 × 4 blocks by repeating its last texels.
pub(crate) fn whole_blocks(width: u32, height: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let (w, h) = (width.next_multiple_of(4), height.next_multiple_of(4));
    if (w, h) == (width, height) {
        return (w, h, rgba.to_vec());
    }
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let i = ((y.min(height - 1) * width + x.min(width - 1)) * 4) as usize;
            out.extend_from_slice(&rgba[i..i + 4]);
        }
    }
    (w, h, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_sizes() {
        assert_eq!(
            sizes(256, 64),
            [(256, 64), (128, 32), (64, 16), (32, 8), (16, 4)]
        );
        assert_eq!(sizes(2048, 2048).len(), 5);
        assert_eq!(sizes(12, 12), [(12, 12), (6, 6)]);
        assert_eq!(sizes(6, 100), [(6, 100)]);
        assert_eq!(sizes(1, 1), [(1, 1)]);
    }

    #[test]
    fn colours_count_by_alpha() {
        // Red, opaque, next to green that nobody sees.
        let image: Vec<u8> = [
            [200, 0, 0, 255],
            [0, 255, 0, 0],
            [100, 0, 0, 255],
            [0, 255, 0, 0],
        ]
        .concat();
        assert_eq!(halve(2, 2, &image), [150, 0, 0, 128]);
        // Nothing visible: the plain mean.
        let clear: Vec<u8> = [[8, 0, 4, 0]; 4].concat();
        assert_eq!(halve(2, 2, &clear), [8, 0, 4, 0]);
        // An odd column is dropped.
        let odd: Vec<u8> = [[10, 10, 10, 255], [20, 20, 20, 255], [99, 99, 99, 255]]
            .concat()
            .repeat(2);
        assert_eq!(halve(3, 2, &odd), [15, 15, 15, 255]);
    }

    #[test]
    fn levels_follow_each_other() {
        let all = smaller(16, 8, &[77; 16 * 8 * 4]);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0], vec![77; 8 * 4 * 4]);
        let (w, h, grown) =
            whole_blocks(6, 5, &(0..6 * 5 * 4).map(|v| v as u8).collect::<Vec<_>>());
        assert_eq!((w, h, grown.len()), (8, 8, 8 * 8 * 4));
        assert_eq!(grown[7 * 4], grown[5 * 4], "the last column repeats");
    }
}

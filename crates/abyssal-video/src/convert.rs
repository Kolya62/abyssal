// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! CPU reference of the picture conversion (`video-playback.md` §5.1):
//! BT.601 studio range, integer maths, nearest chroma. The game converts on
//! the GPU (`abyssal-render`'s `video-yuv` pass); this is the reference its
//! test compares against, and a debugging path.

/// One pixel: `y`, `u`, `v` samples to straight RGBA (alpha 255).
// Matches original behaviour: the integer BT.601 studio-range formula of
// the original's playback library, with an arithmetic shift.
pub fn yuv_to_rgba(y: u8, u: u8, v: u8) -> [u8; 4] {
    let c = i32::from(y) - 16;
    let d = i32::from(u) - 128;
    let e = i32::from(v) - 128;
    let clamp = |x: i32| x.clamp(0, 255) as u8;
    [
        clamp((298 * c + 409 * e + 128) >> 8),
        clamp((298 * c - 100 * d - 208 * e + 128) >> 8),
        clamp((298 * c + 516 * d + 128) >> 8),
        255,
    ]
}

/// A whole I420 picture (tight strides: `width` for Y, `⌈width/2⌉` for U
/// and V) to RGBA. Planes that are too short give black pixels.
pub fn i420_to_rgba(width: u32, height: u32, y: &[u8], u: &[u8], v: &[u8]) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let cw = w.div_ceil(2);
    let mut out = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        for col in 0..w {
            let c = (row / 2) * cw + col / 2;
            let px = match (y.get(row * w + col), u.get(c), v.get(c)) {
                (Some(&y), Some(&u), Some(&v)) => yuv_to_rgba(y, u, v),
                _ => [0, 0, 0, 255],
            };
            out.extend_from_slice(&px);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_range_corners() {
        assert_eq!(yuv_to_rgba(16, 128, 128), [0, 0, 0, 255]);
        assert_eq!(yuv_to_rgba(235, 128, 128), [255, 255, 255, 255]);
        // Mid grey: c = 110 → (298·110 + 128) >> 8 = 128.
        assert_eq!(yuv_to_rgba(126, 128, 128), [128, 128, 128, 255]);
    }

    #[test]
    fn clamps_out_of_range() {
        assert_eq!(yuv_to_rgba(0, 128, 128), [0, 0, 0, 255]);
        assert_eq!(yuv_to_rgba(255, 128, 128), [255, 255, 255, 255]);
        // Strong blue chroma: blue saturates, red stays at its luma value.
        let p = yuv_to_rgba(128, 240, 128);
        assert_eq!(p[2], 255);
        assert_eq!(p[0], ((298 * 112 + 128) >> 8) as u8);
        // Strong red chroma at black: green would go negative.
        let p = yuv_to_rgba(16, 16, 240);
        assert_eq!(p[0], 179); // (409·112 + 128) >> 8
        assert_eq!(p[1], 0);
    }

    #[test]
    fn negative_sums_floor() {
        // 298·(−1) + 128 = −170 → −170 >> 8 = −1 → 0 (floor, then clamp).
        assert_eq!(yuv_to_rgba(15, 128, 128), [0, 0, 0, 255]);
    }

    #[test]
    fn nearest_chroma_at_odd_positions() {
        // 3×3 picture: chroma 2×2. Pixel (2, 2) uses chroma (1, 1).
        let y = [126u8; 9];
        let u = [128, 128, 128, 240];
        let v = [128u8; 4];
        let rgba = i420_to_rgba(3, 3, &y, &u, &v);
        let at = |x: usize, yy: usize| &rgba[(yy * 3 + x) * 4..(yy * 3 + x) * 4 + 4];
        assert_eq!(at(1, 1), &[128, 128, 128, 255]);
        assert_eq!(at(2, 2), &yuv_to_rgba(126, 240, 128));
        assert_eq!(at(2, 1), &[128, 128, 128, 255]);
        // Short planes give black instead of panicking.
        assert_eq!(&i420_to_rgba(2, 2, &[], &[], &[])[..4], &[0, 0, 0, 255]);
    }
}

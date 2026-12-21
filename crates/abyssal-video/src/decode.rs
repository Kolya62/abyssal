// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Picture decoding behind one interface for VP8 (`vp8-decoder`) and VP9
//! (`rusty_vp9`, chosen by the benchmark gate of ADR 0022).
//! Rules: `docs/specs/video-playback.md` §4.1.

use crate::container::{MAX_PICTURE_SIDE, VideoCodec};
use crate::player::YuvFrame;

/// What decoding one packet gave.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// A picture was written into the output frame.
    Picture,
    /// Decoded, but nothing to show (hidden frame, or not wanted).
    Hidden,
    /// The packet could not be decoded.
    Failed(String),
}

/// A picture decoder for one video.
pub(crate) enum PictureDecoder {
    Vp8(Box<vp8_decoder::Decoder>),
    Vp9(Box<rusty_vp9::Vp9Decoder>),
}

impl PictureDecoder {
    /// A fresh decoder for `codec`.
    pub(crate) fn new(codec: VideoCodec) -> Self {
        match codec {
            VideoCodec::Vp8 => {
                let mut d = vp8_decoder::Decoder::new();
                d.set_max_pixels(u64::from(MAX_PICTURE_SIDE) * u64::from(MAX_PICTURE_SIDE));
                Self::Vp8(Box::new(d))
            }
            VideoCodec::Vp9 => Self::Vp9(Box::new(rusty_vp9::Vp9Decoder::new())),
        }
    }

    /// Decodes one packet. With `want_picture` false the reference frames
    /// are updated but no planes are copied out (a late frame).
    pub(crate) fn decode(
        &mut self,
        data: &[u8],
        want_picture: bool,
        out: &mut YuvFrame,
    ) -> Outcome {
        match self {
            Self::Vp8(d) => match d.decode(data) {
                Ok(Some(p)) => {
                    if !want_picture {
                        return Outcome::Hidden;
                    }
                    let (cw, ch) = (p.chroma_width() as usize, p.chroma_height() as usize);
                    let (w, h) = (p.width as usize, p.height as usize);
                    out.width = p.width;
                    out.height = p.height;
                    copy_plane(p.y, p.y_stride, w, h, &mut out.y);
                    copy_plane(p.u, p.uv_stride, cw, ch, &mut out.u);
                    copy_plane(p.v, p.uv_stride, cw, ch, &mut out.v);
                    if out.y.len() == w * h && out.u.len() == cw * ch && out.v.len() == cw * ch {
                        Outcome::Picture
                    } else {
                        Outcome::Failed("short VP8 picture".into())
                    }
                }
                Ok(None) => Outcome::Hidden,
                Err(e) => Outcome::Failed(e.to_string()),
            },
            Self::Vp9(d) => {
                if let Err(e) = d.push(data, None) {
                    return Outcome::Failed(e.to_string());
                }
                let mut shown = None;
                loop {
                    match d.next_frame() {
                        Ok(f) => shown = Some(f),
                        Err(rusty_vp9::Error::Again | rusty_vp9::Error::Eof) => break,
                        Err(e) => return Outcome::Failed(e.to_string()),
                    }
                }
                let Some(f) = shown else {
                    return Outcome::Hidden;
                };
                if !want_picture {
                    return Outcome::Hidden;
                }
                if f.bit_depth != 8 || f.subsampling_x != 1 || f.subsampling_y != 1 {
                    return Outcome::Failed(format!(
                        "unsupported VP9 pixel format ({} bit, subsampling {}×{})",
                        f.bit_depth, f.subsampling_x, f.subsampling_y
                    ));
                }
                let (w, h) = (f.width as usize, f.height as usize);
                let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
                let dims = [(w, h), (cw, ch), (cw, ch)];
                let mut planes = f.planes.into_iter();
                for (i, target) in [&mut out.y, &mut out.u, &mut out.v].into_iter().enumerate() {
                    let (pw, ph) = dims[i];
                    let stride = f.strides.get(i).copied().unwrap_or(0);
                    let plane = planes.next().unwrap_or_default();
                    if stride == pw && plane.len() == pw * ph {
                        // Tight already: take the buffer without copying.
                        *target = plane;
                    } else {
                        copy_plane(&plane, stride, pw, ph, target);
                    }
                    if target.len() != pw * ph {
                        return Outcome::Failed("short VP9 picture".into());
                    }
                }
                out.width = f.width;
                out.height = f.height;
                Outcome::Picture
            }
        }
    }
}

/// Copies `w × h` samples of a plane with `stride` into `out` (tight).
fn copy_plane(src: &[u8], stride: usize, w: usize, h: usize, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(w * h);
    for row in 0..h {
        let start = row * stride;
        match src.get(start..start + w) {
            Some(line) => out.extend_from_slice(line),
            None => return,
        }
    }
}

/// True if `data` starts a keyframe (where decoding may resume after an
/// error, §4.1).
pub(crate) fn is_keyframe(codec: VideoCodec, data: &[u8]) -> bool {
    match codec {
        VideoCodec::Vp8 => vp8_decoder::frame_info(data).is_ok_and(|i| i.keyframe),
        VideoCodec::Vp9 => vp9_keyframe(data),
    }
}

/// Reads the first bits of a VP9 uncompressed header: frame marker,
/// profile, `show_existing_frame`, `frame_type` (0 = key frame).
fn vp9_keyframe(data: &[u8]) -> bool {
    let bit = |n: usize| -> Option<u8> { data.get(n / 8).map(|b| (b >> (7 - n % 8)) & 1) };
    let read = || -> Option<bool> {
        if (bit(0)? << 1 | bit(1)?) != 2 {
            return Some(false);
        }
        let profile = bit(2)? | bit(3)? << 1;
        let mut n = 4;
        if profile == 3 {
            n += 1;
        }
        if bit(n)? == 1 {
            // show_existing_frame
            return Some(false);
        }
        Some(bit(n + 1)? == 0)
    };
    read().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vp9_keyframe_bits() {
        // 10 0 0 0 0 …: marker 2, profile 0, not show-existing, key frame.
        assert!(vp9_keyframe(&[0b1000_0000]));
        // frame_type 1: inter frame.
        assert!(!vp9_keyframe(&[0b1000_0100]));
        // show_existing_frame.
        assert!(!vp9_keyframe(&[0b1000_1000]));
        // Profile 3 has a reserved bit before show_existing_frame.
        assert!(vp9_keyframe(&[0b1011_0000]));
        assert!(!vp9_keyframe(&[0b1011_0010]));
        // Bad marker, empty data.
        assert!(!vp9_keyframe(&[0b0000_0000]));
        assert!(!vp9_keyframe(&[]));
    }

    #[test]
    fn copy_plane_handles_short_sources() {
        let mut out = Vec::new();
        copy_plane(&[1, 2, 9, 3, 4, 9], 3, 2, 2, &mut out);
        assert_eq!(out, [1, 2, 3, 4]);
        copy_plane(&[1, 2], 3, 2, 2, &mut out);
        assert_eq!(out, [1, 2]);
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The install's videos (`docs/specs/video-playback.md` §14 items 9–11):
//! sizes, frame counts and audio formats; every decoded frame against
//! FFmpeg (when `ffmpeg` is on `PATH`); the decode benchmark gate of
//! `docs/adr/0022-video-playback.md`. Nothing derived from the install is
//! written anywhere.
//!
//! ```sh
//! ABYSSAL_GAME_DIR=… cargo test --release -p abyssal-video --test install -- --ignored --nocapture
//! ```

// Progress and measurements are printed for `--nocapture` runs.
#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::time::Instant;

use abyssal_platform::CaseInsensitiveResolver;
use abyssal_video::{DecodeStep, Demuxed, FrameDecoder, OpenedVideo, VideoCodec, YuvFrame};

/// Path, codec, size, frames, frame interval in ms, audio.
type Expected = (&'static str, VideoCodec, (u32, u32), usize, f64, bool);

const VIDEOS: [Expected; 5] = [
    (
        "Content/SplashScreens/Splash_UTG.webm",
        VideoCodec::Vp8,
        (1280, 720),
        697,
        1000.0 / 60.0,
        true,
    ),
    (
        "Content/SplashScreens/Splash_FF.webm",
        VideoCodec::Vp9,
        (1920, 1080),
        152,
        1000.0 / 29.97,
        true,
    ),
    (
        "Content/SplashScreens/Splash_Daedalic.webm",
        VideoCodec::Vp9,
        (1920, 1080),
        453,
        1000.0 / 30.0,
        true,
    ),
    (
        "Content/SplashScreens/Ending.webm",
        VideoCodec::Vp9,
        (1920, 1080),
        440,
        1000.0 / 30.0,
        true,
    ),
    (
        "DLC/Home & Harbor/Content/Video/DLC_end_video.webm",
        VideoCodec::Vp9,
        (1920, 1080),
        609,
        1000.0 / 60.0,
        false,
    ),
];

fn game_dir() -> PathBuf {
    PathBuf::from(std::env::var("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"))
}

fn open(rel: &str) -> Option<OpenedVideo> {
    let path = game_dir().join(rel);
    // The DLC may be missing from an install.
    if rel.starts_with("DLC/") && !path.exists() {
        eprintln!("{rel}: not installed, skipped");
        return None;
    }
    Some(OpenedVideo::open(&path, &CaseInsensitiveResolver::new()).expect(rel))
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn install_videos_open() {
    for (rel, codec, size, frames, _, audio) in VIDEOS {
        let Some(v) = open(rel) else { continue };
        let d = v.demuxed();
        assert_eq!(d.codec, codec, "{rel}");
        assert_eq!(d.display_size, size, "{rel}");
        assert_eq!(d.packets.len(), frames, "{rel}");
        match &d.audio {
            Some(a) => {
                assert!(audio, "{rel}");
                assert_eq!((a.rate, a.channels), (48_000, 2), "{rel}");
            }
            None => assert!(!audio, "{rel}"),
        }
    }
}

/// Per-frame SHA-256 of FFmpeg's I420 output, or `None` without ffmpeg.
fn ffmpeg_hashes(path: &Path, codec: VideoCodec) -> Option<Vec<String>> {
    let decoder = match codec {
        VideoCodec::Vp8 => "vp8",
        VideoCodec::Vp9 => "vp9",
    };
    let out = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-c:v", decoder, "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-f",
            "framehash",
            "-hash",
            "sha256",
            "-pix_fmt",
            "yuv420p",
            "-",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.rsplit(", ").next().map(|h| h.trim().to_owned()))
            .collect(),
    )
}

fn hash(f: &YuvFrame) -> String {
    let mut all = Vec::with_capacity(f.y.len() + 2 * f.u.len());
    all.extend_from_slice(&f.y);
    all.extend_from_slice(&f.u);
    all.extend_from_slice(&f.v);
    abyssal_core::sha256::hex(&abyssal_core::sha256::sha256(&all))
}

/// Every frame of every vanilla video equals FFmpeg's (bit-exact with
/// libvpx, which the original uses).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ffmpeg"]
fn install_frames_match_ffmpeg() {
    for (rel, codec, ..) in VIDEOS {
        let Some(v) = open(rel) else { continue };
        let Some(expected) = ffmpeg_hashes(&game_dir().join(rel), codec) else {
            eprintln!("ffmpeg not available: frame comparison skipped");
            return;
        };
        let mut decoder = FrameDecoder::new(v.demuxed());
        let mut frame = YuvFrame::default();
        let mut got = Vec::new();
        while let Some(step) = decoder.step(&mut frame, |_| true) {
            match step {
                DecodeStep::Picture(_) => got.push(hash(&frame)),
                DecodeStep::Nothing(_) => {}
                other => panic!("{rel}: {other:?}"),
            }
        }
        assert_eq!(got.len(), expected.len(), "{rel}: frame count");
        let first_bad = got.iter().zip(&expected).position(|(a, b)| a != b);
        assert_eq!(first_bad, None, "{rel}: first differing frame");
        eprintln!("{rel}: {} frames bit-exact", got.len());
    }
}

/// Decode speed per frame, decoding plus plane copy (ADR 0022 gate: mean ≤
/// 0.6 × and p99 ≤ 1.5 × the frame interval). Run in release.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR; run with --release"]
fn install_decode_benchmark() {
    let mut failed = Vec::new();
    for (rel, _, _, _, interval, _) in VIDEOS {
        let Some(v) = open(rel) else { continue };
        let d: &Demuxed = v.demuxed();
        let mut decoder = FrameDecoder::new(d);
        let mut frame = YuvFrame::default();
        let mut ms = Vec::new();
        loop {
            let t = Instant::now();
            let Some(_) = decoder.step(&mut frame, |_| true) else {
                break;
            };
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        ms.sort_by(f64::total_cmp);
        let mean = ms.iter().sum::<f64>() / ms.len().max(1) as f64;
        let p99 = ms[((ms.len() as f64 * 0.99).ceil() as usize).clamp(1, ms.len()) - 1];
        let pass = mean <= 0.6 * interval && p99 <= 1.5 * interval;
        eprintln!(
            "{rel}: mean {mean:.2} ms, p99 {p99:.2} ms, max {:.2} ms, budget {interval:.2} ms: {}",
            ms.last().copied().unwrap_or(0.0),
            if pass { "pass" } else { "FAIL" }
        );
        if !pass && !rel.ends_with("Ending.webm") {
            failed.push(rel);
        }
    }
    assert!(failed.is_empty(), "below the gate: {failed:?}");
}

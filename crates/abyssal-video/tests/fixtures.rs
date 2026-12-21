// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Opening and decoding our own test videos (`tests/fixtures/generate.sh`,
//! FFmpeg's synthetic generators). Test plan: `docs/specs/video-playback.md`
//! §14 items 1–3.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use abyssal_platform::CaseInsensitiveResolver;
use abyssal_video::container::demux;
use abyssal_video::{
    DecodeStep, Demuxed, FrameDecoder, FramePicker, OpenError, OpenedVideo, VideoCodec, VideoState,
    YuvFrame,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(fixture(name)).expect("fixture")
}

fn open(name: &str) -> Demuxed {
    demux(&bytes(name)).expect("demux")
}

/// SHA-256 of a frame's I420 bytes (what `ffmpeg -f framehash -hash sha256`
/// prints for `yuv420p`).
fn hash(f: &YuvFrame) -> String {
    let mut all = f.y.clone();
    all.extend_from_slice(&f.u);
    all.extend_from_slice(&f.v);
    abyssal_core::sha256::hex(&abyssal_core::sha256::sha256(&all))
}

/// Decodes every frame; the steps and the hashes of the pictures.
fn decode_all(d: &Demuxed) -> (Vec<DecodeStep>, Vec<(usize, String)>) {
    let mut decoder = FrameDecoder::new(d);
    let mut frame = YuvFrame::default();
    let mut steps = Vec::new();
    let mut pictures = Vec::new();
    while let Some(step) = decoder.step(&mut frame, |_| true) {
        if let DecodeStep::Picture(i) = step {
            pictures.push((i, hash(&frame)));
        }
        steps.push(step);
    }
    (steps, pictures)
}

// Reference hashes from `ffmpeg -i <file> -map 0:v:0 -f framehash -hash
// sha256 -pix_fmt yuv420p -` (FFmpeg's VP8/VP9 decoders match libvpx).
const VP8_HASHES: [&str; 6] = [
    "9af2a4737e24ad612f753d5d4d86cec6d14f3ba605bd15c63dfd115d7d48581d",
    "a6502ecbb70f80a43495f6e0d9f1e12607d5788b2dc2885d9fc17463a49d8d26",
    "3f8540ce057bb76ff729935fb7cc4b21fd72013fbb61fc6dcead08a9f783f5a0",
    "9af2a4737e24ad612f753d5d4d86cec6d14f3ba605bd15c63dfd115d7d48581d",
    "b3d215e9001ecd78aa912419008378ad4f035ec4f8a466136ab4161083fd130f",
    "f695e8492edf64c0a1613b24b83065c41c84f57f18b1daeeb4a238b3c066dc35",
];
const VP9_HASHES: [&str; 6] = [
    "ebcc0ec88c5dffdc3ac7b01d1dcbffb3122d70eed85152b3d9f10161894912b4",
    "5730d2388973395c86d99f096ef9892d295304cff85da341c6295f67e5ee5e51",
    "5730d2388973395c86d99f096ef9892d295304cff85da341c6295f67e5ee5e51",
    "ebcc0ec88c5dffdc3ac7b01d1dcbffb3122d70eed85152b3d9f10161894912b4",
    "7db9cdacb3316d1ce6291c35ac106dcf8bea53ed714791b77b9fc1b57049e702",
    "4620e134ff18915761f32c8b99903cb06e9601b858543f69193a00e33914f612",
];

fn assert_hashes(d: &Demuxed, expected: &[&str]) {
    let (_, pictures) = decode_all(d);
    let got: Vec<&str> = pictures.iter().map(|(_, h)| h.as_str()).collect();
    assert_eq!(got, expected);
}

#[test]
fn vp8_with_opus() {
    let d = open("vp8_opus.webm");
    assert_eq!(d.codec, VideoCodec::Vp8);
    assert_eq!(d.display_size, (64, 36));
    assert_eq!(d.packets.len(), 6);
    let audio = d.audio.as_ref().expect("audio");
    assert_eq!((audio.rate, audio.channels), (48_000, 2));
    assert!(!audio.packets.is_empty());
    assert_hashes(&d, &VP8_HASHES);
}

#[test]
fn vp9_with_opus() {
    let d = open("vp9_opus.webm");
    assert_eq!(d.codec, VideoCodec::Vp9);
    assert_eq!(d.display_size, (64, 36));
    assert!(d.audio.is_some());
    assert_hashes(&d, &VP9_HASHES);
}

#[test]
fn vp9_without_audio() {
    let d = open("vp9_silent.webm");
    assert!(d.audio.is_none() && d.audio_ignored.is_none());
    // 60 fps: blocks at 0, 17, 33, 50, 67, 83 ms; frame k shows at T(k−1).
    let ms: Vec<i64> = (0..d.schedule.len())
        .map(|i| (d.schedule.show_time(i).unwrap_or(-1.0) * 1000.0).round() as i64)
        .collect();
    assert_eq!(ms, [0, 0, 17, 33, 50, 67]);
    assert_eq!((d.schedule.end() * 1000.0).round() as i64, 67);
}

#[test]
fn alpha_side_stream_is_ignored() {
    let d = open("vp9_alpha.webm");
    assert_eq!(d.packets.len(), 6);
    assert_hashes(&d, &VP9_HASHES);
}

#[test]
fn first_video_track_is_used() {
    let d = open("two_tracks.webm");
    assert_eq!(d.display_size, (64, 36));
    assert_hashes(&d, &VP9_HASHES);
}

#[test]
fn unusable_audio_plays_silently() {
    let d = open("vp9_vorbis.webm");
    assert!(d.audio.is_none());
    assert!(
        d.audio_ignored
            .as_deref()
            .is_some_and(|w| w.contains("A_VORBIS"))
    );
    let d = open("vp9_opus6.webm");
    assert!(d.audio.is_none());
    assert!(
        d.audio_ignored
            .as_deref()
            .is_some_and(|w| w.contains("channel"))
    );
}

#[test]
fn unknown_video_codec_is_an_open_error() {
    let mut b = bytes("vp9_silent.webm");
    let at = b.windows(5).position(|w| w == b"V_VP9").expect("codec id");
    b[at..at + 5].copy_from_slice(b"V_XYZ");
    assert_eq!(
        demux(&b).err(),
        Some(OpenError::UnsupportedCodec("V_XYZ".into()))
    );
}

#[test]
fn broken_files_fail_without_panicking() {
    let b = bytes("vp9_opus.webm");
    let mut header = b.clone();
    header[..4].fill(0);
    assert!(matches!(demux(&header), Err(OpenError::Container(_))));
    assert!(matches!(demux(&[]), Err(OpenError::Container(_))));
    // Truncated anywhere: an error or fewer frames, never a panic, and
    // whatever was read decodes without panicking.
    for cut in (0..b.len()).step_by(97) {
        if let Ok(d) = demux(&b[..cut]) {
            let (steps, _) = decode_all(&d);
            assert!(!steps.iter().any(|s| matches!(s, DecodeStep::Panicked(_))));
        }
    }
}

#[test]
fn missing_file_is_not_found() {
    let resolver = CaseInsensitiveResolver::new();
    let missing = fixture("no_such_video.webm");
    assert_eq!(
        OpenedVideo::open(&missing, &resolver).err(),
        Some(OpenError::NotFound)
    );
    // Case-insensitive lookup.
    assert!(OpenedVideo::open(&fixture("VP9_Silent.WEBM"), &resolver).is_ok());
}

/// Bit-flipped packets: errors, never panics; decoding resumes at the next
/// keyframe.
#[test]
fn corrupt_frames_wait_for_the_next_keyframe() {
    for (name, expected) in [("vp9_opus.webm", VP9_HASHES), ("vp8_opus.webm", VP8_HASHES)] {
        let mut d = open(name);
        // Keyframes every 3 frames: cut frame 1 short.
        d.packets[1].truncate(3);
        let (steps, pictures) = decode_all(&d);
        assert_eq!(steps[0], DecodeStep::Picture(0), "{name}");
        assert!(
            matches!(steps[1], DecodeStep::Failed(1, _)),
            "{name}: {:?}",
            steps[1]
        );
        assert_eq!(steps[2], DecodeStep::Nothing(2), "{name}");
        assert_eq!(steps[3], DecodeStep::Picture(3), "{name}");
        let at3 = pictures
            .iter()
            .find(|(i, _)| *i == 3)
            .map(|(_, h)| h.as_str());
        assert_eq!(at3, Some(expected[3]), "{name}");
    }
    // Random bit flips (fixed seed): no panic escapes.
    let base = open("vp9_opus.webm");
    let mut seed = 0x2545_f491_u32;
    for _ in 0..40 {
        let mut d = base.clone();
        for p in &mut d.packets {
            for _ in 0..4 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                if !p.is_empty() {
                    let i = seed as usize % p.len();
                    p[i] ^= 1 << (seed % 8);
                }
            }
        }
        let _ = decode_all(&d);
    }
}

fn play_to_end(name: &str) -> (Vec<usize>, Option<u64>) {
    let video = OpenedVideo::from_demuxed(Path::new(name), open(name));
    let playback = video.start(7, Instant::now());
    assert_eq!(playback.handle.id(), 7);
    drop(playback.audio);
    let mut picker = FramePicker::default();
    let mut shown = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while playback.handle.state() == VideoState::Playing {
        assert!(Instant::now() < deadline, "{name} never finished");
        if let Some(f) = picker.take_due(&playback.source, Instant::now()) {
            shown.push(f.index);
            playback.source.recycle(f);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    (shown, playback.handle.take_decode_error())
}

#[test]
fn plays_to_the_end_in_order() {
    let (shown, error) = play_to_end("vp9_silent.webm");
    assert!(error.is_none());
    assert!(!shown.is_empty());
    assert!(shown.windows(2).all(|w| w[0] < w[1]), "{shown:?}");
}

#[test]
fn audio_stream_carries_the_whole_track() {
    let video = OpenedVideo::from_demuxed(Path::new("vp8"), open("vp8_opus.webm"));
    let playback = video.start(1, Instant::now());
    let audio = playback.audio.expect("audio");
    assert_eq!((audio.rate, audio.channels), (48_000, 2));
    let mut samples = 0;
    while let Ok(block) = audio.blocks.recv_timeout(Duration::from_secs(5)) {
        samples += block.len();
    }
    // 0.2 s of tone plus the encoder's priming samples (kept, §6.1).
    let frames = samples / 2;
    assert!((9_600..=11_000).contains(&frames), "{frames}");
}

#[test]
fn dropping_the_handle_stops_the_workers() {
    let video = OpenedVideo::from_demuxed(Path::new("vp8"), open("vp8_opus.webm"));
    let playback = video.start(1, Instant::now());
    let audio = playback.audio.expect("audio");
    drop(playback.handle);
    // Whatever was queued may still arrive; then the channel disconnects.
    let started = Instant::now();
    while audio.blocks.recv_timeout(Duration::from_secs(2)).is_ok() {
        assert!(started.elapsed() < Duration::from_secs(2));
    }
    assert!(started.elapsed() < Duration::from_secs(2));
}

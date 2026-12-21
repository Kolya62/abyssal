// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `abyssal video-frame`: saves frame N of each intro video (or of the given
//! videos) as a PNG at the picture's own size, decoded and converted exactly
//! as the game shows it (`docs/specs/video-playback.md` §4.1, §5.1; the GPU
//! pass equals this conversion byte for byte). For the screenshot parity
//! check against the original (§14 item 12): capture the original on the
//! same frame and compare after scaling to the picture size. Nothing is
//! written into the install.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_ui::screens::intro::INTRO_VIDEOS;
use abyssal_video::convert::i420_to_rgba;
use abyssal_video::{DecodeStep, FrameDecoder, OpenedVideo, YuvFrame};

/// Decodes up to frame `index`; the frame if it is a shown picture.
fn decode_frame(video: &OpenedVideo, index: usize) -> anyhow::Result<YuvFrame> {
    let mut decoder = FrameDecoder::new(video.demuxed());
    let mut frame = YuvFrame::default();
    loop {
        match decoder.step(&mut frame, |i| i == index) {
            Some(DecodeStep::Picture(i)) if i == index => return Ok(frame),
            Some(DecodeStep::Panicked(i)) => anyhow::bail!("the decoder failed at frame {i}"),
            Some(DecodeStep::Nothing(i) | DecodeStep::Failed(i, _)) if i == index => {
                anyhow::bail!("frame {index} shows no picture")
            }
            Some(_) => {}
            None => anyhow::bail!("the video has {} frames", video.demuxed().packets.len()),
        }
    }
}

/// The output file name: the video's file stem and the frame index.
fn output_name(video: &Path, index: usize) -> String {
    let stem = video
        .file_stem()
        .map_or_else(|| "video".to_owned(), |s| s.to_string_lossy().into_owned());
    format!("{stem}_frame{index:05}.png")
}

/// Runs the command.
pub fn run(game_dir: Option<&Path>, index: usize, out: &Path, videos: &[PathBuf]) -> ExitCode {
    let install = match GameInstall::discover(game_dir) {
        Ok(install) => install,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::from(2);
        }
    };
    let videos: Vec<PathBuf> = if videos.is_empty() {
        INTRO_VIDEOS.iter().map(|(p, _)| PathBuf::from(p)).collect()
    } else {
        videos.to_vec()
    };
    if let Err(e) = std::fs::create_dir_all(out) {
        tracing::error!("{}: {e}", out.display());
        return ExitCode::FAILURE;
    }
    let resolver = CaseInsensitiveResolver::new();
    let mut failed = false;
    for rel in &videos {
        let path = install.root.join(rel);
        let result = OpenedVideo::open(&path, &resolver)
            .map_err(anyhow::Error::from)
            .and_then(|v| decode_frame(&v, index))
            .and_then(|f| {
                let rgba = i420_to_rgba(f.width, f.height, &f.y, &f.u, &f.v);
                let target = out.join(output_name(rel, index));
                image::save_buffer(
                    &target,
                    &rgba,
                    f.width,
                    f.height,
                    image::ExtendedColorType::Rgba8,
                )?;
                Ok(target)
            });
        match result {
            Ok(target) => tracing::info!(
                "{}: frame {index} saved to {}",
                rel.display(),
                target.display()
            ),
            Err(e) => {
                tracing::error!("{}: {e:#}", rel.display());
                failed = true;
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_names() {
        assert_eq!(
            output_name(Path::new("Content/SplashScreens/Splash_FF.webm"), 30),
            "Splash_FF_frame00030.png"
        );
    }

    /// Frame N of our own fixture equals the frame the player decodes.
    #[test]
    fn decodes_the_requested_frame() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../abyssal-video/tests/fixtures/vp9_silent.webm");
        let video = OpenedVideo::open(&fixture, &CaseInsensitiveResolver::new()).expect("open");
        let f = decode_frame(&video, 3).expect("frame 3");
        assert_eq!((f.index, f.width, f.height), (3, 64, 36));
        assert!(decode_frame(&video, 99).is_err());
    }
}

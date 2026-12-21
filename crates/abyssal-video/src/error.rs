// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Why a video could not be opened (`video-playback.md` §11).

/// An open failure; the caller applies its flow's rule (§7.4, §8, §9).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    /// The file does not exist or cannot be read.
    #[error("file not found")]
    NotFound,
    /// The EBML header, segment or a cluster could not be parsed.
    #[error("not a WebM/Matroska file: {0}")]
    Container(String),
    /// The file has no video track.
    #[error("no video track")]
    NoVideoTrack,
    /// The first video track is neither `V_VP8` nor `V_VP9`.
    #[error("unsupported video codec {0}")]
    UnsupportedCodec(String),
    /// The file is larger than [`crate::container::MAX_FILE_BYTES`].
    #[error("file too large")]
    FileTooLarge,
    /// The picture is larger than [`crate::container::MAX_PICTURE_SIDE`]
    /// on a side, or empty.
    #[error("picture too large")]
    PictureTooLarge,
}

impl OpenError {
    /// The Fluent message id of the `$reason` (`video-playback.md` §11.2)
    /// and its arguments.
    pub fn reason_id(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::NotFound => ("video-reason-not-found", None),
            Self::Container(_) => ("video-reason-container", None),
            Self::NoVideoTrack => ("video-reason-no-video", None),
            Self::UnsupportedCodec(codec) => ("video-reason-codec", Some(codec.as_str())),
            Self::FileTooLarge => ("video-reason-file-too-large", None),
            Self::PictureTooLarge => ("video-reason-picture-too-large", None),
        }
    }
}

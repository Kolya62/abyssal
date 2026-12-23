// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A picture is on the graphics card once, for as long as anybody shows it
//! (`docs/adr/0023-texture-pipeline.md` §2).

use std::path::Path;

use abyssal_render::{GpuContext, Texture, TextureKind};

#[test]
#[ignore = "needs a Vulkan GPU"]
fn a_picture_is_shared_while_somebody_holds_it() {
    let gpu = GpuContext::headless().expect("a graphics card");
    let path = Path::new("sheet.png");
    assert!(gpu.textures.find(path, TextureKind::PLAIN).is_none());
    let made = Texture::from_rgba(&gpu, 2, 1, &[7; 8], "sheet");
    let first = gpu.textures.share(path, made);
    let second = gpu.textures.find(path, TextureKind::PLAIN).expect("held");
    assert_eq!(first.texture, second.texture, "one texture on the card");
    assert_eq!((second.width, second.height), (2, 1));
    // Not in another kind.
    let smaller = TextureKind {
        mipmaps: true,
        ..TextureKind::PLAIN
    };
    assert!(gpu.textures.find(path, smaller).is_none());
    drop(first);
    let third = gpu.textures.find(path, TextureKind::PLAIN);
    assert!(third.is_some(), "the second still holds it");
    drop((second, third));
    assert!(gpu.textures.find(path, TextureKind::PLAIN).is_none());
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The sprite element shared by map entity prefabs.
//! Rules: `docs/specs/map-entity-prefabs.md` §2.

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_xml::Element;

use super::attrs::{bool_or, color_or, f32_or, vec2_or, vec4};

/// Resolves a content path of the owning package to a real file.
pub type Resolve<'a> = dyn Fn(&str) -> Option<PathBuf> + 'a;

/// How a bare texture file name is completed (§2.5).
#[derive(Clone, Copy)]
pub struct TextureContext<'a> {
    /// Folder of the prefab's XML file, as a content path (`Content/Items`).
    pub folder: &'a str,
    /// Resolver of the owning package.
    pub resolve: &'a Resolve<'a>,
}

impl std::fmt::Debug for TextureContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextureContext")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

/// True for a bare file name: non-empty, no `/`, no `%ModDir` (§2.5).
pub fn is_bare(texture: &str) -> bool {
    !texture.is_empty()
        && !texture.contains('/')
        && !texture.to_ascii_lowercase().contains("%moddir")
}

/// The content path a `texture` value refers to, with the folder prepended
/// to bare names when `with_folder`.
pub fn texture_path(texture: &str, folder: &str, with_folder: bool) -> String {
    let trimmed: Vec<&str> = texture.trim().split('/').map(str::trim_end).collect();
    let joined = trimmed.join("/");
    if with_folder && is_bare(&joined) && !folder.is_empty() {
        format!("{}/{joined}", folder.trim_end_matches('/'))
    } else {
        joined
    }
}

/// A parsed sprite.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteDef {
    /// The `texture` value as written.
    pub texture_raw: String,
    /// The texture file, if it exists.
    pub texture: Option<Arc<std::path::Path>>,
    /// Source rectangle in texels: x, y, w, h. A zero size means "the whole
    /// texture" once it is loaded (§2.3 step 3).
    pub source: [f32; 4],
    /// Pivot relative to the source rectangle (0..1).
    pub origin: [f32; 2],
    /// Size relative to the source rectangle.
    pub size: [f32; 2],
    /// Depth, clamped to [0.001, 0.999].
    pub depth: f32,
    /// May the sprite mirror when the instance flips (`canflipx/y`).
    pub can_flip: [bool; 2],
    /// Initial sprite flips (`fliphorizontal`, `flipvertical`; structures).
    pub flip: [bool; 2],
    /// `color` (structure background sprites), white by default.
    pub color: [u8; 4],
}

impl SpriteDef {
    /// True when the source size is zero on both axes.
    pub fn uses_whole_texture(&self) -> bool {
        self.source[2] == 0.0 && self.source[3] == 0.0
    }

    /// Source size in texels (zero until known for whole-texture sprites).
    pub fn source_size(&self) -> [f32; 2] {
        [self.source[2], self.source[3]]
    }
}

/// Parses a sprite element. `with_folder` says whether this element kind
/// prepends the XML folder to bare names (§2.5). `None` (with an error
/// message) when the texture is missing.
pub fn parse_sprite(
    el: &Element,
    ctx: TextureContext<'_>,
    with_folder: bool,
) -> Result<SpriteDef, String> {
    let raw = el.attr("texture").unwrap_or("").trim().to_owned();
    if raw.is_empty() {
        return Err(format!("sprite <{}> doesn't have a texture", el.name));
    }
    let path = texture_path(&raw, ctx.folder, with_folder);
    let texture = (ctx.resolve)(&path).map(|p| Arc::from(p.as_path()));
    let mut source = el.attr("sourcerect").map(vec4).unwrap_or([0.0; 4]);
    if el.attr("sheetindex").is_some() {
        let index = vec2_or(el, "sheetindex", [0.0; 2]);
        let cell = vec2_or(el, "sheetelementsize", [0.0; 2]);
        source = [index[0] * cell[0], index[1] * cell[1], cell[0], cell[1]];
    }
    let h = bool_or(el, "fliphorizontal", false);
    let v = bool_or(el, "flipvertical", false);
    Ok(SpriteDef {
        texture_raw: raw,
        texture,
        source,
        origin: vec2_or(el, "origin", [0.5, 0.5]),
        size: vec2_or(el, "size", [1.0, 1.0]),
        depth: f32_or(el, "depth", 0.001).clamp(0.001, 0.999),
        can_flip: [bool_or(el, "canflipx", true), bool_or(el, "canflipy", true)],
        // Matches original behaviour: `flipvertical` replaces a horizontal
        // flip instead of adding to it.
        flip: if v { [false, true] } else { [h, false] },
        color: color_or(el, "color", [255; 4]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn none(_: &str) -> Option<PathBuf> {
        None
    }

    #[test]
    fn source_rect_origin_depth() {
        let el = Document::parse(
            r#"<Sprite texture="a.png" sourcerect="1,2,3,4" origin="0,1" depth="0"/>"#,
        )
        .unwrap()
        .root;
        let ctx = TextureContext {
            folder: "Content/Items",
            resolve: &none,
        };
        let s = parse_sprite(&el, ctx, true).unwrap();
        assert_eq!(s.source, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(s.origin, [0.0, 1.0]);
        assert_eq!(s.depth, 0.001);
        let el = Document::parse(
            r#"<Sprite texture="a.png" sourcerect="1,2,3,4" sheetindex="2,1" sheetelementsize="10,20" depth="5" flipvertical="true" fliphorizontal="true"/>"#,
        )
        .unwrap()
        .root;
        let s = parse_sprite(&el, ctx, true).unwrap();
        assert_eq!(s.source, [20.0, 20.0, 10.0, 20.0]);
        assert_eq!(s.depth, 0.999);
        assert_eq!(s.flip, [false, true]);
    }

    #[test]
    fn texture_folder_rules() {
        assert_eq!(
            texture_path("a.png", "Content/Items", true),
            "Content/Items/a.png"
        );
        assert_eq!(texture_path("a.png", "Content/Items", false), "a.png");
        assert_eq!(
            texture_path("Content/x/a.png ", "F", true),
            "Content/x/a.png"
        );
        assert_eq!(texture_path("%ModDir%a.png", "F", true), "%ModDir%a.png");
        // Backslashes are not checked: such a path counts as bare.
        assert_eq!(
            texture_path(r"Content\x.png", "F", true),
            r"F/Content\x.png"
        );
    }
}

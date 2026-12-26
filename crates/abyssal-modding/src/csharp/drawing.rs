// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What C# mods draw (`docs/specs/plugins.md` §7.5). They draw into lists; those come here once for every
//! picture, and the viewer draws them like its own. The other end is `compat/src/Game/Drawing.cs`.

use std::path::PathBuf;

use bevy_ecs::prelude::World;

use super::wire::Value;
use super::{Plugins, call};
use crate::windows::WidgetId;

/// One thing that is drawn: a part of an image, a filled shape, or a text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stroke {
    /// The image by the number its mod gave it; `None`: one white pixel, made larger.
    pub image: Option<u32>,
    /// Where its origin lies (pixels; in the world: display units with Y down).
    pub at: [f32; 2],
    /// The part of the image: x, y, width, height.
    pub source: Option<[f32; 4]>,
    /// Its colour, already multiplied with its alpha.
    pub color: [u8; 4],
    /// How far it is turned around its origin, clockwise.
    pub rotation: f32,
    /// The origin in pixels of the image.
    pub origin: [f32; 2],
    /// How much larger than the image it is.
    pub scale: [f32; 2],
    /// Mirrored left to right, and upside down.
    pub flip: [bool; 2],
    /// How far behind.
    pub depth: f32,
    /// A text with the name of its font instead of an image.
    pub text: Option<(String, String)>,
}

/// What is on an image of a mod.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// Its colours row by row, already multiplied with their alpha.
    Pixels(Vec<u8>),
    /// The file it is of.
    File(PathBuf),
    /// What has been drawn into it.
    Strokes(Vec<Stroke>),
}

/// An image that is new, or has changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// Its number.
    pub number: u32,
    /// Grows with every change.
    pub version: u32,
    /// Width and height.
    pub size: [u32; 2],
    /// What is on it.
    pub content: Content,
}

/// What the mods want to see in the next picture.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Picture {
    /// The windows of their own that are shown.
    pub shown: Vec<WidgetId>,
    /// What components draw over the screen.
    pub over: Vec<Stroke>,
    /// What controls draw that mods have written themselves.
    pub own: Vec<(WidgetId, Vec<Stroke>)>,
    /// What is drawn in the world.
    pub world: Vec<Stroke>,
    /// Images that were not there before.
    pub images: Vec<Image>,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (now, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*now)
    }
    fn numbers<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut all = [0.0; N];
        for n in &mut all {
            *n = f32::from_le_bytes(self.take()?);
        }
        // What is no number is drawn nowhere.
        all.iter().all(|n| n.is_finite()).then_some(all)
    }
    fn text(&mut self) -> Option<String> {
        let length = u32::from_le_bytes(self.take()?) as usize;
        let (now, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(String::from_utf8_lossy(now).into_owned())
    }

    fn stroke(&mut self) -> Option<Stroke> {
        let [flags] = self.take()?;
        let image = u32::from_le_bytes(self.take()?);
        let at = self.numbers()?;
        let source = if flags & 2 != 0 {
            Some(self.numbers()?)
        } else {
            None
        };
        let color = self.take()?;
        let [rotation] = self.numbers()?;
        let (origin, scale) = (self.numbers()?, self.numbers()?);
        let [depth] = self.numbers()?;
        let text = if flags & 1 != 0 {
            Some((self.text()?, self.text()?))
        } else {
            None
        };
        Some(Stroke {
            image: Some(image).filter(|n| *n != 0),
            at,
            source,
            color,
            rotation,
            origin,
            scale,
            flip: [flags & 4 != 0, flags & 8 != 0],
            depth,
            text,
        })
    }
}

/// The strokes in these bytes, up to the first that cannot be read.
fn strokes(value: &Value) -> Vec<Stroke> {
    let Value::Bytes(bytes) = value else {
        return Vec::new();
    };
    let mut from = Reader(bytes);
    std::iter::from_fn(|| from.stroke()).collect()
}

fn image(value: &Value) -> Option<Image> {
    let [number, version, w, h, content] = value.list() else {
        return None;
    };
    let whole = |v: &Value| v.number().map(|n| n as u32);
    let size = [whole(w)?, whole(h)?];
    let content = match content {
        Value::Bytes(pixels) if pixels.len() == size[0] as usize * size[1] as usize * 4 => {
            Content::Pixels(pixels.clone())
        }
        Value::Text(file) => Content::File(file.into()),
        Value::List(all) => Content::Strokes(all.first().map(strokes).unwrap_or_default()),
        _ => return None,
    };
    Some(Image {
        number: whole(number)?,
        version: whole(version)?,
        size,
        content,
    })
}

/// Lets the mods draw a picture, so many seconds after the last one. `None`: there are none that draw.
pub fn frame(world: &mut World, seconds: f32) -> Option<Picture> {
    let plugins = world.get_resource::<Plugins>()?;
    let settings = &plugins.settings;
    if settings.server || settings.packages.iter().all(|p| p.plugin.is_empty()) {
        return None;
    }
    let answer = call(world, "frame", vec![seconds.into()])?;
    let [shown, over, own, in_world, images] = answer.list() else {
        return None;
    };
    let widget = |v: &Value| v.number().map(|n| WidgetId(n as u32));
    Some(Picture {
        shown: shown.list().iter().filter_map(widget).collect(),
        over: strokes(over),
        own: { own.list().iter() }
            .filter_map(|one| {
                let [of, drawn] = one.list() else {
                    return None;
                };
                Some((widget(of)?, strokes(drawn)))
            })
            .collect(),
        world: strokes(in_world),
        images: images.list().iter().filter_map(image).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_are_read_as_c_sharp_writes_them() {
        let mut bytes = vec![2 | 4];
        bytes.extend(7_u32.to_le_bytes());
        let mut put = |all: &[f32]| all.iter().for_each(|n| bytes.extend(n.to_le_bytes()));
        put(&[10.0, 20.0, 1.0, 2.0, 3.0, 4.0]);
        bytes.extend([1, 2, 3, 4]);
        for n in [0.5_f32, 6.0, 7.0, 2.0, 3.0, 0.25] {
            bytes.extend(n.to_le_bytes());
        }
        let one = bytes.len();
        // A second one ends too early.
        bytes.extend([0, 0, 0]);
        let read = strokes(&Value::Bytes(bytes));
        assert_eq!(one, 1 + 4 + 24 + 4 + 24);
        assert_eq!(
            read,
            [Stroke {
                image: Some(7),
                at: [10.0, 20.0],
                source: Some([1.0, 2.0, 3.0, 4.0]),
                color: [1, 2, 3, 4],
                rotation: 0.5,
                origin: [6.0, 7.0],
                scale: [2.0, 3.0],
                flip: [true, false],
                depth: 0.25,
                text: None,
            }]
        );
    }
}

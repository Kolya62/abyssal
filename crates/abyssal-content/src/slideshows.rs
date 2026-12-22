// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Slideshows (`Slideshows` files): full-screen pictures with a text each,
//! shown at the start and the end of a campaign.
//! Rules: `docs/specs/round-flow.md` §6.3.

use abyssal_xml::Element;

use crate::prefabs::attrs::{f32_or, str_or};
use crate::prefabs::sprite::{SpriteDef, TextureContext, parse_sprite};

/// One picture with its text and times (s).
#[derive(Debug, Clone, PartialEq)]
pub struct Slide {
    /// Text key, or the text itself.
    pub text: String,
    /// `<Portrait>`.
    pub portrait: Option<SpriteDef>,
    /// `fadeindelay` (0) and `fadeinduration` (2) of the picture.
    pub fade_in: [f32; 2],
    /// `fadeoutduration` (2), used after the last slide.
    pub fade_out: f32,
    /// `textfadeindelay` (2) and `textfadeinduration` (3).
    pub text_fade_in: [f32; 2],
    /// `pressanykeydelay` (twice the text's delay).
    pub press_key_delay: f32,
}

/// A slideshow.
#[derive(Debug, Clone, PartialEq)]
pub struct Slideshow {
    /// `identifier`.
    pub identifier: String,
    /// The slides in order.
    pub slides: Vec<Slide>,
}

impl Slideshow {
    fn parse(el: &Element, ctx: TextureContext<'_>, errors: &mut Vec<String>) -> Self {
        let slide = |s: &Element| {
            let portrait = s.children.iter().rfind(|c| c.is("portrait"));
            let text_delay = f32_or(s, "textfadeindelay", 2.0);
            Slide {
                text: str_or(s, "text").to_owned(),
                portrait: portrait.and_then(|p| match parse_sprite(p, ctx, false) {
                    Ok(p) => Some(p),
                    Err(e) => {
                        errors.push(e.to_string());
                        None
                    }
                }),
                fade_in: [
                    f32_or(s, "fadeindelay", 0.0),
                    f32_or(s, "fadeinduration", 2.0),
                ],
                fade_out: f32_or(s, "fadeoutduration", 2.0),
                text_fade_in: [text_delay, f32_or(s, "textfadeinduration", 3.0)],
                press_key_delay: f32_or(s, "pressanykeydelay", text_delay * 2.0),
            }
        };
        Self {
            identifier: str_or(el, "identifier").trim().to_owned(),
            slides: el
                .children
                .iter()
                .filter(|c| c.is("slide"))
                .map(slide)
                .collect(),
        }
    }
}

/// Reads a `Slideshows` file; a later slideshow with the same identifier
/// replaces the earlier one.
pub fn read(
    root: &Element,
    ctx: TextureContext<'_>,
    out: &mut Vec<Slideshow>,
    errors: &mut Vec<String>,
) {
    let mut add = |el: &Element| {
        let s = Slideshow::parse(el, ctx, errors);
        out.retain(|o| !o.identifier.eq_ignore_ascii_case(&s.identifier));
        out.push(s);
    };
    if root.is("slideshow") {
        add(root);
    }
    for el in &root.children {
        if el.is("override") {
            el.children.iter().for_each(&mut add);
        } else if el.is("slideshow") {
            add(el);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slides_have_defaults_and_can_be_replaced() {
        let doc = abyssal_xml::Document::parse(
            r#"<Slideshows>
              <Slideshow identifier="a"><Slide text="one"/></Slideshow>
              <override><Slideshow identifier="A">
                <Slide text="x" fadeindelay="3" fadeinduration="5" textfadeindelay="7">
                  <Portrait texture="p.png" sourcerect="0,0,20,10"/></Slide>
                <Slide text="y"/>
              </Slideshow></override></Slideshows>"#,
        )
        .expect("xml");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let ctx = TextureContext {
            folder: "",
            resolve: &none,
        };
        let (mut out, mut errors) = (Vec::new(), Vec::new());
        read(&doc.root, ctx, &mut out, &mut errors);
        let [s] = out.as_slice() else {
            panic!("one slideshow");
        };
        let [x, y] = s.slides.as_slice() else {
            panic!("two slides");
        };
        assert_eq!((x.fade_in, x.text_fade_in), ([3.0, 5.0], [7.0, 3.0]));
        assert_eq!(x.press_key_delay, 14.0);
        assert!(x.portrait.is_some() && y.portrait.is_none());
        assert_eq!((y.fade_in, y.fade_out), ([0.0, 2.0], 2.0));
        assert!(errors.is_empty());
    }
}

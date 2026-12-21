// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `ItemLabel` in the simulation: the stored text and colour, the
//! `set_text` / `set_text_color` inputs and the server's debounced text
//! event. Layout, localisation and scrolling are the client's
//! (`crates/abyssal/src/view/labels.rs`).
//!
//! Rules: `docs/specs/misc-item-components.md` §6.1 (data), §6.2
//! (signals), §6.6 (network and save).

use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, World};

use super::{MiscEvent, MiscKind, MiscParts, STEP, attr};

/// Matches original behaviour: the server's quiet time before a changed
/// text is sent (§6.6, §8).
pub const QUIET_TIME: f32 = 0.1;

/// The label's simulation state.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// `Text`: a text tag or a literal.
    pub text: String,
    /// `TextColor`.
    pub color: [u8; 4],
    /// The last `set_text_color` value received.
    pub last_color_text: Option<String>,
    /// Bumped on every text or colour change.
    pub version: u64,
    /// The quiet timer of a pending text event.
    pub quiet: Option<f32>,
    /// The text of the last event (the loaded text at first).
    pub last_sent: String,
}

impl Label {
    /// Instance attributes over the prefab's, over the defaults (§6.1).
    pub fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        let text = attr(prefab, saved, "text").unwrap_or_default().to_owned();
        Self {
            color: attr(prefab, saved, "textcolor")
                .map_or([0, 0, 0, 255], abyssal_xml::color::parse_color_or_white),
            last_color_text: None,
            version: 0,
            quiet: None,
            last_sent: text.clone(),
            text,
        }
    }

    /// `set_text` (§6.2): an equal value changes nothing; otherwise the
    /// text is replaced (no length cap) and the quiet timer restarts.
    /// Returns true when the text changed.
    pub fn set_text(&mut self, value: &str) -> bool {
        if value == self.text {
            return false;
        }
        value.clone_into(&mut self.text);
        self.version += 1;
        self.quiet = Some(QUIET_TIME);
        true
    }

    /// `set_text_color` (§6.2): a value different from the last one
    /// received is parsed (failure → white) and remembered.
    pub fn set_text_color(&mut self, value: &str) -> bool {
        if self.last_color_text.as_deref() == Some(value) {
            return false;
        }
        self.color = abyssal_xml::color::parse_color_or_white(value);
        self.last_color_text = Some(value.to_owned());
        self.version += 1;
        true
    }

    /// One step of the quiet timer; the text to send when it ran out and
    /// differs from the last one sent (§6.6).
    pub fn tick(&mut self, dt: f32) -> Option<String> {
        let left = self.quiet? - dt;
        if left > 0.0 {
            self.quiet = Some(left);
            return None;
        }
        self.quiet = None;
        if self.text == self.last_sent {
            return None;
        }
        self.last_sent.clone_from(&self.text);
        Some(self.text.clone())
    }

    /// The attributes a save writes for the text and colour (§6.6): the
    /// text and the colour as `r,g,b,a`.
    pub fn save_attributes(&self) -> Vec<(String, String)> {
        let [r, g, b, a] = self.color;
        vec![
            ("Text".into(), self.text.clone()),
            ("TextColor".into(), format!("{r},{g},{b},{a}")),
        ]
    }
}

fn with_label<R>(
    world: &mut World,
    e: Entity,
    index: usize,
    f: impl FnOnce(&mut Label) -> R,
) -> Option<R> {
    let mut parts = world.get_mut::<MiscParts>(e)?;
    match &mut parts.0.get_mut(index)?.kind {
        MiscKind::Label(l) => Some(f(l)),
        _ => None,
    }
}

/// The label's inputs (§6.2); the handler replaces the generic one.
pub(crate) fn signal(world: &mut World, e: Entity, index: usize, name: &str, value: &str) {
    match name {
        "set_text" => {
            with_label(world, e, index, |l| l.set_text(value));
        }
        "set_text_color" => {
            with_label(world, e, index, |l| l.set_text_color(value));
        }
        _ => {}
    }
}

/// The server's quiet timer (§6.6).
pub(crate) fn update(world: &mut World, e: Entity, index: usize) {
    if let Some(Some(text)) = with_label(world, e, index, |l| l.tick(STEP))
        && let Some(item) = super::gid(world, e)
    {
        super::event(world, MiscEvent::LabelText { item, text });
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server's banner over the lobby's main panel, and the pieces of it
//! the server list's info panel shares.
//! Rules: `docs/specs/net-lobby-screen.md` §2.

use super::model::{LobbyAction, ServerTags, ServerView};
use super::widgets::{named, px};
use crate::color::Color;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::host_server::PlayStyle;
use crate::screens::main_menu::MenuTexts;
use crate::style::{State, UiSprite};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent};

/// The picture of a play style.
pub(crate) fn play_style_picture(ui: &Ui, style: PlayStyle) -> Option<UiSprite> {
    let name = format!("PlayStyleBanner.{}", style.name());
    let style = ui.resources().styles.style(&name)?;
    style.sprites_for(State::None).next().cloned()
}

/// A slanted tag as large as its text plus `margin` (scaled); `in_row`: its
/// parent is a row of tags.
pub(crate) fn tag(
    ui: &mut Ui,
    parent: NodeId,
    layout: Layout,
    margin: [f32; 2],
    in_row: bool,
) -> Tag {
    let id = ui.text(
        Some(parent),
        layout,
        "",
        Alignment::CENTER,
        StyleRef::Named("GUISlopedHeader"),
    );
    ui.set_text_options(id, Some("SmallFont"), false, None);
    ui.set_text_color(id, Color::WHITE);
    ui.set_text_padding(id, [0.0; 4]);
    Tag { id, margin, in_row }
}

/// A slanted tag.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tag {
    /// The text block.
    pub id: NodeId,
    margin: [f32; 2],
    in_row: bool,
}

impl Tag {
    /// Changes the text and the size with it.
    pub fn set(self, ui: &mut Ui, text: &str) {
        ui.set_text(self.id, text);
        let scale = ui.scale().scale;
        let [w, h] = ui.text_size(self.id);
        let [mw, mh] = self.margin;
        let size = [(w + mw * scale) as i32, (h + mh * scale) as i32];
        ui.set_abs_size(self.id, size);
        ui.set_fixed_size(self.id, true);
        // A row of tags is as high as they are.
        if let Some(row) = ui.node_parent(self.id).filter(|_| self.in_row) {
            ui.set_limits(row, [0, size[1]], [i32::MAX; 2]);
            ui.relayout_group(row);
        }
    }
}

/// Puts the icons of the server's tags into a horizontal group (emptied
/// first).
pub(crate) fn tag_icons(ui: &mut Ui, group: NodeId, t: &dyn MenuTexts, tags: ServerTags) {
    for old in ui.children(group) {
        ui.remove(old);
    }
    for name in tags.names() {
        let style = format!("PlayStyleIcon.{name}");
        let sprite = ui
            .resources()
            .styles
            .style(&style)
            .and_then(|s| s.sprites_for(State::None).next().cloned());
        let Some(sprite) = sprite else { continue };
        let icon = ui.image_sprite(
            Some(group),
            Layout::rel(1.0, 1.0).basis(ScaleBasis::BothHeight),
            sprite.sprite,
            ScaleMode::SmallestExtent,
        );
        ui.set_tooltip(icon, Some(t.game(&format!("servertagdescription.{name}"))));
    }
}

/// The favourite star, with the tool tip for what a click does.
pub(crate) fn set_favorite(ui: &mut Ui, tick: NodeId, t: &dyn MenuTexts, on: bool) {
    ui.set_ticked(tick, on);
    let key = if on {
        "removefromfavorites"
    } else {
        "addtofavorites"
    };
    ui.set_tooltip(tick, Some(t.game(key)));
}

/// The banner.
#[derive(Debug)]
pub(super) struct Banner {
    picture: NodeId,
    style_tag: Tag,
    public_tag: Tag,
    /// The name and its shadow.
    name: [NodeId; 2],
    message: NodeId,
    icons: NodeId,
    settings: NodeId,
    favorite: NodeId,
    shown: Option<ServerView>,
}

impl Banner {
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts) -> Self {
        let whole = ui.frame(Some(parent), Layout::rel(1.0, 0.15), StyleRef::None);
        ui.set_focusable(whole, false);
        let picture = ui.image_sprite(
            Some(whole),
            Layout::rel(1.0, 1.0),
            crate::style::SpriteDef {
                texture: None,
                source: None,
                size: [1.0, 1.0],
                overrides: Vec::new(),
            },
            ScaleMode::LargestExtent,
        );
        ui.set_focusable(picture, false);
        let inner = Layout::rel(0.98, 0.9).anchor(Anchor::Center);
        let inner = ui.frame(Some(whole), inner, StyleRef::None);
        ui.set_focusable(inner, false);

        let five = px(ui, 5.0);
        let tags = ui.group(Some(inner), Layout::rel(0.5, 0.05), true, Anchor::TopLeft);
        ui.set_group(tags, five, 0.0, false);
        let style_tag = tag(ui, tags, Layout::rel(0.3, 1.0), [25.0, 10.0], true);
        let public_tag = tag(ui, tags, Layout::rel(0.3, 1.0), [25.0, 10.0], true);

        let three = px(ui, 3.0);
        // Abyssal: as wide as the row has room beside the settings button,
        // smaller letters for a longer name (the original lets it run on).
        let mut line = |offset: i32, color: Color| {
            let id = ui.text(
                Some(inner),
                Layout::rel(0.72, 0.3)
                    .anchor(Anchor::CenterLeft)
                    .offset(offset, offset),
                "",
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("LargeFont"), false, None);
            ui.set_auto_scale(id, true, false);
            ui.set_text_color(id, color);
            ui.set_focusable(id, false);
            id
        };
        let shadow = line(three, Color::BLACK);
        let bright = Color::WHITE;
        let name = line(0, bright);
        let bright = named(ui, "TextColorBright");
        ui.set_text_color(name, bright);

        let message = ui.button(
            Some(inner),
            Layout::rel(0.2, 0.15).anchor(Anchor::BottomLeft),
            &t.game("workshopitemdescription"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_auto_scale(message, true, false);

        let icons = ui.group(
            Some(inner),
            Layout::rel(0.5, 0.4).anchor(Anchor::BottomRight),
            true,
            Anchor::BottomRight,
        );
        ui.set_group(icons, five, 0.0, false);
        let top = ui.group(
            Some(inner),
            Layout::rel(0.5, 0.5).anchor(Anchor::TopRight),
            true,
            Anchor::TopRight,
        );
        ui.set_group(top, five, 0.0, false);
        let settings = ui.button(
            Some(top),
            Layout::rel(0.4, 1.0),
            &t.game("ServerSettingsButton"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonFreeScale"),
        );
        ui.set_auto_scale(settings, true, false);
        let favorite = ui.tick_box(
            Some(top),
            Layout::rel(1.0, 1.0).basis(ScaleBasis::BothHeight),
            "",
            StyleRef::Named("GUIServerListFavoriteTickBox"),
        );
        Self {
            picture,
            style_tag,
            public_tag,
            name: [name, shadow],
            message,
            icons,
            settings,
            favorite,
            shown: None,
        }
    }

    /// Shows the server's present state.
    pub fn sync(&mut self, ui: &mut Ui, t: &dyn MenuTexts, server: &ServerView) {
        let old = self.shown.replace(server.clone());
        let changed = |f: &dyn Fn(&ServerView) -> bool| old.as_ref().is_none_or(|o| !f(o));
        if changed(&|o| o.play_style == server.play_style) {
            let picture = play_style_picture(ui, server.play_style);
            let color = picture.as_ref().and_then(|p| p.banner_color);
            ui.set_image_sprite(self.picture, picture.map(|p| p.sprite));
            let name = server.play_style.name();
            self.style_tag
                .set(ui, &t.game(&format!("ServerTag.{name}")));
            ui.set_color(self.style_tag.id, color.unwrap_or(Color::WHITE));
            let tip = t.game(&format!("ServerTagDescription.{name}"));
            ui.set_tooltip(self.style_tag.id, Some(tip));
        }
        if changed(&|o| o.public == server.public) {
            let key = if server.public {
                "PublicLobbyTag"
            } else {
                "PrivateLobbyTag"
            };
            self.public_tag.set(ui, &t.game(key));
        }
        if changed(&|o| o.name == server.name) {
            for id in self.name {
                ui.set_text(id, &server.name);
            }
        }
        if changed(&|o| o.message.is_empty() == server.message.is_empty()) {
            ui.set_enabled(self.message, !server.message.trim().is_empty());
        }
        if changed(&|o| o.tags == server.tags) {
            tag_icons(ui, self.icons, t, server.tags);
        }
        if changed(&|o| o.favorite == server.favorite) {
            set_favorite(ui, self.favorite, t, server.favorite);
        }
    }

    /// True when the welcome message is wanted; other clicks become
    /// actions.
    pub fn event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        event: &UiEvent,
        out: &mut Vec<LobbyAction>,
    ) -> bool {
        match *event {
            UiEvent::Clicked(id) if id == self.message => return true,
            UiEvent::Clicked(id) if id == self.settings => out.push(LobbyAction::OpenSettings),
            UiEvent::Toggled(id, on) if id == self.favorite => {
                set_favorite(ui, id, t, on);
                out.push(LobbyAction::Favorite(on));
            }
            _ => {}
        }
        false
    }

    /// Buttons: message, settings, favourite (tests).
    #[cfg(test)]
    pub fn buttons(&self) -> [NodeId; 3] {
        [self.message, self.settings, self.favorite]
    }
}

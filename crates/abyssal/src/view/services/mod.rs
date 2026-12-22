// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The windows of the outpost services besides the store, as the game
//! screen sees them: at most one is open; it has the mouse and the
//! keyboard and draws the cursor, while the round goes on behind it.
//!
//! Rules: `docs/specs/campaign-ui/README.md` S1; `docs/specs/npc-interactions.md`
//! §4.2, §5.2, §5.3.

mod clinic;
mod hiring;
mod shipyard;
#[cfg(test)]
mod tests;
mod upgrades;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::prefabs::sprite::SpriteDef;
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::sim::npcs::InteractionType;
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::screens::crew_hiring::HiringScreen;
use abyssal_ui::screens::medical_clinic::ClinicScreen;
use abyssal_ui::screens::new_game::CrewArt;
use abyssal_ui::screens::shipyard::ShipyardScreen;
use abyssal_ui::screens::upgrade_store::RefitScreen;
use abyssal_ui::{InputEvent, UiDrawList, UiResources, UiSound};
use abyssal_world::round::RoundView;
use abyssal_xml::Element;

use super::store::Texts;

/// What every window needs of the content.
struct Shared {
    texts: Texts,
    art: Option<Arc<CrewArt>>,
    resolve: Box<super::screen_effects::ContentResolve>,
    sizes: HashMap<std::path::PathBuf, Option<[f32; 2]>>,
    icons: HashMap<String, Option<Icon>>,
}

impl Shared {
    /// The sprite of an element, remembered under `key`.
    fn icon(&mut self, key: &str, el: &Element) -> Option<Icon> {
        if let Some(known) = self.icons.get(key) {
            return known.clone();
        }
        let icon = super::crew::sprite_icon(el, &*self.resolve, &mut self.sizes);
        self.icons.insert(key.to_owned(), icon.clone());
        icon
    }

    /// A sprite of a prefab.
    fn sprite(&mut self, sprite: &SpriteDef) -> Option<Icon> {
        let texture = match &sprite.texture {
            Some(t) => Arc::clone(t),
            None => Arc::from((self.resolve)(&sprite.texture_raw)?.as_path()),
        };
        let [x, y, mut w, mut h] = sprite.source;
        if w <= 0.0 || h <= 0.0 {
            let size = *self.sizes.entry(texture.to_path_buf()).or_insert_with(|| {
                let (w, h) = image::image_dimensions(&*texture).ok()?;
                Some([w as f32, h as f32])
            });
            let [tw, th] = size?;
            w = if w <= 0.0 { tw } else { w };
            h = if h <= 0.0 { th } else { h };
        }
        Some(Icon {
            texture,
            source: [x, y, w, h],
            origin: sprite.origin,
        })
    }
}

/// The first NPC of a service says a line, at most once per `interval`
/// seconds (`README.md` S1).
fn npc_says(view: &mut RoundView<'_>, kind: InteractionType, line: &str, interval: f32) {
    let npc = view.sim.npc_views().into_iter().find(|v| v.kind == kind);
    if let Some(npc) = npc {
        abyssal_sim::sim::ai::say(view.sim.world_mut(), npc.id, line, &[], 0.0, interval);
    }
}

/// The current location's name.
fn location_name(view: &RoundView<'_>) -> String {
    view.session
        .as_deref()
        .and_then(|s| s.map.locations.get(s.map.current_location?))
        .map_or_else(String::new, |l| l.display_name.clone())
}

/// The service windows.
pub struct Services {
    shared: Shared,
    hiring: hiring::HiringView,
    clinic: clinic::ClinicView,
    upgrades: upgrades::UpgradesView,
    shipyard: shipyard::ShipyardView,
    /// Sounds of the next frame.
    sounds: Vec<UiSound>,
}

impl Services {
    /// The closed windows of a round.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
    ) -> anyhow::Result<Self> {
        let language = abyssal_l10n::fluent::effective_language(settings.language.as_deref())
            .original
            .to_owned();
        let g = &settings.graphics;
        let res = UiResources {
            styles: Arc::new(content.styles.clone()),
            fonts: Arc::new(content.fonts.clone()),
            install_root: Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let root = content.install_root.clone();
        let resolver = CaseInsensitiveResolver::new();
        let art = content.new_game.art.clone();
        Ok(Self {
            hiring: hiring::HiringView::new(HiringScreen::new(res.clone(), size, art.clone())?),
            clinic: clinic::ClinicView::new(ClinicScreen::new(res.clone(), size, art.clone())?),
            upgrades: upgrades::UpgradesView::new(RefitScreen::new(res.clone(), size)?),
            shipyard: shipyard::ShipyardView::new(
                ShipyardScreen::new(res, size)?,
                content.new_game.subs.clone(),
                Arc::clone(&content.campaign_map),
            ),
            sounds: Vec::new(),
            shared: Shared {
                texts: Texts(TextStore::build(&content.text_files, &language)),
                art,
                resolve: Box::new(move |raw: &str| {
                    resolver.resolve(&root.join(raw)).map(|r| r.path)
                }),
                sizes: HashMap::default(),
                icons: HashMap::default(),
            },
        })
    }

    /// Opens the window of a service; false when there is none for it.
    pub fn open(&mut self, kind: InteractionType, view: &mut RoundView<'_>) -> bool {
        self.close();
        match kind {
            InteractionType::Crew => self.hiring.open(view, &mut self.shared),
            InteractionType::MedicalClinic => self.clinic.open(view, &mut self.shared),
            // The submarine that is about to go is not worked on.
            InteractionType::Upgrade if !abyssal_world::services::refit::can_refit(view) => {
                npc_says(view, kind, "Dialog.CantUpgrade", 10.0);
                self.sounds.push(UiSound::PickItemFail);
            }
            InteractionType::Upgrade => self.upgrades.open(view, &mut self.shared),
            InteractionType::PurchaseSub => self.shipyard.open(view, None, &self.shared),
            _ => return false,
        }
        true
    }

    /// Closes whatever is open.
    pub fn close(&mut self) {
        self.hiring.screen.close();
        self.clinic.screen.close();
        self.upgrades.screen.close();
        self.shipyard.screen.close();
    }

    /// A window is open: it has the mouse and draws the cursor.
    pub fn is_open(&self) -> bool {
        self.hiring.screen.is_open()
            || self.clinic.screen.is_open()
            || self.upgrades.screen.is_open()
            || self.shipyard.screen.is_open()
    }

    /// Follows the pointer and the window size, and feeds the open window.
    /// Returns whether the event stops here: releases go on to the world,
    /// so that nothing stays held there.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        self.hiring.screen.event(ev);
        self.clinic.screen.event(ev);
        self.upgrades.screen.event(ev);
        self.shipyard.screen.event(ev);
        self.is_open()
            && matches!(
                ev,
                InputEvent::PointerMoved(_)
                    | InputEvent::Wheel(_)
                    | InputEvent::Text(_)
                    | InputEvent::Button { pressed: true, .. }
                    | InputEvent::Key { pressed: true, .. }
            )
    }

    /// One frame; returns the sounds to play.
    pub fn frame(&mut self, view: &mut RoundView<'_>, dt: f32) -> Vec<UiSound> {
        let mut sounds = std::mem::take(&mut self.sounds);
        sounds.extend(self.hiring.frame(view, dt, &mut self.shared));
        sounds.extend(self.clinic.frame(view, dt, &mut self.shared));
        sounds.extend(self.upgrades.frame(view, dt, &mut self.shared));
        sounds.extend(self.shipyard.frame(view, dt, &mut self.shared));
        sounds
    }

    /// Draws the open window and its cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.hiring.screen.draw(list);
        self.clinic.screen.draw(list);
        self.upgrades.screen.draw(list, &self.upgrades.model);
        self.shipyard.screen.draw(list);
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The game screen's side of campaign NPC interactions: style names per
//! interaction type, NPC titles, the hover hint, and using a service NPC
//! (the window of its type; the store opens with the merchant's store key
//! and faction). Windows that do not exist yet show an Abyssal notice.
//!
//! Rules: `docs/specs/npc-interactions.md` §4.2, §5.2–§5.3, §6.1–§6.4;
//! `docs/specs/character-info.md` §5 step 8 (titles); `docs/specs/store.md`
//! §3.8 (merchant faction).

use abyssal_sim::sim::npcs::{InteractionType, NpcView};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::inventory::HudTexts;
use abyssal_world::campaign::CampaignRole;

/// Logs what an outpost's people do in the player's submarine: they have no
/// business there, so the log should say why they came.
#[derive(Debug, Default)]
pub struct Visitors {
    aboard: abyssal_core::collections::HashSet<EntityId>,
    held: abyssal_core::collections::HashMap<EntityId, Vec<EntityId>>,
}

impl Visitors {
    /// Looks around; call about once per second.
    pub fn watch(
        &mut self,
        sim: &Simulation,
        prefabs: &abyssal_content::prefabs::MapPrefabs,
        main: usize,
    ) {
        for b in sim.character_briefs() {
            if b.team != abyssal_content::jobs::Team::FriendlyNpc || !b.alive {
                continue;
            }
            let Some(m) = sim.member_state(b.id) else {
                continue;
            };
            let task = || sim.ai_debug(b.id).chars().take(200).collect::<String>();
            let items = sim.carried_items(b.id);
            if m.sub != Some(main) {
                self.aboard.remove(&b.id);
            } else {
                if self.aboard.insert(b.id) {
                    tracing::info!("outpost: {} ({:?}) comes aboard: {}", m.name, m.job, task());
                }
                let before = self.held.get(&b.id);
                for i in items
                    .iter()
                    .filter(|i| before.is_some_and(|b| !b.contains(i)))
                {
                    let world = sim.world();
                    let what = world
                        .get_resource::<abyssal_sim::sim::EntityIndex>()
                        .and_then(|x| x.get(*i))
                        .and_then(|e| world.get::<abyssal_sim::sim::ItemRef>(e))
                        .and_then(|r| prefabs.items.get(r.prefab))
                        .map_or("something", |p| p.identifier.as_str());
                    tracing::info!("outpost: {} takes {what} aboard: {}", m.name, task());
                }
            }
            self.held.insert(b.id, items);
        }
    }
}

/// The bubble style of a type (`CampaignInteractionBubble.<type>`); a
/// style missing from the install means "no bubble" (§6.1).
pub fn bubble_style(kind: InteractionType) -> Option<String> {
    (kind != InteractionType::None).then(|| format!("CampaignInteractionBubble.{}", kind.name()))
}

/// The indicator style of a type (`CampaignInteractionIcon.<type>`).
pub fn icon_style(kind: InteractionType) -> Option<String> {
    (kind != InteractionType::None).then(|| format!("CampaignInteractionIcon.{}", kind.name()))
}

/// An NPC's title: `npctitle.<prefab>`, else the title of one of its store
/// identifiers, in list order (`character-info.md` §5 step 8).
pub fn title(npc: &NpcView, texts: &dyn HudTexts) -> Option<String> {
    let prefab = npc.prefab.as_ref()?;
    std::iter::once(prefab.as_str())
        .chain(npc.store_identifiers.iter().map(String::as_str))
        .find_map(|id| texts.text(&format!("npctitle.{id}")))
        .filter(|t| !t.trim().is_empty())
}

/// The hover hint of a focused character (§6.4): `CampaignInteraction.<type>`
/// with `[key]` = the Use binding's name, when the hint shows (§1.2).
pub fn hover_hint(
    npc: &NpcView,
    texts: &dyn HudTexts,
    name_of: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    if npc.kind == InteractionType::None || !npc.allowed || !npc.available {
        return None;
    }
    let text = texts.text(&npc.kind.hint_key())?;
    if text.trim().is_empty() {
        return None;
    }
    let key = name_of("Use").unwrap_or_default();
    Some(text.replace("[key]", &key))
}

/// What using a service NPC asks of the game screen (§4.2).
#[derive(Debug, Clone, PartialEq)]
pub enum ServiceWindow {
    /// The store with this key; the merchant's faction becomes the store's
    /// merchant faction (`store.md` §3.8).
    Store {
        /// Store key.
        key: String,
        /// The merchant's faction (may be empty).
        faction: String,
    },
    /// Another service's window (`services`). The notice names those that
    /// do not exist yet.
    Service(InteractionType),
}

/// The NPC interaction handler's client part (§4.1 step 2, §4.2) for a
/// focused NPC whose type is a service: runs the simulation's handler and
/// returns the window to open (`None`: refused, or `Map`).
pub fn use_service(sim: &mut Simulation, npc: EntityId, player: EntityId) -> Option<ServiceWindow> {
    let view = sim.npc_view(npc)?;
    let kind = sim.npc_interact(npc, player)?;
    Some(match kind {
        InteractionType::Store => ServiceWindow::Store {
            key: view.merchant,
            faction: view.faction,
        },
        other => ServiceWindow::Service(other),
    })
}

/// The window of a service an event offers in the name of an NPC.
pub fn offered_service(
    sim: &Simulation,
    npc: EntityId,
    kind: InteractionType,
) -> Option<ServiceWindow> {
    let view = sim.npc_view(npc)?;
    Some(match kind {
        InteractionType::Store => ServiceWindow::Store {
            key: view.merchant,
            faction: view.faction,
        },
        other => ServiceWindow::Service(other),
    })
}

/// How near a merchant or a desk has to be for a client's window to stay open (px).
const DESK_DISTANCE: f32 = 250.0 * 1.25 * 0.9;

/// Whether somebody who offers this is near enough to the player.
fn desk_near(sim: &Simulation, kind: InteractionType) -> bool {
    let me = sim.controlled().and_then(|c| sim.character_brief(c));
    let Some(me) = me.filter(|b| b.alive && !b.incapacitated) else {
        return false;
    };
    let npcs = sim.npc_views().into_iter();
    npcs.filter(|n| n.kind == kind)
        .filter_map(|n| sim.character_brief(n.id))
        .any(|n| {
            let [dx, dy] = [0, 1].map(|i| n.position[i] - me.position[i]);
            dx.hypot(dy) <= DESK_DISTANCE
        })
}

/// Opens the window a service NPC asked for and closes the store when the
/// merchant's wait routine ended (§4.1, §5.3). Called once per frame.
#[allow(clippy::too_many_arguments)]
pub fn apply_service(
    request: Option<ServiceWindow>,
    store: &mut super::store::StoreView,
    services: &mut super::services::Services,
    view: &mut abyssal_world::round::RoundView<'_>,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
    language: Option<&str>,
) {
    if !view.sim.take_npc_waits_ended().is_empty() {
        if store.is_open() {
            store.close();
        }
        services.close();
    }
    // Closed before the server would refuse, not by it (`net-campaign.md` §4.2).
    let bound = view.campaign.role == CampaignRole::Client && !view.campaign.rights.from_afar;
    if bound && store.is_open() && !desk_near(view.sim, InteractionType::Store) {
        store.close();
    }
    let desk = services.desk().filter(|_| bound);
    if desk.is_some_and(|kind| !desk_near(view.sim, kind)) {
        services.close();
    }
    let Some(request) = request else {
        return;
    };
    match request {
        ServiceWindow::Store { key, faction } => {
            match store.open_from_merchant(&key, &faction, view, prefabs) {
                Ok(k) => tracing::info!("store \"{k}\" opened by its merchant"),
                Err(e) => tracing::warn!("merchant store: {e}"),
            }
        }
        ServiceWindow::Service(kind) => {
            if services.open(kind, view) {
                return;
            }
            let own = abyssal_l10n::fluent::Localizer::new(language);
            let text = own.tr("npc-service-map");
            tracing::info!("{} window requested (not implemented yet)", kind.name());
            store.show_notice(&text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct T;

    impl HudTexts for T {
        fn text(&self, tag: &str) -> Option<String> {
            match tag {
                "npctitle.merchantcity" => Some("Merchant".to_owned()),
                "npctitle.hrmanager" => Some("HR Manager".to_owned()),
                "CampaignInteraction.Store" => Some("Press [key] to trade".to_owned()),
                _ => None,
            }
        }
    }

    fn view(kind: InteractionType, prefab: &str, stores: &[&str]) -> NpcView {
        NpcView {
            id: EntityId(1),
            kind,
            allowed: true,
            available: true,
            prefab: Some(prefab.to_owned()),
            store_identifiers: stores.iter().map(|s| (*s).to_owned()).collect(),
            merchant: String::new(),
            faction: String::new(),
            health_window_disabled: true,
            resident: false,
        }
    }

    #[test]
    fn titles_fall_back_to_the_store_identifiers() {
        let v = view(
            InteractionType::Store,
            "merchantuusiturcu",
            &["merchantuusiturcu", "merchantcity"],
        );
        assert_eq!(title(&v, &T).as_deref(), Some("Merchant"));
        let v = view(InteractionType::Crew, "hrmanager", &[]);
        assert_eq!(title(&v, &T).as_deref(), Some("HR Manager"));
        let v = view(InteractionType::Store, "merchantnightclub", &[]);
        assert_eq!(title(&v, &T), None, "the night-club merchant has none");
    }

    #[test]
    fn the_hint_needs_an_allowed_and_available_interaction() {
        let name_of = |k: &str| (k == "Use").then(|| "E".to_owned());
        let mut v = view(InteractionType::Store, "merchantcity", &[]);
        assert_eq!(
            hover_hint(&v, &T, &name_of).as_deref(),
            Some("Press E to trade")
        );
        v.available = false;
        assert_eq!(hover_hint(&v, &T, &name_of), None);
        v.available = true;
        v.allowed = false;
        assert_eq!(hover_hint(&v, &T, &name_of), None);
    }

    #[test]
    fn styles_follow_the_type_names() {
        assert_eq!(
            bubble_style(InteractionType::PurchaseSub).as_deref(),
            Some("CampaignInteractionBubble.PurchaseSub")
        );
        assert_eq!(
            icon_style(InteractionType::MedicalClinic).as_deref(),
            Some("CampaignInteractionIcon.MedicalClinic")
        );
        assert_eq!(bubble_style(InteractionType::None), None);
    }
}

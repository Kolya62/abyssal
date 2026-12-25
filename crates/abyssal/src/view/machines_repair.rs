// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The repair interface on the client: which `Repairable` interfaces the
//! controlled character sees, their models, the quick-time slider and the
//! button actions (a child module of the machine view).
//! Rules: `docs/specs/repair.md` §7.1, §7.2, §7.6, §8;
//! `docs/specs/machine-interfaces.md` §14; `docs/specs/interaction.md`
//! §14.2 (hudpriority).

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::ItemPrefab;
use abyssal_sim::sim::repair::{QuickTime, RepairAction, RepairInterfaceView};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::UiSound;
use abyssal_ui::hud::inventory::HudTexts;
use abyssal_ui::hud::machines::{
    GuiFrameDef, PanelKind, PanelModel, QuickTimeView, RepairModel, RepairRequest, RepairSkillLine,
    RepairUiAction,
};

use super::MachineView;

/// The client's quick-time sliders of the selected item's `Repairable`s
/// (§7.6), created with the interface.
#[derive(Debug, Default)]
pub(super) struct RepairClient {
    /// The item the sliders belong to.
    item: Option<EntityId>,
    /// Slider and "last press succeeded" by component.
    quick: HashMap<usize, (QuickTime, bool)>,
    /// UI sounds of quick-time presses.
    pub sounds: Vec<UiSound>,
}

/// The interface title (§2.1 `header`): the element's `header` id, else the
/// item element's `header` id (each resolved with the usual fallbacks; an
/// id without any text moves on), else the element's `name` attribute as a
/// literal, else empty. Never the item's display name.
pub(super) fn resolve_header(
    texts: &dyn HudTexts,
    element_header: Option<&str>,
    item_header: Option<&str>,
    name: Option<&str>,
) -> String {
    [element_header, item_header]
        .into_iter()
        .flatten()
        .filter(|id| !id.trim().is_empty())
        .find_map(|id| texts.text(id))
        .or_else(|| name.map(str::to_owned))
        .unwrap_or_default()
}

fn ui_action(a: RepairAction) -> RepairUiAction {
    match a {
        RepairAction::None => RepairUiAction::None,
        RepairAction::Repair => RepairUiAction::Repair,
        RepairAction::Sabotage => RepairUiAction::Sabotage,
        RepairAction::Tinker => RepairUiAction::Tinker,
    }
}

fn sim_action(a: RepairUiAction) -> RepairAction {
    match a {
        RepairUiAction::None => RepairAction::None,
        RepairUiAction::Repair => RepairAction::Repair,
        RepairUiAction::Sabotage => RepairAction::Sabotage,
        RepairUiAction::Tinker => RepairAction::Tinker,
    }
}

/// Keeps only the interfaces of the highest `hudpriority` when any is
/// above 0 (`interaction.md` §14.2).
pub(super) fn by_priority(panels: &mut Vec<(i32, PanelModel)>) {
    let top = panels
        .iter()
        .map(|(_, p)| p.props.hud_priority)
        .max()
        .unwrap_or(0);
    if top > 0 {
        panels.retain(|(_, p)| p.props.hud_priority == top);
    }
}

impl RepairClient {
    /// One frame of the sliders (§7.6): each runs while any fixer (any
    /// action, the controlled character or not) works on its component,
    /// and rests at 0.5 with no cooldown when nobody does. A new item
    /// starts new sliders.
    fn tick(&mut self, item: EntityId, views: &[RepairInterfaceView], dt: f32) {
        if self.item != Some(item) {
            self.item = Some(item);
            self.quick.clear();
        }
        for v in views {
            let (q, _) = self.quick.entry(v.component).or_default();
            if v.fixer.is_some() {
                q.update(dt);
            } else {
                *q = QuickTime::default();
            }
        }
    }

    fn view(&self, item: EntityId, component: usize) -> Option<QuickTimeView> {
        if self.item != Some(item) {
            return None;
        }
        let (q, last) = self.quick.get(&component)?;
        Some(QuickTimeView {
            position: q.position(),
            cooldown: q.cooldown.max(0.0),
            last_success: *last,
        })
    }
}

impl MachineView {
    /// The repair interfaces of the selected item that pass the should-draw
    /// rule (§7.1), with their frames and HUD properties.
    pub(super) fn repair_panels(
        &mut self,
        sim: &Simulation,
        controlled: EntityId,
        item: EntityId,
        prefab: &ItemPrefab,
        dt: f32,
    ) -> Vec<PanelModel> {
        let views = sim.repair_interfaces(controlled, item);
        self.repair.tick(item, &views, dt);
        let mut out = Vec::new();
        for v in views.iter().filter(|v| v.shown) {
            let Some(def) = prefab.components.get(v.component) else {
                continue;
            };
            let Some(frame_el) = def.element.children.iter().find(|c| c.is("guiframe")) else {
                continue;
            };
            let frame = match GuiFrameDef::parse(frame_el) {
                Ok(f) => f,
                Err(e) => {
                    tracing::error!("{}: {e}", prefab.identifier);
                    continue;
                }
            };
            let item_header = prefab
                .attributes
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("header"))
                .map(|(_, v)| v.as_str());
            let header = resolve_header(
                &self.texts,
                v.header.as_deref(),
                item_header,
                def.element.attr("name"),
            );
            // `Description` is a literal (§2.1).
            let description = v.description.clone();
            let skills = v
                .skills
                .iter()
                .map(|s| RepairSkillLine {
                    name: self
                        .texts
                        .text(&format!("SkillName.{}", s.identifier))
                        .unwrap_or_else(|| s.identifier.clone()),
                    required: s.required,
                    required_exact: s.required_exact,
                    level: s.level,
                })
                .collect();
            let model = RepairModel {
                header,
                description,
                skills,
                condition: v.condition,
                max_condition: v.max_condition,
                default_max: v.default_max,
                action: ui_action(v.action),
                viewer_is_fixer: v.viewer_is_fixer,
                traitor: v.traitor,
                tinkerable: v.tinkerable,
                can_tinker: v.can_tinker,
                min_sabotage_condition: v.min_sabotage_condition,
                quick_time: self.repair.view(item, v.component),
            };
            out.push(PanelModel {
                component: v.component,
                frame,
                props: super::window_props(sim, item, v.component, &def.element),
                kind: PanelKind::Repair(Box::new(model)),
            });
        }
        out
    }

    /// Applies a repair interface button (§7.2, §7.6).
    pub(super) fn apply_repair(
        &mut self,
        sim: &mut Simulation,
        controlled: EntityId,
        item: EntityId,
        component: usize,
        request: RepairRequest,
    ) {
        match request {
            RepairRequest::Start(action) => {
                let r =
                    sim.request_component_repair(controlled, item, component, sim_action(action));
                tracing::debug!("repair request {action:?} on {}: {r:?}", item.0);
            }
            RepairRequest::QuickTimePress => {
                // Presses count only while the viewer repairs (§7.6).
                let Some(v) = sim
                    .repair_interfaces(controlled, item)
                    .into_iter()
                    .find(|v| v.component == component)
                    .filter(|v| v.viewer_is_fixer && v.action == RepairAction::Repair)
                else {
                    return;
                };
                let fill = if v.default_max > 0.0 {
                    v.condition / v.default_max
                } else {
                    0.0
                };
                if self.repair.item != Some(item) {
                    return;
                }
                let Some((q, last)) = self.repair.quick.get_mut(&component) else {
                    return;
                };
                let success = q.press(fill);
                *last = success;
                self.repair.sounds.push(if success {
                    UiSound::Increase
                } else {
                    UiSound::Decrease
                });
                if let Err(e) = sim.component_repair_boost(controlled, item, component, success) {
                    tracing::debug!("repair boost on {}: {e}", item.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_ui::hud::machines::GuiFrameDef;
    use abyssal_ui::hud::machines::HudProps;

    fn panel(priority: i32) -> (i32, PanelModel) {
        let el = abyssal_xml::Document::parse(&format!(
            r#"<Pump hudpriority="{priority}"><GuiFrame relativesize="0.2,0.2" anchor="Center" style="ItemUI"/></Pump>"#
        ))
        .expect("xml")
        .root;
        let frame = GuiFrameDef::parse(&el.children[0]).expect("frame");
        (
            0,
            PanelModel {
                component: priority as usize,
                frame,
                props: HudProps::parse(&el, None),
                kind: PanelKind::Repair(Box::default()),
            },
        )
    }

    #[test]
    fn highest_priority_wins() {
        let mut panels = vec![panel(0), panel(10), panel(10)];
        by_priority(&mut panels);
        assert_eq!(panels.len(), 2, "pump hidden by the repair interface");
        let mut panels = vec![panel(0), panel(0)];
        by_priority(&mut panels);
        assert_eq!(panels.len(), 2, "no priorities: all");
    }

    #[test]
    fn slider_runs_while_anyone_fixes() {
        let mut c = RepairClient::default();
        let item = EntityId(7);
        let view = |action, fixer: Option<EntityId>, me: bool| RepairInterfaceView {
            component: 1,
            shown: true,
            header: None,
            description: String::new(),
            skills: Vec::new(),
            condition: 40.0,
            max_condition: 100.0,
            default_max: 100.0,
            fixer,
            action,
            viewer_is_fixer: me,
            traitor: false,
            tinkerable: false,
            can_tinker: false,
            min_sabotage_condition: 0.0,
            needs_repair: true,
        };
        c.tick(item, &[view(RepairAction::None, None, false)], 1.0 / 60.0);
        assert_eq!(c.view(item, 1).expect("slider").position, 1.0, "at rest");
        // Someone else sabotages: the slider still runs for this client.
        let other = Some(EntityId(9));
        for _ in 0..30 {
            c.tick(
                item,
                &[view(RepairAction::Sabotage, other, false)],
                1.0 / 60.0,
            );
        }
        let v = c.view(item, 1).expect("slider");
        assert!(v.position < 0.4 && v.position > 0.35, "{}", v.position);
        c.tick(item, &[view(RepairAction::None, None, false)], 1.0 / 60.0);
        assert_eq!(
            c.view(item, 1).expect("slider").position,
            1.0,
            "reset on stop"
        );
        assert!(
            c.view(EntityId(8), 1).is_none(),
            "another item has no slider"
        );
    }

    struct Texts;

    impl HudTexts for Texts {
        fn text(&self, tag: &str) -> Option<String> {
            (tag == "mechanicalrepairsheader").then(|| "Mechanical repairs".to_owned())
        }
    }

    #[test]
    fn header_chain() {
        let h = |e, i, n| resolve_header(&Texts, e, i, n);
        assert_eq!(
            h(Some("mechanicalrepairsheader"), None, Some("x")),
            "Mechanical repairs"
        );
        assert_eq!(
            h(None, Some("mechanicalrepairsheader"), Some("x")),
            "Mechanical repairs",
            "the item's header"
        );
        assert_eq!(
            h(Some("missing"), None, Some("Pump")),
            "Pump",
            "name literal"
        );
        assert_eq!(h(None, None, None), "", "never the display name");
    }
}

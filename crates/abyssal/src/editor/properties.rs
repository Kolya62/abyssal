// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The panel of properties: what it says of the selection, and what its
//! rows and buttons do.
//! Rules: `docs/specs/sub-editor/03-properties.md` §2, §3.2, §4, §6.1; `04-hulls-gaps-waypoints.md` §4.4, §5.5, §7.5.

use abyssal_editor::catalogue::{Property, Type};
use abyssal_editor::document::{EntityType, Handle};
use abyssal_editor::panel::{Line, Section};
use abyssal_editor::tool::Input;
use abyssal_ui::UiEvent;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::sub_editor::form::{Field, Range, Row};
use abyssal_ui::screens::sub_editor::properties::{Change, Piece, PropertyPanel};

use super::Editor;

/// What the rows of a piece stand for: the component and the properties.
type Lines = (Option<usize>, Vec<&'static Property>);

/// The open panel and what its rows stand for.
#[derive(Debug)]
pub struct Shown {
    of: Handle,
    /// The state of the document that it shows, and how much is selected.
    state: (u64, usize),
    panel: PropertyPanel,
    /// For every piece with rows: the component and the properties.
    rows: Vec<Lines>,
}

/// The texts of the values of a spawn point, which are no properties in the game.
const SPAWN: [(&str, &str, &str); 5] = [
    ("spawn", "SpawnType", ""),
    (
        "idcarddesc",
        "IDCardDescription",
        "IDCardDescriptionTooltip",
    ),
    ("idcardtags", "IDCardTags", "IDCardTagsTooltip"),
    ("tags", "spawnpointtags", "spawnpointtagstooltip"),
    ("job", "SpawnpointJobs", "SpawnpointJobsTooltip"),
];

/// A name with spaces before its large letters.
pub(super) fn spaced(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// The name of a property and the tip over it (§2).
fn words(line: &Line, own: &str, t: &dyn MenuTexts) -> (String, String) {
    let (k, p) = (line.kind, line.property.name);
    if let Some((_, label, tip)) = SPAWN
        .iter()
        .find(|(n, ..)| *n == p)
        .filter(|_| k == "WayPoint")
    {
        return (t.game(label), t.game_opt(tip).unwrap_or_default());
    }
    let first = |keys: &[String]| keys.iter().find_map(|key| t.game_opt(key));
    let label = first(&[format!("{k}.{p}"), format!("sp.{k}.{p}.name")]).unwrap_or_else(|| {
        match line.property.fallback {
            Some(key) => t.game_opt(key).unwrap_or_default(),
            None => first(&[p.to_owned(), format!("sp.{p}.name")]).unwrap_or_default(),
        }
    });
    let label = if label.trim().is_empty() {
        spaced(p)
    } else {
        label
    };
    let tip = first(&[
        format!("{own}.{p}.description"),
        format!("sp.{own}.{p}.description"),
        format!("sp.{k}.{p}.description"),
        format!("{k}.{p}.description"),
        format!("{k}.{p}.tooltip"),
        format!("{p}.description"),
        format!("sp.{p}.description"),
    ]);
    (label, tip.unwrap_or_default())
}

/// What changes a value of a type (§1.4): `digits` behind the point, `step` of a click, 0: the usual one.
pub(super) fn control(
    ty: Type,
    range: Option<(f32, f32)>,
    decimals: u8,
    step: f32,
    longest: Option<usize>,
) -> Field {
    const FAR: f32 = 1.0e9;
    let (least, most) = range.unwrap_or((-FAR, FAR));
    let range = |digits: u8| Range {
        least,
        most: most.min(FAR),
        step: if step > 0.0 {
            step
        } else if digits == 0 || most - least > 10.0 {
            1.0
        } else {
            0.1
        },
        digits,
    };
    match ty {
        Type::Bool => Field::Tick,
        Type::Int => Field::Number(range(0)),
        Type::Float => Field::Number(range(decimals)),
        Type::Point => Field::Numbers(&["X", "Y"], range(0)),
        Type::Rect => Field::Numbers(&["X", "Y", "W", "H"], Range::whole(0, 9999)),
        Type::Vector => Field::Numbers(&["X", "Y"], range(decimals)),
        Type::Color => Field::Numbers(&["R", "G", "B", "A"], Range::whole(0, 255)),
        Type::Text | Type::Identifier | Type::TextList => Field::Text(longest, 1),
        Type::Choice(names) => Field::Choice(
            names
                .iter()
                .map(|n| ((*n).to_owned(), (*n).to_owned()))
                .collect(),
        ),
        Type::Flags(names) => Field::Many(
            names
                .iter()
                .map(|n| ((*n).to_owned(), (*n).to_owned()))
                .collect(),
        ),
    }
}

impl Editor {
    fn row(&self, line: &Line, own: &str) -> Row {
        let (label, tip) = words(line, own, &self.texts);
        let field = match line.property.name {
            "job" if line.kind == "WayPoint" => {
                let any = (String::new(), self.texts.game("Any"));
                let jobs = self.jobs.iter().map(|j| {
                    let name = self.texts.game_opt(&format!("jobname.{j}"));
                    (j.clone(), name.unwrap_or_else(|| j.clone()))
                });
                Field::Choice(std::iter::once(any).chain(jobs).collect())
            }
            _ => {
                let p = line.property;
                let longest = p.longest.map(usize::from);
                control(p.ty, p.range, p.decimals, p.step, longest)
            }
        };
        Row {
            label,
            tip,
            field,
            value: line.value.clone(),
        }
    }

    /// The pieces of the panel for an entity, and what the rows stand for.
    fn pieces(&self, handle: Handle) -> (Vec<Piece>, Vec<Lines>) {
        let t = &self.texts;
        let mut pieces = Vec::new();
        let mut rows = Vec::new();
        let Some(entity) = self.session.document().get(handle) else {
            return (pieces, rows);
        };
        let shape = self.session.shapes().get(handle);
        let point = entity.kind == EntityType::WayPoint;
        let path = point && shape.is_some_and(|s| s.sort == abyssal_editor::shapes::Sort::WayPoint);
        pieces.push(Piece::Title(match (point, path) {
            (true, true) => t.game("Waypoint"),
            (true, false) => t.game("Spawnpoint"),
            _ => self.session.name(handle),
        }));
        if let Some(layer) = shape.map(|s| &s.layer).filter(|l| !l.trim().is_empty()) {
            pieces.push(Piece::Note(format!("{}: {layer}", t.game("editor.layer"))));
        }
        let allowed = self.session.allowed_links(handle);
        match entity.kind {
            EntityType::Hull => {
                pieces.push(Piece::Note(t.game("HoldToLink")));
                pieces.push(Piece::Note(t.game("hulllinkinfo")));
            }
            EntityType::WayPoint if path => pieces.push(Piece::Note(t.game("LinkWaypoint"))),
            EntityType::WayPoint => {}
            _ => {
                if let Some(allowed) = &allowed {
                    pieces.push(Piece::Note(t.game("HoldToLink")));
                    let some = if allowed.is_empty() {
                        t.game("None")
                    } else {
                        allowed.join(", ")
                    };
                    pieces.push(Piece::Note(format!("{}: {some}", t.game("AllowedLinks"))));
                }
            }
        }
        for (i, section) in self.session.sections(handle).iter().enumerate() {
            let Section {
                part,
                title,
                groups,
            } = section;
            if i > 0 {
                pieces.push(Piece::Title(title.clone()));
            }
            for (heading, lines) in groups {
                if let Some(key) = heading {
                    pieces.push(Piece::Heading(t.game(key)));
                }
                let own = if part.is_some() {
                    title.as_str()
                } else {
                    entity.kind.element()
                };
                pieces.push(Piece::Rows(
                    lines.iter().map(|l| self.row(l, own)).collect(),
                ));
                rows.push((*part, lines.iter().map(|l| l.property).collect()));
            }
            if i == 0 && matches!(entity.kind, EntityType::Item | EntityType::Structure) {
                pieces.push(Piece::Buttons(vec![
                    (
                        t.game("MirrorEntityX"),
                        t.game("MirrorEntityXToolTip"),
                        true,
                    ),
                    (
                        t.game("MirrorEntityY"),
                        t.game("MirrorEntityYToolTip"),
                        true,
                    ),
                    (t.game("ResetToPrefab"), String::new(), true),
                ]));
            }
        }
        (pieces, rows)
    }

    /// The panel's frame, if it is there.
    #[cfg(test)]
    pub(super) fn panel_frame(&self) -> Option<abyssal_ui::NodeId> {
        self.panel.as_ref().map(|p| p.panel.frame())
    }

    /// Shows the panel for the first selected thing, or none (§4.1).
    pub(super) fn update_panel(&mut self, events: &[UiEvent], dt: f32) {
        let first = self
            .session
            .primary()
            .filter(|_| self.tool.placing().is_none());
        // A drag shows its end, not every step of it.
        let state = (self.session.revision(), self.session.selection.len());
        let mut changes = Vec::new();
        if let Some(shown) = &mut self.panel {
            changes = shown.panel.update(&mut self.ui, events, dt);
        }
        for change in changes {
            self.change(change);
        }
        let Some(first) = first else {
            if let Some(shown) = self.panel.take() {
                shown.panel.close(&mut self.ui);
            }
            return;
        };
        let fits = self
            .panel
            .as_ref()
            .is_some_and(|s| s.of == first && s.state == state);
        if fits {
            return;
        }
        let (pieces, rows) = self.pieces(first);
        if let Some(shown) = &mut self.panel
            && shown.of == first
            && shown.panel.refresh(&mut self.ui, &pieces)
        {
            shown.state = state;
            shown.rows = rows;
            return;
        }
        if let Some(old) = self.panel.take() {
            old.panel.close(&mut self.ui);
        }
        let top = self.ui.rect(self.screen.bar()).h;
        let bottom =
            self.ui.rect(self.screen.menu.frame()).y - (40.0 * self.ui.scale().scale) as i32;
        let panel = PropertyPanel::new(&mut self.ui, pieces, top, bottom);
        self.panel = Some(Shown {
            of: first,
            state: (self.session.revision(), self.session.selection.len()),
            panel,
            rows,
        });
    }

    fn change(&mut self, change: Change) {
        let Some(shown) = &self.panel else { return };
        let first = shown.of;
        match change {
            Change::Value(piece, row, value) => {
                let Some((part, properties)) = shown.rows.get(piece) else {
                    return;
                };
                let (part, Some(property)) = (*part, properties.get(row).copied()) else {
                    return;
                };
                let some = self.session.fellows(first, part);
                self.session.set_property(&some, part, property, &value);
            }
            Change::Button(i) => {
                let all: Vec<Handle> = self.session.selection.iter().collect();
                match i {
                    0 | 1 => self.session.flip(&all, i),
                    _ => self.session.reset(&all),
                }
            }
        }
    }

    /// Space and a click on another thing link the first selected one with it, or take the link away (§6.1).
    pub(super) fn link(&mut self, input: &Input) {
        if !input.space || !input.clicked || input.on_gui {
            return;
        }
        let Some(first) = self.session.primary() else {
            return;
        };
        let kind = self.session.document().get(first).map(|e| e.kind);
        let others = self.session.under(input.at);
        let other = others.into_iter().find(|h| {
            // Points are linked with points, rooms with rooms.
            let of = self.session.document().get(*h).map(|e| e.kind);
            let alone = [EntityType::WayPoint, EntityType::Hull];
            *h != first && (of == kind || !alone.iter().any(|k| of == Some(*k) || kind == Some(*k)))
        });
        if let Some(other) = other.filter(|_| self.session.allowed_links(first).is_some()) {
            self.session.toggle_link(first, other, false);
        }
    }
}

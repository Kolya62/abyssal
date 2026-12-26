// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The parameters at the right: what they say of the mode, and what their
//! rows and buttons do.
//! Rules: `docs/specs/character-editor/04-params-panel.md` §2, §3, §5.

use abyssal_editor::character::field::Field;
use abyssal_editor::character::{Add, Block, File, View};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::sub_editor::form::{Field as Control, Row};
use abyssal_ui::screens::sub_editor::properties::{Change, Piece, Place, PropertyPanel};
use abyssal_ui::{Ui, UiEvent};

use super::{CharacterEditor, PARAMETERS};
use crate::editor::properties::{control, spaced};

/// What a button of the panel does with a block.
#[derive(Debug, Clone, Copy)]
enum Button {
    /// Takes it away.
    Remove(usize),
    /// Puts something into it.
    Add(usize, Add),
}

/// The open panel and what its parts stand for.
#[derive(Debug)]
pub struct Shown {
    view: View,
    panel: PropertyPanel,
    blocks: Vec<Block>,
    /// For every piece with rows: the block and the fields.
    rows: Vec<(usize, Vec<&'static Field>)>,
    buttons: Vec<Button>,
}

impl Shown {
    pub fn close(self, ui: &mut Ui) {
        self.panel.close(ui);
    }
}

/// What the panel is made of.
struct Contents {
    pieces: Vec<Piece>,
    rows: Vec<(usize, Vec<&'static Field>)>,
    buttons: Vec<Button>,
}

/// The name of a field (§3.3).
fn label(name: &str, t: &dyn MenuTexts) -> String {
    let some = |key: &str| t.game_opt(key).filter(|s| !s.trim().is_empty());
    { some(&format!("sp.{name}.name")).or_else(|| some(name)) }.unwrap_or_else(|| spaced(name))
}

fn row(field: &Field, value: &str, t: &dyn MenuTexts) -> Row {
    let tip = { t.game_opt(&format!("sp.{}.description", field.name)) }
        .or_else(|| t.game_opt(&format!("{}.description", field.name)));
    Row {
        label: label(field.name, t),
        tip: tip.unwrap_or_default(),
        field: if field.read_only {
            Control::Fixed
        } else {
            control(field.ty, field.range, field.digits, field.step, None)
        },
        value: Some(value.to_owned()),
    }
}

fn contents(blocks: &[Block], t: &dyn MenuTexts) -> Contents {
    let mut out = Contents {
        pieces: Vec::new(),
        rows: Vec::new(),
        buttons: Vec::new(),
    };
    for (i, block) in blocks.iter().enumerate() {
        let title = block.title.clone();
        if block.removable {
            out.pieces.push(Piece::Part(title));
            out.buttons.push(Button::Remove(i));
        } else {
            out.pieces.push(Piece::Title(title));
        }
        for (heading, lines) in &block.sections {
            if let Some(heading) = heading {
                out.pieces.push(Piece::Heading((*heading).to_owned()));
            }
            let rows = lines.iter().map(|(f, value)| row(f, value, t)).collect();
            out.pieces.push(Piece::Rows(rows));
            out.rows.push((i, lines.iter().map(|(f, _)| *f).collect()));
        }
        for two in block.adds.chunks(2) {
            let words = two.iter().map(|a| (t.game(a.key()), String::new(), true));
            out.pieces.push(Piece::Buttons(words.collect()));
            out.buttons.extend(two.iter().map(|a| Button::Add(i, *a)));
        }
    }
    out
}

impl CharacterEditor {
    /// The panel's frame, if it is there.
    #[cfg(test)]
    pub(super) fn panel_frame(&self) -> Option<abyssal_ui::NodeId> {
        self.panel.as_ref().map(|p| p.panel.frame())
    }

    /// Shows the values of what the mode is about, or nothing.
    pub(super) fn update_panel(&mut self, events: &[UiEvent], dt: f32) {
        let mut changes = Vec::new();
        if let Some(shown) = &mut self.panel {
            changes = shown.panel.update(&mut self.ui, events, dt);
        }
        for change in changes {
            self.change(&change);
        }
        let view = self.view().filter(|_| self.facts.show[PARAMETERS]);
        let Some(view) = view else {
            if let Some(shown) = self.panel.take() {
                shown.close(&mut self.ui);
            }
            self.facts.show[PARAMETERS] = false;
            self.screen.cover(&mut self.ui, 0);
            return;
        };
        if !std::mem::take(&mut self.stale) && self.panel.is_some() {
            return;
        }
        let Some(files) = &self.files else { return };
        let blocks = files.blocks(view, &self.chosen);
        let made = contents(&blocks, &self.texts);
        let mut scroll = None;
        if let Some(shown) = &mut self.panel {
            if shown.view == view && shown.panel.refresh(&mut self.ui, &made.pieces) {
                shown.blocks = blocks;
                shown.rows = made.rows;
                return;
            }
            // The same view with a part more or less stays where it was.
            scroll = (shown.view == view).then(|| shown.panel.scroll(&self.ui));
        }
        if let Some(old) = self.panel.take() {
            old.close(&mut self.ui);
        }
        let place = Place {
            width: self.panel_width(),
            top: 0,
            bottom: self.size.1 as i32,
            framed: false,
        };
        let mut panel = PropertyPanel::at(&mut self.ui, made.pieces, place);
        if let Some(scroll) = scroll {
            panel.set_scroll(&mut self.ui, scroll);
        }
        self.screen.cover(&mut self.ui, place.width);
        self.panel = Some(Shown {
            view,
            panel,
            blocks,
            rows: made.rows,
            buttons: made.buttons,
        });
    }

    fn change(&mut self, change: &Change) {
        let (Some(shown), Some(files)) = (&self.panel, &mut self.files) else {
            return;
        };
        let file = match change {
            Change::Value(piece, row, value) => {
                let Some((i, fields)) = shown.rows.get(*piece) else {
                    return;
                };
                let (Some(block), Some(field)) = (shown.blocks.get(*i), fields.get(*row)) else {
                    return;
                };
                if !files.set(block, field, value) {
                    // The row shows the old value again.
                    self.stale = true;
                    return;
                }
                block.file
            }
            Change::Button(i) => {
                let Some(button) = shown.buttons.get(*i).copied() else {
                    return;
                };
                let (Button::Remove(i) | Button::Add(i, _)) = button;
                let Some(block) = shown.blocks.get(i) else {
                    return;
                };
                match button {
                    Button::Remove(_) => files.remove(block),
                    Button::Add(_, what) => files.add(block, what),
                }
                block.file
            }
        };
        if file == File::Ragdoll {
            // Elements may have come or gone before the selected ones, but never limbs or joints.
            let kinds = ["limb", "joint"].map(|k| files.places(k));
            self.chosen.retain(|p| kinds.iter().any(|k| k.contains(p)));
        }
        self.edited(file);
    }
}

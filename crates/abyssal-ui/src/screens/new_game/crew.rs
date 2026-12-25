// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The New Game panel's crew page: one column per crew member with the
//! portrait, the job row and its randomise button, the name box and the
//! appearance menu (category buttons, head selection list, attachment
//! sliders, colour selectors with hover preview).
//!
//! Rules: `docs/specs/campaign-setup.md` §6.1–§6.6 (portrait §6.3.1). All
//! random choices use the panel's own unsynced generator (§6.4).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::characters::appearance::{AttachmentKind, HeadChoice, HeadLooks, LimbSprite};
use abyssal_content::crew::{JobInfo, NamesFile};
use abyssal_content::jobs::info::InfoHead;
use abyssal_core::random::MtRandom;
use abyssal_xml::Element;

use super::portrait::{Portraits, Sheets, placement};
use crate::color::Color;
use crate::draw::{TextureKey, UiDrawList, UiImage};
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::style::SpriteDef;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent};

/// Maximum length of a crew member's name (§6.3).
const MAX_NAME_LEN: usize = 32;

/// The attachment kind of a list index slot (hair, beard, moustache, face
/// attachment: the order of the saved indices).
fn kind(slot: usize) -> AttachmentKind {
    match slot {
        0 => AttachmentKind::Hair,
        1 => AttachmentKind::Beard,
        2 => AttachmentKind::Moustache,
        _ => AttachmentKind::FaceAttachment,
    }
}

/// Slider label keys per slot (§6.6 item 2).
const SLIDER_LABELS: [&str; 4] = [
    "FaceAttachment.Hair",
    "FaceAttachment.Beard",
    "FaceAttachment.Moustache",
    "FaceAttachment.Accessories",
];

/// Colour selector label keys: hair, facial hair, skin (§6.6 item 3).
const COLOR_LABELS: [&str; 3] = [
    "Customization.HairColor",
    "Customization.FacialHairColor",
    "Customization.SkinColor",
];

/// What the portrait and the appearance menu read of the species (human):
/// head presets, attachments, colour lists and the resolved textures.
#[derive(Debug, Clone, PartialEq)]
pub struct CrewArt {
    /// Heads, attachments and colour lists of the character file.
    pub looks: HeadLooks,
    /// The menu category variable (`MenuCategory var`, upper case; default
    /// `GENDER`).
    pub menu_var: String,
    /// The head limb sprite's source size in texels (0 = the texture's).
    pub head_size: [f32; 2],
    /// The head limb sprite's origin, relative to its size.
    pub head_origin: [f32; 2],
    /// The head texture per head preset (`[VAR]` replaced), if it exists.
    pub heads: Vec<Option<Arc<Path>>>,
    /// The head tint mask per head preset, if any.
    pub masks: Vec<Option<Arc<Path>>>,
    /// Per head attachment, the texture of each of its sprites.
    pub attachment_textures: Vec<Vec<Option<Arc<Path>>>>,
}

impl CrewArt {
    /// Reads the art of a species from its (merged) character element and
    /// its ragdoll's head limb sprite and tint mask (content paths);
    /// `resolve` turns content paths into existing files. `None` without
    /// head presets.
    pub fn new(
        character: &Element,
        head: Option<&LimbSprite>,
        mask: Option<&str>,
        resolve: &dyn Fn(&str) -> Option<PathBuf>,
    ) -> Option<Self> {
        let looks = HeadLooks::read(character)?;
        let menu_var = character
            .child("menucategory")
            .and_then(|m| m.attr("var"))
            .map(|v| v.trim().to_ascii_uppercase())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "GENDER".to_owned());
        let path = |raw: &str| {
            (!raw.trim().is_empty())
                .then(|| resolve(raw))
                .flatten()
                .map(|p| Arc::<Path>::from(p.as_path()))
        };
        let heads = looks
            .presets
            .iter()
            .map(|p| head.and_then(|s| path(&looks.replace_vars(&s.texture, p))))
            .collect();
        let masks = looks
            .presets
            .iter()
            .map(|p| mask.and_then(|m| path(&looks.replace_vars(m, p))))
            .collect();
        // Variables of an attachment's texture: those of the first head
        // that can wear it (they all share the variable's tag).
        let attachment_textures = looks
            .attachments
            .iter()
            .map(|a| {
                let preset = looks
                    .presets
                    .iter()
                    .find(|p| a.tags.iter().all(|t| p.tags.contains(t)))
                    .or_else(|| looks.presets.first());
                a.sprites
                    .iter()
                    .map(|s| preset.and_then(|p| path(&looks.replace_vars(&s.texture, p))))
                    .collect()
            })
            .collect();
        Some(Self {
            menu_var,
            head_size: head.map_or([0.0; 2], LimbSprite::source_size),
            head_origin: head.map_or([0.5; 2], |s| s.origin),
            heads,
            masks,
            attachment_textures,
            looks,
        })
    }

    /// The attachment list of a slot for a preset: `None` (the empty entry)
    /// first, then the matching attachments (§6.4).
    fn list(&self, slot: usize, preset: usize) -> Vec<Option<usize>> {
        self.looks
            .presets
            .get(preset)
            .map(|p| {
                self.looks
                    .attachment_list(&kind(slot), p)
                    .into_iter()
                    .map(|(a, _)| a)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Valid attachments of a slot for a preset (the empty entry excluded).
    fn count(&self, slot: usize, preset: usize) -> usize {
        self.list(slot, preset).len().saturating_sub(1)
    }

    /// The attachments a look shows: list indices out of range show nothing
    /// (§6.4).
    pub(super) fn attachments_of(&self, look: &Look) -> [Option<usize>; 4] {
        std::array::from_fn(|slot| {
            usize::try_from(look.indices[slot])
                .ok()
                .and_then(|i| self.list(slot, look.preset).get(i).copied())
                .flatten()
        })
    }

    /// Every texture file a portrait may need.
    fn files(&self) -> Vec<Arc<Path>> {
        self.heads
            .iter()
            .chain(&self.masks)
            .chain(self.attachment_textures.iter().flatten())
            .flatten()
            .cloned()
            .collect()
    }

    /// The menu category's tags, by identifier descending (ordinal, §6.6).
    fn categories(&self) -> Vec<String> {
        let mut tags = self
            .looks
            .vars
            .iter()
            .find(|(v, _)| v.eq_ignore_ascii_case(&self.menu_var))
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        tags.sort();
        tags.dedup();
        tags.reverse();
        tags
    }

    /// The colour list of a selector (hair, facial hair, skin).
    fn colors(&self, which: usize) -> Vec<[u8; 4]> {
        let list = match which {
            0 => &self.looks.hair_colors,
            1 => &self.looks.facial_hair_colors,
            _ => &self.looks.skin_colors,
        };
        list.iter().map(|(c, _)| *c).collect()
    }

    /// The head sheet cell of a preset (texture, source rect), for the head
    /// selection list.
    fn head_cell(&self, preset: usize) -> Option<(Arc<Path>, [i32; 4])> {
        let texture = self.heads.get(preset)?.clone()?;
        let p = self.looks.presets.get(preset)?;
        let [w, h] = self.head_size;
        let (w, h) = (w as i32, h as i32);
        if w <= 0 || h <= 0 {
            return Some((texture, [0, 0, 0, 0]));
        }
        Some((
            texture,
            [
                (w as f32 * p.sheet_index[0]) as i32,
                (h as f32 * p.sheet_index[1]) as i32,
                w,
                h,
            ],
        ))
    }
}

/// A crew member's head: preset, list indices and colours (§6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Look {
    /// Head preset.
    pub preset: usize,
    /// Hair, beard, moustache and face attachment list indices (0 = none).
    pub indices: [i32; 4],
    /// Hair, facial hair and skin colours.
    pub colors: [[u8; 4]; 3],
}

impl Look {
    pub(super) fn from_choice(art: &CrewArt, choice: HeadChoice) -> Self {
        let head = InfoHead::new(&art.looks, choice);
        Self {
            preset: choice.preset,
            indices: head.list_indices,
            colors: [
                choice.hair_color,
                choice.facial_hair_color,
                choice.skin_color,
            ],
        }
    }

    /// The head as character info creation takes it.
    pub(super) fn choice(&self, art: &CrewArt) -> HeadChoice {
        let a = art.attachments_of(self);
        HeadChoice {
            preset: self.preset,
            hair: a[0],
            beard: a[1],
            moustache: a[2],
            face_attachment: a[3],
            hair_color: self.colors[0],
            facial_hair_color: self.colors[1],
            skin_color: self.colors[2],
        }
    }
}

/// A crew member as the session gets it (§7.2 step 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrewChoice {
    /// Job identifier.
    pub job: String,
    /// The name kept or typed.
    pub name: String,
    /// The job variant (item set).
    pub variant: i32,
    /// Head preset, attachments and colours (`None` without head data).
    pub head: Option<HeadChoice>,
}

/// A colour selector (§6.6 item 3).
#[derive(Debug, Clone)]
pub(super) struct ColorSelector {
    /// Hair (0), facial hair (1) or skin (2).
    pub which: usize,
    /// The dropdown.
    pub drop: NodeId,
    /// The swatch on the dropdown button.
    pub swatch: NodeId,
    /// Cells: button, drawn swatch, colour.
    pub cells: Vec<(NodeId, NodeId, [u8; 4])>,
}

/// The open head selection list (§6.6).
#[derive(Debug, Clone)]
pub(super) struct HeadList {
    /// The overlay holding the glow and the list.
    pub root: NodeId,
    /// Head buttons: button, drawn outline, preset.
    pub buttons: Vec<(NodeId, NodeId, usize)>,
}

/// The appearance menu's components (rebuilt on every head switch).
#[derive(Debug, Clone, Default)]
pub(super) struct Menu {
    /// The randomise button (in the job row, §6.5).
    pub randomize: Option<NodeId>,
    /// Item labels (layout tests).
    #[cfg_attr(not(test), allow(dead_code))]
    pub labels: Vec<NodeId>,
    /// Category buttons and their tags.
    pub categories: Vec<(NodeId, String)>,
    /// Sliders: scroll bar, slot, attachment count.
    pub sliders: Vec<(NodeId, usize, usize)>,
    /// Colour selectors.
    pub colors: Vec<ColorSelector>,
    /// The head selection list, while open.
    pub heads: Option<HeadList>,
}

/// One crew member (§6).
#[derive(Debug, Clone)]
pub(super) struct Member {
    /// Index into the job list.
    pub job: usize,
    /// Job variant.
    pub variant: usize,
    /// Current name.
    pub name: String,
    /// The name was typed by the user (state "user").
    pub named_by_user: bool,
    /// The committed head (`None` without head data).
    pub look: Option<Look>,
    /// A hovered head preset shown instead of the committed one.
    pub head_preview: Option<usize>,
    /// A hovered colour (selector, colour) shown instead of the committed.
    pub color_preview: Option<(usize, [u8; 4])>,
    /// The portrait drawn now and the look it shows.
    pub shown: Option<(Look, Arc<UiImage>)>,
    /// The portrait component.
    pub portrait: NodeId,
    /// The job row.
    pub job_row: NodeId,
    /// The job name (layout tests).
    #[cfg_attr(not(test), allow(dead_code))]
    pub job_name: NodeId,
    /// The name box.
    pub name_box: NodeId,
    /// The appearance frame.
    pub appearance: NodeId,
    /// The appearance menu.
    pub menu: Menu,
}

impl Member {
    /// The look the portrait shows: the committed one with previews.
    pub(super) fn shown_look(&self) -> Option<Look> {
        let mut look = self.look?;
        if let Some(p) = self.head_preview {
            look.preset = p;
        }
        if let Some((which, c)) = self.color_preview {
            look.colors[which] = c;
        }
        Some(look)
    }
}

/// The crew page's state.
#[derive(Debug)]
pub(super) struct CrewPage {
    /// The list item holding the columns side by side.
    pub row: NodeId,
    /// The members in column order.
    pub members: Vec<Member>,
    art: Option<Arc<CrewArt>>,
    names: Option<Arc<NamesFile>>,
    rng: MtRandom,
    sheets: Sheets,
    portraits: Portraits,
    /// Width of the head selection list as a multiple of the menu's.
    heads_width: f32,
}

fn color_of(c: [u8; 4]) -> Color {
    Color::rgba(c[0], c[1], c[2], c[3])
}

impl CrewPage {
    /// An empty page over `row`.
    pub(super) fn new(
        row: NodeId,
        art: Option<Arc<CrewArt>>,
        names: Option<Arc<NamesFile>>,
    ) -> Self {
        Self {
            row,
            members: Vec::new(),
            art,
            names,
            rng: MtRandom::from_u32(fastrand::u32(..)),
            sheets: Sheets::default(),
            portraits: Portraits::default(),
            heads_width: 1.0,
        }
    }

    /// Prepares the page for another screen than the New Game panel: ids of
    /// its images and the width of the head selection list.
    pub(super) fn for_screen(&mut self, screen: u8, heads_width: f32) {
        self.portraits = Portraits::for_screen(screen);
        self.heads_width = heads_width;
        if let Some(art) = &self.art {
            self.sheets.prefetch(&art.files());
        }
    }

    /// The art the page shows.
    pub(super) fn art(&self) -> Option<Arc<CrewArt>> {
        self.art.clone()
    }

    /// The panel's random stream (tests).
    #[cfg(test)]
    pub(super) fn set_rng(&mut self, seed: u32) {
        self.rng = MtRandom::from_u32(seed);
    }

    /// Decoded sheets (tests inject fixtures).
    #[cfg(test)]
    pub(super) fn sheets_mut(&mut self) -> &mut Sheets {
        &mut self.sheets
    }

    fn head_tags(&self, look: Option<Look>) -> Vec<String> {
        match (&self.art, look) {
            (Some(art), Some(l)) => art
                .looks
                .presets
                .get(l.preset)
                .map(|p| p.tags.clone())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn random_name(&self, look: Option<Look>) -> String {
        let tags = self.head_tags(look);
        self.names
            .as_ref()
            .map(|n| n.random_name(&tags))
            .unwrap_or_default()
    }

    /// A random head: preset, attachments, colours (§6.4, §6.5).
    fn random_look(&mut self) -> Option<Look> {
        let art = self.art.clone()?;
        if art.looks.presets.is_empty() {
            return None;
        }
        let choice = art.looks.roll(&mut self.rng);
        Some(Look::from_choice(&art, choice))
    }

    /// §6.1: a new crew and its columns.
    pub(super) fn randomize(&mut self, ui: &mut Ui, t: &dyn MenuTexts, jobs: &[JobInfo]) {
        for child in ui.children(self.row) {
            ui.remove(child);
        }
        self.members.clear();
        if let Some(art) = &self.art {
            self.sheets.prefetch(&art.files());
        }
        let members = abyssal_content::crew::crew_composition(jobs);
        let width = (1.0 / members.len().max(1) as f32).max(0.33);
        ui.recompute();
        for (job, variant) in members {
            let look = self.random_look();
            let name = self.random_name(look);
            let member = self.build_column(ui, t, &jobs[job], job, variant, look, name, width);
            self.members.push(member);
            let i = self.members.len() - 1;
            self.build_menu(ui, t, i);
        }
        ui.recompute();
        self.refresh(ui);
    }

    #[allow(clippy::too_many_arguments)]
    fn build_column(
        &self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        info: &JobInfo,
        job: usize,
        variant: usize,
        look: Option<Look>,
        name: String,
        width: f32,
    ) -> Member {
        let column = ui.group(
            Some(self.row),
            Layout::rel(width, 1.0),
            false,
            Anchor::TopCenter,
        );
        ui.set_focusable(column, false);
        let portrait = ui.custom(Some(column), Layout::rel(1.0, 0.275));
        let job_row = ui.frame(Some(column), Layout::rel(1.0, 0.05), StyleRef::None);
        ui.set_focusable(job_row, false);
        let job_name = ui.text(
            Some(job_row),
            Layout::rel(1.0, 1.0),
            &t.game(&format!("JobName.{}", info.identifier)),
            Alignment::LEFT,
            StyleRef::Default,
        );
        ui.set_focusable(job_name, false);
        ui.set_auto_scale(job_name, true, false);
        let color = info
            .ui_color
            .as_deref()
            .and_then(|c| ui.resources().styles.parse_color(c).ok())
            .unwrap_or(Color::WHITE);
        ui.set_text_color(job_name, color);
        let name_box = ui.text_box(
            Some(column),
            Layout::rel(1.0, 0.1),
            &name,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(name_box, Some(MAX_NAME_LEN));
        let appearance = ui.frame(Some(column), Layout::rel(1.0, 0.6), StyleRef::None);
        ui.set_focusable(appearance, false);
        Member {
            job,
            variant,
            name,
            named_by_user: false,
            look,
            head_preview: None,
            color_preview: None,
            shown: None,
            portrait,
            job_row,
            job_name,
            name_box,
            appearance,
            menu: Menu::default(),
        }
    }

    /// Builds (or rebuilds) a member's appearance menu (§6.6) and moves its
    /// new randomise button into the job row (§6.5).
    pub(super) fn build_menu(&mut self, ui: &mut Ui, t: &dyn MenuTexts, i: usize) {
        let Some(m) = self.members.get_mut(i) else {
            return;
        };
        for child in ui.children(m.appearance) {
            ui.remove(child);
        }
        if let Some(old) = m.menu.randomize.take() {
            ui.remove(old);
        }
        m.menu = Menu::default();
        m.head_preview = None;
        m.color_preview = None;
        let (Some(art), Some(look)) = (self.art.clone(), m.look) else {
            return;
        };
        ui.recompute();
        let list = ui.list_box(
            Some(m.appearance),
            Layout::rel(1.0, 1.0).anchor(Anchor::CenterLeft),
            StyleRef::Default,
        );
        ui.set_focusable(list, false);
        ui.set_list_selectable(list, false);
        ui.recompute();
        let content = ui.list_content(list);
        let mut labels = Vec::new();
        // One list item: a label over a frame holding the control.
        let mut item = |ui: &mut Ui, key: &str| -> NodeId {
            let group = ui.group(
                Some(content),
                Layout::rel(1.0, 0.166),
                false,
                Anchor::TopLeft,
            );
            let label = ui.text(
                Some(group),
                Layout::rel(1.0, 0.5),
                &t.game(key),
                Alignment::LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(label, Some("SubHeadingFont"), false, None);
            ui.set_auto_scale(label, true, false);
            ui.set_focusable(label, false);
            labels.push(label);
            let frame = ui.frame(Some(group), Layout::rel(1.0, 0.5), StyleRef::None);
            ui.set_focusable(frame, false);
            frame
        };
        let control = |w: f32| Layout::rel(w, 1.0).anchor(Anchor::Center);

        // 1. Menu category.
        let frame = item(ui, &art.menu_var.to_ascii_lowercase());
        let buttons = ui.group(Some(frame), control(1.0), true, Anchor::CenterLeft);
        ui.set_group(buttons, 0, 0.05, true);
        let tags = art
            .looks
            .presets
            .get(look.preset)
            .map(|p| p.tags.clone())
            .unwrap_or_default();
        let mut categories = Vec::new();
        for tag in art.categories() {
            let b = ui.button(
                Some(buttons),
                Layout::rel(1.0, 1.0),
                &t.game(&tag),
                Alignment::CENTER,
                StyleRef::Named("ListBoxElement"),
            );
            ui.set_auto_scale(b, true, false);
            ui.set_selected(b, tags.contains(&tag));
            categories.push((b, tag));
        }
        // 2. Attachment sliders.
        let mut sliders = Vec::new();
        for (slot, key) in SLIDER_LABELS.iter().enumerate() {
            let count = art.count(slot, look.preset);
            if count == 0 {
                continue;
            }
            let frame = item(ui, key);
            let bar = ui.scroll_bar(
                Some(frame),
                control(0.6),
                StyleRef::Named("GUISlider"),
                true,
                1.0 / (count + 1) as f32,
                1.0 / count as f32,
            );
            ui.set_scroll_value(bar, look.indices[slot].max(0) as f32 / count as f32);
            sliders.push((bar, slot, count));
        }
        // 3. Colour selectors.
        let mut colors = Vec::new();
        let wanted = [
            art.count(0, look.preset) > 0,
            art.count(1, look.preset) > 0 || art.count(2, look.preset) > 0,
            true,
        ];
        for which in (0..3).filter(|w| wanted[*w]) {
            let frame = item(ui, COLOR_LABELS[which]);
            colors.push(Self::color_selector(
                ui,
                &art,
                frame,
                which,
                look.colors[which],
            ));
        }
        ui.recompute();
        // §6.5: the randomise button goes into the job row.
        let randomize = ui.button(
            Some(m.job_row),
            Layout::rel(1.3, 1.3)
                .basis(ScaleBasis::Smallest)
                .anchor(Anchor::BottomRight)
                .rel_offset(0.01, 0.005),
            "",
            Alignment::CENTER,
            StyleRef::Named("RandomizeButton"),
        );
        m.menu = Menu {
            randomize: Some(randomize),
            labels,
            categories,
            sliders,
            colors,
            heads: None,
        };
    }

    fn color_selector(
        ui: &mut Ui,
        art: &CrewArt,
        frame: NodeId,
        which: usize,
        current: [u8; 4],
    ) -> ColorSelector {
        let drop = ui.drop_down(
            Some(frame),
            Layout::rel(0.4, 1.0).anchor(Anchor::Center),
            &[],
            None,
            StyleRef::Default,
        );
        // The default 4 elements, 1.75 × as wide (§6.6).
        ui.set_drop_down_list_size(drop, 1.75, 4);
        let (button, list) = ui.drop_down_parts(drop).unwrap_or((drop, drop));
        let swatch = ui.frame(
            Some(button),
            Layout::rel(0.7, 0.7)
                .anchor(Anchor::CenterLeft)
                .rel_offset(0.05, 0.0),
            StyleRef::None,
        );
        ui.set_focusable(swatch, false);
        ui.set_color(swatch, color_of(current));
        ui.recompute();
        let content = ui.list_content(list);
        let mut cells = Vec::new();
        let mut selected = false;
        for chunk in art.colors(which).chunks(4) {
            let row = ui.group(
                Some(content),
                Layout::rel(1.0, 1.0 / 3.0),
                true,
                Anchor::CenterLeft,
            );
            for &c in chunk {
                let cell = ui.button(
                    Some(row),
                    Layout::rel(0.25, 1.0),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("ListBoxElement"),
                );
                let sw = ui.custom(
                    Some(cell),
                    Layout::rel(0.75, 0.75)
                        .basis(ScaleBasis::Smallest)
                        .anchor(Anchor::Center),
                );
                if !selected && c == current {
                    ui.set_selected(cell, true);
                    selected = true;
                }
                cells.push((cell, sw, c));
            }
        }
        ColorSelector {
            which,
            drop,
            swatch,
            cells,
        }
    }

    /// Opens the head selection list of a category under `button` (§6.6).
    fn open_heads(&mut self, ui: &mut Ui, i: usize, tag: &str, button: NodeId) {
        self.close_heads(ui, i);
        let (Some(art), Some(m)) = (self.art.clone(), self.members.get_mut(i)) else {
            return;
        };
        let Some(look) = m.look else { return };
        let frame = ui.rect(m.appearance);
        let [hw, hh] = art.head_size;
        if frame.w <= 0 || frame.h <= 0 || hw <= 0.0 {
            return;
        }
        let height = (frame.w as f32 * self.heads_width * (hh / hw) * 0.6) as i32;
        let top = ui.rect(button).bottom() - frame.y;
        let root = ui.frame(
            Some(m.appearance),
            Layout::rel(self.heads_width, height as f32 / frame.h as f32)
                .rel_offset(0.0, top as f32 / frame.h as f32),
            StyleRef::None,
        );
        ui.set_focusable(root, false);
        ui.set_overlay(root, true);
        let glow = ui.frame(
            Some(root),
            Layout::rel(1.25, 1.25).anchor(Anchor::Center),
            StyleRef::Named("OuterGlow"),
        );
        ui.set_color(glow, Color::BLACK);
        ui.set_focusable(glow, false);
        let list = ui.list_box(Some(root), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_selectable(list, false);
        ui.recompute();
        let content = ui.list_content(list);
        let half = Color::WHITE.scale(0.5);
        let style = ui
            .resources()
            .styles
            .style("ListBoxElementSquare")
            .map(|s| (s.color, s.hover_color));
        let mut buttons = Vec::new();
        let mut row = None;
        let mut in_row = 0;
        for (preset, p) in art.looks.presets.iter().enumerate() {
            if !p.tags.iter().any(|t| t == tag) {
                continue;
            }
            let Some((texture, source)) = art.head_cell(preset) else {
                continue;
            };
            let current_row = match row {
                Some(r) if in_row < 4 => r,
                _ => {
                    let r = ui.group(
                        Some(content),
                        Layout::rel(1.0, 0.333),
                        true,
                        Anchor::CenterLeft,
                    );
                    row = Some(r);
                    in_row = 0;
                    r
                }
            };
            let b = ui.button(
                Some(current_row),
                Layout::rel(0.25, 1.0),
                "",
                Alignment::CENTER,
                StyleRef::Named("ListBoxElementSquare"),
            );
            if let Some((normal, hover)) = style {
                ui.set_button_colors(b, normal, hover, half);
            }
            ui.set_selected(b, preset == look.preset);
            let image = ui.image_sprite(
                Some(b),
                Layout::rel(1.0, 1.0),
                SpriteDef {
                    texture: Some(texture),
                    source: Some(source),
                    size: [1.0, 1.0],
                    overrides: Vec::new(),
                },
                ScaleMode::SmallestExtent,
            );
            ui.set_focusable(image, false);
            let outline = ui.custom(Some(b), Layout::rel(1.0, 1.0));
            buttons.push((b, outline, preset));
            in_row += 1;
        }
        ui.recompute();
        m.menu.heads = Some(HeadList { root, buttons });
    }

    fn close_heads(&mut self, ui: &mut Ui, i: usize) {
        if let Some(m) = self.members.get_mut(i)
            && let Some(h) = m.menu.heads.take()
        {
            ui.remove(h.root);
            m.head_preview = None;
        }
    }

    /// The appearance menu reported a head switch (§6.3, §6.5): rebuild
    /// it, and a generated name is generated anew.
    fn head_switched(&mut self, ui: &mut Ui, t: &dyn MenuTexts, i: usize) {
        self.build_menu(ui, t, i);
        let look = self.members.get(i).and_then(|m| m.look);
        let name = self.random_name(look);
        if let Some(m) = self.members.get_mut(i)
            && !m.named_by_user
        {
            m.name = name;
            ui.set_text_box_text(m.name_box, &m.name);
        }
        ui.recompute();
        self.refresh(ui);
    }

    /// Name box focus loss (§6.3).
    fn commit_name(&mut self, ui: &mut Ui, i: usize) {
        let Some(m) = self.members.get(i) else { return };
        let text = ui.text_box_text(m.name_box);
        if text.trim().is_empty() {
            let name = self.random_name(m.look);
            let m = &mut self.members[i];
            m.name = name;
            m.named_by_user = false;
        } else {
            let m = &mut self.members[i];
            m.name = sanitize_name(&text);
            m.named_by_user = true;
        }
        let m = &self.members[i];
        ui.set_text_box_text(m.name_box, &m.name);
    }

    /// Handles one event; true if it belonged to the crew page.
    pub(super) fn handle(&mut self, ui: &mut Ui, t: &dyn MenuTexts, event: &UiEvent) -> bool {
        match *event {
            UiEvent::Clicked(id) => {
                for i in 0..self.members.len() {
                    let m = &self.members[i];
                    if m.menu.randomize == Some(id) {
                        // §6.5: a new random head, attachments, colours.
                        let look = self.random_look();
                        self.members[i].look = look;
                        self.head_switched(ui, t, i);
                        return true;
                    }
                    if let Some(tag) = m
                        .menu
                        .categories
                        .iter()
                        .find(|(b, _)| *b == id)
                        .map(|(_, tag)| tag.clone())
                    {
                        self.open_heads(ui, i, &tag, id);
                        return true;
                    }
                    if let Some(preset) = m
                        .menu
                        .heads
                        .as_ref()
                        .and_then(|h| h.buttons.iter().find(|b| b.0 == id))
                        .map(|b| b.2)
                    {
                        // Keeping the list indices and colours (§6.6).
                        let m = &mut self.members[i];
                        m.head_preview = None;
                        if let Some(look) = &mut m.look {
                            look.preset = preset;
                        }
                        self.head_switched(ui, t, i);
                        return true;
                    }
                    let picked = m.menu.colors.iter().find_map(|s| {
                        s.cells
                            .iter()
                            .find(|c| c.0 == id)
                            .map(|c| (s.which, s.drop, c.2))
                    });
                    if let Some((which, drop, color)) = picked {
                        let m = &mut self.members[i];
                        m.color_preview = None;
                        if let Some(look) = &mut m.look {
                            look.colors[which] = color;
                        }
                        ui.close_drop_down(drop);
                        if let Some(s) = m.menu.colors.iter().find(|s| s.which == which) {
                            let mut first = true;
                            for &(cell, _, c) in &s.cells {
                                let on = first && c == color;
                                first &= !on;
                                ui.set_selected(cell, on);
                            }
                        }
                        self.refresh(ui);
                        return true;
                    }
                }
                false
            }
            UiEvent::Moved(id, value) => {
                let hit = self.members.iter().enumerate().find_map(|(i, m)| {
                    m.menu
                        .sliders
                        .iter()
                        .find(|s| s.0 == id)
                        .map(|&(_, slot, count)| (i, slot, count))
                });
                let Some((i, slot, count)) = hit else {
                    return false;
                };
                if let Some(look) = &mut self.members[i].look {
                    look.indices[slot] = (value * count as f32).round() as i32;
                }
                self.refresh(ui);
                true
            }
            UiEvent::Submitted(id) if self.members.iter().any(|m| m.name_box == id) => {
                ui.release_focus();
                true
            }
            UiEvent::FocusLost(id) => match self.members.iter().position(|m| m.name_box == id) {
                Some(i) => {
                    self.commit_name(ui, i);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// Per-update work (§8.1 step 2): closing the head lists, the head and
    /// colour previews, the portraits and the dropdown swatches.
    pub(super) fn update(&mut self, ui: &mut Ui) {
        for i in 0..self.members.len() {
            let m = &self.members[i];
            if let Some(h) = &m.menu.heads
                && ui.primary_held()
                && !ui.mouse_is_on(h.root)
            {
                self.close_heads(ui, i);
            }
            let m = &mut self.members[i];
            let committed = m.look.map(|l| l.preset);
            m.head_preview = m.menu.heads.as_ref().and_then(|h| {
                h.buttons
                    .iter()
                    .find(|b| ui.mouse_is_on(b.0))
                    .map(|b| b.2)
                    .filter(|p| Some(*p) != committed)
            });
            m.color_preview = m.menu.colors.iter().find_map(|s| {
                if !ui.drop_down_open(s.drop) {
                    return None;
                }
                s.cells
                    .iter()
                    .find(|c| ui.mouse_is_on(c.0))
                    .map(|c| (s.which, c.2))
            });
        }
        self.refresh(ui);
    }

    /// Brings the portraits and the dropdown swatches up to date.
    fn refresh(&mut self, ui: &mut Ui) {
        let Some(art) = self.art.clone() else { return };
        for m in &mut self.members {
            let Some(look) = m.shown_look() else { continue };
            for s in &m.menu.colors {
                ui.set_color(s.swatch, color_of(look.colors[s.which]));
            }
            if m.shown.as_ref().is_some_and(|(l, _)| *l == look) {
                continue;
            }
            m.shown = self
                .portraits
                .get(&art, &mut self.sheets, &look)
                .map(|image| (look, image));
        }
    }

    /// Draws a member's portrait into `r`.
    pub(super) fn draw_portrait(&self, member: usize, r: Rect, list: &mut UiDrawList) {
        if let Some(m) = self.members.get(member) {
            self.draw_shown(m, r, list);
        }
    }

    fn draw_shown(&self, m: &Member, r: Rect, list: &mut UiDrawList) {
        if let (Some((_, image)), Some(art)) = (&m.shown, &self.art) {
            let dst = placement(art, image.size, r.to_f32());
            list.quad(
                TextureKey::Image(Arc::clone(image)),
                dst,
                None,
                Color::WHITE.to_f32(),
            );
        }
    }

    /// Draws a custom component of the page: a portrait, a colour cell's
    /// swatch or a head button's outline.
    pub(super) fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList) {
        for m in &self.members {
            if m.portrait == id {
                self.draw_shown(m, ui.rect(id), list);
                return;
            }
            for s in &m.menu.colors {
                if let Some(&(_, _, c)) = s.cells.iter().find(|cell| cell.1 == id) {
                    let r = ui.rect(id);
                    list.rect(r.to_f32(), color_of(c).to_f32());
                    let outline = Color::rgba(c[0] / 2, c[1] / 2, c[2] / 2, 255);
                    crate::paint::outline(list, r, outline, 1);
                    return;
                }
            }
            if let Some(h) = &m.menu.heads
                && h.buttons.iter().any(|b| b.1 == id)
            {
                crate::paint::outline(list, ui.rect(id), Color::WHITE.scale(0.5), 1);
                return;
            }
        }
    }

    /// The members as the session gets them (§7.2).
    pub(super) fn choices(&self, jobs: &[JobInfo]) -> Vec<CrewChoice> {
        self.members
            .iter()
            .map(|m| CrewChoice {
                job: jobs[m.job].identifier.clone(),
                name: m.name.clone(),
                variant: m.variant as i32,
                head: self
                    .art
                    .as_ref()
                    .zip(m.look)
                    .map(|(art, look)| look.choice(art)),
            })
            .collect()
    }
}

/// A typed name as the member's name (§6.3): trimmed, line breaks → spaces,
/// at most 32 characters, control characters → `?`.
pub(crate) fn sanitize_name(text: &str) -> String {
    text.trim()
        .replace("\r\n", " ")
        .replace(['\n', '\r'], " ")
        .chars()
        .take(MAX_NAME_LEN)
        .map(|c| if c < ' ' { '?' } else { c })
        .collect()
}

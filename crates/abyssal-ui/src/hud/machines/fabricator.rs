// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The fabricator interface: category buttons, filter, sort dropdown,
//! "only available" tick box, recipe list, the selected recipe's panel,
//! the output and input holders with their overlays, the amount slider and
//! the start button. Rules: `docs/specs/fabricators.md` §8.

use std::sync::Arc;

use super::frame::normalize;
use super::widgets::{gradient, hline, named, text_setup, xna};
use super::{CATEGORY_NAMES, Ctx, FabState, FabricatorModel, MachineAction, RecipeView, text};
use crate::color::Color;
use crate::draw::{DrawCmd, UiDrawList};
use crate::hud::inventory::{HudTexts, InvKey};
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

// Matches original behaviour: fabricators.md §11.
const ROW_HEIGHT: f32 = 40.0;
const ICON_CYCLE: f32 = 0.75;
const HIGHLIGHT_PERIOD: f32 = 1.0;

/// Sort keys of the dropdown (§8.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Category,
    Alphabetical,
    SkillRequirement,
    Price,
}

/// A recipe row of the list.
#[derive(Debug, Clone)]
struct Row {
    frame: NodeId,
    icon: NodeId,
    name: NodeId,
    sold_out: NodeId,
    recipe: usize,
}

/// Built fabricator interface.
#[derive(Debug, Clone)]
pub struct FabricatorUi {
    /// Containers of the layout (tests).
    #[allow(dead_code)]
    parts: [NodeId; 4],
    list: NodeId,
    rows: Vec<Row>,
    labels: Vec<(u32, NodeId)>,
    requires_heading: NodeId,
    nothing: NodeId,
    filter: NodeId,
    clear: Option<NodeId>,
    sort: Option<NodeId>,
    available_only: Option<NodeId>,
    categories: Vec<(Option<u32>, NodeId)>,
    output_holder: NodeId,
    description_area: NodeId,
    requirements_area: NodeId,
    input_holder: Option<NodeId>,
    slider: Option<NodeId>,
    max_text: Option<NodeId>,
    start: NodeId,
    no_power: NodeId,
    panel: Vec<NodeId>,
    selected: Option<usize>,
    category: Option<u32>,
    sort_by: SortBy,
    amount: i32,
    max_amount: i32,
    texts: Texts,
    input: Option<InvKey>,
    output: Option<InvKey>,
    highlight_timer: f32,
    highlights: Vec<(InvKey, usize, Color)>,
    time: f32,
    flash_output: bool,
    viewer: Option<u16>,
    /// Which recipes nobody can make.
    locked: Vec<bool>,
    was_running: bool,
}

/// Texts the interface uses repeatedly.
#[derive(Debug, Clone, Default)]
struct Texts {
    cancel: String,
    create: String,
    required_skills: String,
    required_skills_tip: String,
    required_time: String,
    requires_recipe: String,
    level: String,
    time: TimeFormats,
}

fn rel(w: f32, h: f32) -> Layout {
    Layout::rel(w, h)
}

fn plain(ui: &mut Ui, parent: NodeId, l: Layout) -> NodeId {
    let id = ui.frame(Some(parent), l, StyleRef::None);
    ui.set_focusable(id, false);
    id
}

/// Time unit formats (`timeformathours`, `timeformatminutes`,
/// `timeformatseconds`).
#[derive(Debug, Clone, Default)]
struct TimeFormats {
    hours: String,
    minutes: String,
    seconds: String,
}

/// `SecondsToReadableTime`: whole seconds under a minute, else the hour,
/// minute and second parts that are not zero.
fn readable_time(seconds: f32, f: &TimeFormats) -> String {
    let s = seconds.max(0.0) as i64;
    let sec = |n: i64| f.seconds.replace("[seconds]", &n.to_string());
    if s < 60 {
        return sec(s);
    }
    let (h, m, rest) = (s / 3600, (s % 3600) / 60, s % 60);
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(f.hours.replace("[hours]", &h.to_string()));
    }
    if m > 0 {
        parts.push(f.minutes.replace("[minutes]", &m.to_string()));
    }
    if rest > 0 {
        parts.push(sec(rest));
    }
    parts.join(" ")
}

/// The lowest category flag (Category sort, labels).
fn lowest_category(flags: u32) -> u32 {
    if flags == 0 {
        u32::MAX
    } else {
        flags.trailing_zeros()
    }
}

/// Nobody can make this recipe: it needs an unlock the crew does not have.
fn missing(m: &FabricatorModel, recipe: usize) -> bool {
    m.recipes[recipe].requires_recipe && !m.states.get(recipe).is_some_and(|s| s.unlocked)
}

/// The tool tip of a recipe's row.
fn row_tooltip(r: &RecipeView, locked: bool, requires: &str) -> String {
    if locked {
        format!("{}\n\n‖color:gui.red‖{requires}‖end‖", r.description)
    } else {
        r.description.clone()
    }
}

impl FabricatorUi {
    /// Builds the contents (§8.1).
    #[allow(clippy::too_many_lines)]
    pub fn build(
        ui: &mut Ui,
        frame: NodeId,
        m: &FabricatorModel,
        title: &str,
        texts: &dyn HudTexts,
    ) -> Self {
        let t = |k: &str| text(texts, k);
        // Stretching layout groups are laid out once, when the whole tree
        // exists (gui-layout.md §3); sizes that need the layout are set
        // afterwards.
        let padded = ui.group(
            Some(frame),
            rel(0.95, 0.9).anchor(Anchor::Center),
            false,
            Anchor::TopCenter,
        );
        let title_id = ui.text(
            Some(padded),
            rel(1.0, 0.05),
            title,
            Alignment::CENTER,
            StyleRef::Named("GUITextBlock"),
        );
        text_setup(ui, title_id, "SubHeadingFont", false, false, true);
        let inner = ui.group(Some(padded), rel(1.0, 0.95), true, Anchor::TopLeft);
        ui.set_group(inner, 0, 0.01, true);

        // Category column (§8.2): more than two categories.
        let mut used: u32 = 0;
        for r in m.recipes.iter() {
            used |= r.categories;
        }
        let cats: Vec<u32> = (0..CATEGORY_NAMES.len() as u32)
            .filter(|&i| used & (1 << i) != 0)
            .collect();
        let mut categories = Vec::new();
        let mut category_col = None;
        if m.show_categories && cats.len() > 2 {
            let col = ui.group(Some(inner), rel(0.05, 1.0), false, Anchor::TopCenter);
            ui.set_group(col, 0, 0.01, false);
            category_col = Some(col);
            let size = 1;
            let all = ui.button(
                Some(col),
                Layout::abs(size, size),
                "",
                Alignment::CENTER,
                StyleRef::Named("CategoryButton.All"),
            );
            ui.set_tooltip(all, Some(t("MapEntityCategory.All")));
            categories.push((None, all));
            for &c in &cats {
                let name = CATEGORY_NAMES[c as usize];
                let style = format!("CategoryButton.{name}");
                let b = ui.button(
                    Some(col),
                    Layout::abs(size, size),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named(&style),
                );
                ui.set_tooltip(b, Some(t(&format!("MapEntityCategory.{name}"))));
                categories.push((Some(c), b));
            }
        }
        let main = ui.group(Some(inner), rel(1.0, 1.0), false, Anchor::TopCenter);
        ui.set_group(main, 0, 0.02, true);
        let top = ui.frame(Some(main), rel(1.0, 0.8), StyleRef::Named("InnerFrameDark"));
        let list_half = ui.group(Some(top), rel(0.5, 1.0), false, Anchor::Center);
        let list_pad = ui.group(Some(list_half), rel(0.9, 0.95), false, Anchor::TopLeft);
        ui.set_group(list_pad, 0, 0.0, true);
        // Filter row.
        let filter_row = ui.group(Some(list_pad), rel(1.0, 0.15), true, Anchor::TopLeft);
        ui.set_group(filter_row, 0, 0.03, true);
        let fl = ui.text(
            Some(filter_row),
            rel(0.4, 1.0),
            &t("serverlog.filter"),
            Alignment::CENTER_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        text_setup(ui, fl, "SubHeadingFont", false, true, false);
        let filter = ui.text_box(
            Some(filter_row),
            rel(0.8, 1.0),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        let clear = ui.text_box_parts(filter).and_then(|(_, c)| c);
        // The rows are as high as the text box (its style height).
        let fh = ui.style_height("GUITextBox").unwrap_or(30);
        ui.set_limits(filter_row, [0, fh], [i32::MAX, fh]);
        let mut sort = None;
        if m.show_sort {
            let row = ui.group(Some(list_pad), rel(1.0, 0.15), true, Anchor::TopLeft);
            ui.set_group(row, 0, 0.03, true);
            let l = ui.text(
                Some(row),
                rel(0.4, 1.0),
                &t("campaignstore.sortby"),
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            text_setup(ui, l, "SubHeadingFont", false, true, false);
            let entries: Vec<String> = ["Category", "Alphabetical", "SkillRequirement", "Price"]
                .iter()
                .map(|k| t(&format!("fabricator.sortby.{k}")))
                .collect();
            sort = Some(ui.drop_down(
                Some(row),
                rel(0.8, 1.0),
                &entries,
                Some(0),
                StyleRef::Default,
            ));
            ui.set_limits(row, [0, fh], [i32::MAX, fh]);
        }
        let mut available_only = None;
        if m.show_available_only {
            let row = ui.group(Some(list_pad), rel(1.0, 0.15), true, Anchor::TopLeft);
            ui.set_group(row, 0, 0.03, true);
            let l = ui.text(
                Some(row),
                rel(0.4, 1.0),
                &t("fabricator.onlyshowavailable"),
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            text_setup(ui, l, "SubHeadingFont", false, true, false);
            let tb = ui.tick_box(
                Some(row),
                rel(1.0, 1.0).basis(ScaleBasis::BothHeight),
                "",
                StyleRef::Default,
            );
            ui.set_tooltip(tb, Some(t("fabricator.onlyshowavailable.tooltip")));
            ui.set_limits(row, [0, fh], [i32::MAX, fh]);
            available_only = Some(tb);
        }
        let list = ui.list_box(Some(list_pad), rel(1.0, 0.8), StyleRef::None);
        ui.set_list_select_sound(list, true);
        hline_vertical(ui, top);
        let out_half = ui.group(
            Some(top),
            rel(0.5, 1.0).anchor(Anchor::TopRight),
            false,
            Anchor::Center,
        );
        let out_pad = ui.group(Some(out_half), rel(0.95, 0.95), false, Anchor::TopLeft);
        ui.set_group(out_pad, 0, 0.0, true);
        let out_top = ui.group(Some(out_pad), rel(1.0, 0.5), true, Anchor::TopLeft);
        let out_slot = ui.frame(
            Some(out_top),
            rel(0.4, 0.4).basis(ScaleBasis::BothWidth),
            StyleRef::None,
        );
        ui.set_focusable(out_slot, false);
        let output_holder = ui.custom(Some(out_slot), rel(1.0, 1.0));
        let description_area = plain(ui, out_top, rel(0.6, 1.0));
        let requirements_area = plain(ui, out_pad, rel(1.0, 0.5));
        // The output row is at most as high as the output slot (0.4 of
        // the output padding's width), estimated from the frame width.
        let padded_w = (ui.rect(frame).w as f32 * 0.95) as i32 as f32;
        let main_w = if category_col.is_some() {
            padded_w / 1.06
        } else {
            padded_w
        };
        let slot_h = (main_w * 0.5 * 0.95 * 0.4) as i32;
        ui.set_limits(out_top, [0, 0], [i32::MAX, slot_h.max(1)]);

        // Bottom: input holder and buttons.
        let bottom = plain(
            ui,
            main,
            rel(1.0, if m.input_capacity > 0 { 0.2 } else { 0.1 }),
        );
        let (input_holder, slider, max_text, start);
        if m.input_capacity > 0 {
            let sep = ui.group(
                Some(bottom),
                rel(0.95, 0.15).anchor(Anchor::TopCenter),
                true,
                Anchor::CenterLeft,
            );
            ui.set_group(sep, 0, 0.03, true);
            let label = texts
                .text("fabricator.input")
                .unwrap_or_else(|| t("uilabel.input"));
            let l = ui.text(
                Some(sep),
                rel(0.0, 1.0),
                &label,
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            super::widgets::fit_width(ui, l, "Font", &label);
            hline(ui, sep, 1.0);
            let row = ui.group(
                Some(bottom),
                rel(0.95, 1.0).anchor(Anchor::BottomCenter),
                true,
                Anchor::BottomLeft,
            );
            input_holder = Some(ui.custom(Some(row), rel(0.7, 1.0)));
            let col = ui.group(Some(row), rel(0.3, 0.9), false, Anchor::TopLeft);
            ui.set_group(col, 0, 0.05, true);
            let amount_row = ui.group(Some(col), rel(1.0, 0.4), true, Anchor::CenterLeft);
            ui.set_group(amount_row, 0, 0.0, true);
            ui.text(
                Some(amount_row),
                rel(0.15, 1.0),
                "1",
                Alignment::CENTER,
                StyleRef::Named("GUITextBlock"),
            );
            let s = ui.scroll_bar(
                Some(amount_row),
                rel(0.7, 1.0),
                StyleRef::Named("GUISlider"),
                true,
                0.1,
                0.0,
            );
            ui.set_enabled(s, false);
            slider = Some(s);
            let mt = ui.text(
                Some(amount_row),
                rel(0.15, 1.0),
                "1",
                Alignment::CENTER,
                StyleRef::Named("GUITextBlock"),
            );
            max_text = Some(mt);
            start = ui.button(
                Some(col),
                rel(1.0, 0.6),
                &m.create_text,
                Alignment::CENTER,
                StyleRef::Named("DeviceButton"),
            );
            plain(ui, col, rel(1.0, 0.01));
        } else {
            input_holder = None;
            slider = None;
            max_text = None;
            start = ui.button(
                Some(bottom),
                rel(0.3, 1.0).anchor(Anchor::CenterRight),
                &m.create_text,
                Alignment::CENTER,
                StyleRef::Named("DeviceButtonFixedSize"),
            );
        }
        ui.set_enabled(start, false);
        let no_power = ui.text(
            Some(start),
            rel(1.0, 1.0),
            &t("FabricatorNoPower"),
            Alignment::CENTER,
            StyleRef::Named("OuterGlow"),
        );
        ui.set_text_options(no_power, None, true, None);
        ui.set_text_color(no_power, xna("Orange"));
        ui.set_color(no_power, Color::BLACK);
        ui.set_ignore_layout(no_power, true);
        ui.set_visible(no_power, false);
        ui.set_focusable(no_power, false);

        // Recipe rows in table order (§8.3).
        let content = ui.list_content(list);
        ui.recompute();
        // Category buttons: square of min(column width, height ÷ count),
        // then the style sprite's aspect ratio.
        if let Some(col) = category_col {
            let cr = ui.rect(col);
            let n = categories.len().max(1) as i32;
            let size = cr.w.min(cr.h / n).max(1);
            for &(c, b) in &categories {
                let style = match c {
                    Some(c) => format!("CategoryButton.{}", CATEGORY_NAMES[c as usize]),
                    None => "CategoryButton.All".to_owned(),
                };
                let h = ui
                    .resources()
                    .styles
                    .style(&style)
                    .and_then(|s| s.sprites_for(crate::style::State::None).next())
                    .and_then(|sp| sp.sprite.source)
                    .filter(|src| src[2] > 0)
                    .map_or(size, |src| {
                        (size as f32 * src[3] as f32 / src[2] as f32) as i32
                    });
                ui.set_abs_size(b, [size, h]);
            }
            ui.relayout_group(col);
            ui.recompute();
        }
        let row_w = ui.rect(content).w.max(1);
        let row_h = (ROW_HEIGHT * ui.scale().y_scale) as i32;
        let gold = xna("Gold");
        let mut rows = Vec::new();
        for (k, r) in m.recipes.iter().enumerate() {
            let f = ui.frame(Some(content), Layout::abs(row_w, row_h), StyleRef::None);
            ui.set_fixed_size(f, true);
            ui.set_state_colors(
                f,
                [
                    Color::TRANSPARENT,
                    gold.mul_alpha(0.2),
                    gold.mul_alpha(0.5),
                    gold.mul_alpha(0.5),
                    Color::TRANSPARENT,
                ],
            );
            let requires = t("fabricatorrequiresrecipe");
            ui.set_rich_tooltip(f, Some(row_tooltip(r, missing(m, k), &requires)));
            let g = ui.group(Some(f), rel(1.0, 1.0), true, Anchor::CenterLeft);
            ui.set_group(g, 0, 0.02, false);
            let icon = ui.custom(Some(g), Layout::abs(row_h, row_h));
            let name = ui.text(
                Some(g),
                rel(0.85, 1.0),
                &r.label,
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            text_setup(ui, name, "SmallFont", false, false, true);
            ui.set_focusable(name, false);
            let sold_out = ui.text(
                Some(f),
                rel(0.85, 1.0).anchor(Anchor::BottomRight),
                &m.limit_text,
                Alignment::BOTTOM_RIGHT,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(sold_out, Some("SmallFont"), false, None);
            ui.set_visible(sold_out, false);
            ui.set_focusable(sold_out, false);
            rows.push(Row {
                frame: f,
                icon,
                name,
                sold_out,
                recipe: k,
            });
        }
        let bright = named(ui, "TextColorBright", Color::WHITE);
        let mut labels = Vec::new();
        for &c in &cats {
            let l = ui.text(
                Some(content),
                Layout::abs(row_w, (row_h as f32 * 0.8) as i32),
                &t(&format!("MapEntityCategory.{}", CATEGORY_NAMES[c as usize])),
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_fixed_size(l, true);
            ui.set_text_color(l, bright);
            ui.set_visible(l, false);
            labels.push((c, l));
        }
        let requires_heading = ui.text(
            Some(content),
            Layout::abs(row_w, row_h),
            &t("fabricatorrequiresrecipe"),
            Alignment::CENTER_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        text_setup(ui, requires_heading, "SubHeadingFont", false, true, false);
        ui.set_text_color(requires_heading, named(ui, "Red", xna("Red")));
        ui.set_fixed_size(requires_heading, true);
        ui.set_visible(requires_heading, false);
        let nothing = ui.text(
            Some(list),
            rel(1.0, 0.8).anchor(Anchor::Center),
            &t("noitemsheader"),
            Alignment::CENTER,
            StyleRef::Named("GUITextBlock"),
        );
        ui.set_text_color(
            nothing,
            named(ui, "TextColorDim", Color::rgba(153, 153, 153, 153)),
        );
        ui.set_visible(nothing, false);
        ui.set_focusable(nothing, false);
        ui.recompute();
        normalize(ui, &[fl]);
        let mut f = Self {
            parts: [padded, inner, main, top],
            list,
            rows,
            labels,
            requires_heading,
            nothing,
            filter,
            clear,
            sort,
            available_only,
            categories,
            output_holder,
            description_area,
            requirements_area,
            input_holder,
            slider,
            max_text,
            start,
            no_power,
            panel: Vec::new(),
            selected: None,
            category: None,
            sort_by: SortBy::Category,
            amount: 1,
            max_amount: 1,
            texts: Texts {
                cancel: t("FabricatorCancel"),
                create: m.create_text.clone(),
                required_skills: t("FabricatorRequiredSkills"),
                required_skills_tip: t("fabricatorrequiredskills.tooltip"),
                required_time: t("FabricatorRequiredTime"),
                requires_recipe: t("fabricatorrequiresrecipe"),
                level: t("lvl").to_lowercase(),
                time: TimeFormats {
                    hours: texts
                        .text("timeformathours")
                        .unwrap_or_else(|| "[hours] h".to_owned()),
                    minutes: texts
                        .text("timeformatminutes")
                        .unwrap_or_else(|| "[minutes] m".to_owned()),
                    seconds: texts
                        .text("timeformatseconds")
                        .unwrap_or_else(|| "[seconds] s".to_owned()),
                },
            },
            input: m.input,
            output: m.output,
            highlight_timer: 0.0,
            highlights: Vec::new(),
            time: 0.0,
            flash_output: false,
            viewer: m.viewer,
            locked: (0..m.recipes.len()).map(|k| missing(m, k)).collect(),
            was_running: false,
        };
        f.sort(ui, m);
        f.filter(ui, m);
        // A running recipe (save resume, another user) is selected.
        if let Some(h) = m.running
            && let Some(k) = m.recipes.iter().position(|r| r.hash == h)
        {
            f.select(ui, m, k);
        }
        f
    }

    /// Named components for layout tests.
    #[cfg(test)]
    pub fn named(&self) -> Vec<(&'static str, NodeId)> {
        let mut v = vec![
            ("padded", self.parts[0]),
            ("inner", self.parts[1]),
            ("main", self.parts[2]),
            ("top", self.parts[3]),
            ("list", self.list),
            ("output_holder", self.output_holder),
            ("start", self.start),
        ];
        v.extend(self.input_holder.map(|i| ("input_holder", i)));
        v.extend(self.categories.first().map(|c| ("category_all", c.1)));
        v
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        let mut v = vec![self.list, self.filter, self.start];
        v.extend(self.sort);
        v.extend(self.available_only);
        v.extend(self.slider);
        v.extend(self.clear);
        v.extend(self.categories.iter().map(|c| c.1));
        v
    }

    /// The input and output holders.
    pub fn embedded(&self, ui: &Ui) -> Vec<(InvKey, Rect)> {
        let mut out = Vec::new();
        if let (Some(inv), Some(h)) = (self.input, self.input_holder) {
            out.push((inv, ui.rect(h)));
        }
        if let Some(inv) = self.output {
            out.push((inv, ui.rect(self.output_holder)));
        }
        out
    }

    fn recipe_of(&self, ui: &Ui, node: NodeId) -> Option<usize> {
        let _ = ui;
        self.rows.iter().find(|r| r.frame == node).map(|r| r.recipe)
    }

    /// Sort (§8.4): recipes after non-recipes are ordered by the key; then
    /// category labels and the "requires recipe" heading are placed.
    fn sort(&mut self, ui: &mut Ui, m: &FabricatorModel) {
        let recipes = &m.recipes;
        let mut rows = self.rows.clone();
        let key = self.sort_by;
        // The runtime's list sort is unstable; a stable sort reproduces one
        // valid result (§8.4, UNVERIFIED tie order §15).
        rows.sort_by(|a, b| {
            let (ra, rb) = (&recipes[a.recipe], &recipes[b.recipe]);
            missing(m, a.recipe)
                .cmp(&missing(m, b.recipe))
                .then_with(|| match key {
                    SortBy::Category => lowest_category(ra.categories)
                        .cmp(&lowest_category(rb.categories))
                        .then_with(|| ra.name.cmp(&rb.name)),
                    SortBy::Alphabetical => ra.name.cmp(&rb.name),
                    SortBy::SkillRequirement => ra
                        .skill_sum
                        .total_cmp(&rb.skill_sum)
                        .then_with(|| ra.name.cmp(&rb.name)),
                    SortBy::Price => rb.price.cmp(&ra.price).then_with(|| ra.name.cmp(&rb.name)),
                })
        });
        let mut order: Vec<NodeId> = Vec::new();
        let mut placed_heading = false;
        for r in &rows {
            let rv = &recipes[r.recipe];
            if missing(m, r.recipe) && !placed_heading {
                order.push(self.requires_heading);
                placed_heading = true;
            }
            if key == SortBy::Category {
                let c = lowest_category(rv.categories);
                if let Some(&(_, l)) = self.labels.iter().find(|(lc, _)| *lc == c)
                    && !order.contains(&l)
                {
                    order.push(l);
                }
            }
            order.push(r.frame);
        }
        ui.set_visible(self.requires_heading, placed_heading);
        if !placed_heading {
            order.push(self.requires_heading);
        }
        for &(_, l) in &self.labels {
            if !order.contains(&l) {
                order.push(l);
                ui.set_visible(l, false);
            }
        }
        let content = ui.list_content(self.list);
        ui.set_children_order(content, order);
        self.rows = rows;
    }

    /// Filter (§8.4) and hide empty labels.
    fn filter(&mut self, ui: &mut Ui, m: &FabricatorModel) {
        let text = ui.text_box_text(self.filter).to_lowercase();
        let only = self.available_only.is_some_and(|t| ui.ticked(t));
        let mut any = false;
        for r in &self.rows {
            let rv = &m.recipes[r.recipe];
            let state = m.states.get(r.recipe).copied().unwrap_or_default();
            let hidden = (rv.hide_for_non_traitors && !m.traitor)
                || (rv.hide_if_no_recipe && missing(m, r.recipe));
            let visible = !hidden
                && (text.trim().is_empty() || rv.name.to_lowercase().contains(text.trim()))
                && self.category.is_none_or(|c| rv.categories & (1 << c) != 0)
                && (!only || state.can);
            ui.set_visible(r.frame, visible);
            any |= visible;
        }
        // Category buttons show the current category.
        for &(c, b) in &self.categories {
            ui.set_selected(b, c == self.category);
        }
        // Hide empty labels: a label is shown iff a visible recipe follows it
        // before the next label.
        let content = ui.list_content(self.list);
        let children = ui.children(content);
        let mut next_visible = false;
        for &c in children.iter().rev() {
            let is_row = self.rows.iter().any(|r| r.frame == c);
            if is_row {
                next_visible |= ui.is_visible(c);
                continue;
            }
            let is_label = self.labels.iter().any(|(_, l)| *l == c);
            let show = next_visible && (!is_label || self.sort_by == SortBy::Category);
            if is_label || c == self.requires_heading {
                if c == self.requires_heading {
                    let any_locked = self
                        .rows
                        .iter()
                        .any(|r| missing(m, r.recipe) && ui.is_visible(r.frame));
                    ui.set_visible(c, any_locked);
                } else {
                    ui.set_visible(c, show);
                }
            }
            next_visible = false;
        }
        ui.set_visible(self.nothing, !any);
    }

    /// The selected recipe's target item identifier
    /// (`SelectedItemIdentifier`, `tutorial-runtime.md` §3.3).
    pub(crate) fn selected_target(&self, m: &FabricatorModel) -> Option<String> {
        m.recipes.get(self.selected?).map(|r| r.target.clone())
    }

    /// Selects a recipe and rebuilds its panel (§8.6).
    fn select(&mut self, ui: &mut Ui, m: &FabricatorModel, k: usize) {
        self.selected = Some(k);
        let Some(r) = m.recipes.get(k) else { return };
        if let Some(row) = self.rows.iter().find(|row| row.recipe == k) {
            ui.set_list_selection(self.list, &[row.frame]);
        }
        for id in self.panel.drain(..) {
            ui.remove(id);
        }
        // Amount slider.
        self.max_amount = r.max_amount.max(1);
        if let (Some(s), Some(mt)) = (self.slider, self.max_text) {
            ui.set_text(mt, &self.max_amount.to_string());
            ui.set_enabled(s, self.max_amount > 1);
            ui.set_enabled(mt, self.max_amount > 1);
            ui.set_scroll_step(s, 1.0 / (self.max_amount - 1).max(1) as f32);
            self.amount = self.amount.clamp(1, self.max_amount);
            ui.set_scroll_value(
                s,
                (self.amount - 1) as f32 / (self.max_amount - 1).max(1) as f32,
            );
        }
        // Description area: name in aqua + description.
        let g = ui.group(
            Some(self.description_area),
            rel(1.0, 0.9).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(g, 0, 0.03, false);
        let name = ui.text(
            Some(g),
            rel(1.0, 0.0),
            &r.label,
            Alignment::TOP_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        text_setup(ui, name, "SubHeadingFont", false, true, false);
        ui.set_text_color(name, xna("Aqua"));
        ui.fit_text_height(name);
        let desc = ui.text(
            Some(g),
            rel(1.0, 0.0),
            &r.description,
            Alignment::TOP_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        ui.set_text_options(desc, Some("SmallFont"), true, None);
        ui.fit_text_height(desc);
        self.panel.push(g);
        // Requirements area: skills and time.
        let rg = ui.group(
            Some(self.requirements_area),
            rel(1.0, 0.9).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(rg, 0, 0.03, false);
        let state = m.states.get(k).copied().unwrap_or_default();
        let red = named(ui, "Red", xna("Red"));
        let green = named(ui, "Green", xna("Green"));
        if !r.skills.is_empty() {
            let below = state.degree < 0.5;
            let h = ui.text(
                Some(rg),
                rel(1.0, 0.0),
                &self.texts.required_skills,
                Alignment::TOP_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            text_setup(ui, h, "SubHeadingFont", false, false, false);
            ui.set_text_color(h, if below { red } else { green });
            ui.set_tooltip(h, Some(self.texts.required_skills_tip.clone()));
            ui.fit_text_height(h);
            for (skill, level) in &r.skills {
                let lvl = &self.texts.level;
                let l = ui.text(
                    Some(rg),
                    rel(1.0, 0.0),
                    &format!("{skill} {lvl} {level}"),
                    Alignment::TOP_LEFT,
                    StyleRef::Named("GUITextBlock"),
                );
                ui.set_text_options(l, Some("SmallFont"), false, None);
                ui.fit_text_height(l);
            }
        }
        if r.base_time as i32 > 0 {
            let d = if state.degree > 0.5 {
                1.0
            } else {
                state.degree
            };
            let color = gradient(&[red, named(ui, "Yellow", xna("Yellow")), green], d);
            let h = ui.text(
                Some(rg),
                rel(1.0, 0.0),
                &self.texts.required_time,
                Alignment::TOP_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            text_setup(ui, h, "SubHeadingFont", false, false, false);
            ui.set_text_color(h, color);
            ui.fit_text_height(h);
            let time = ui.text(
                Some(rg),
                rel(1.0, 0.0),
                &readable_time(state.time, &self.texts.time),
                Alignment::TOP_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(time, Some("SmallFont"), false, None);
            ui.fit_text_height(time);
            self.panel.push(time);
        }
        if missing(m, k) {
            let l = ui.text(
                Some(rg),
                rel(1.0, 0.0),
                &self.texts.requires_recipe,
                Alignment::TOP_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_color(l, red);
            ui.fit_text_height(l);
        }
        self.panel.insert(0, rg);
        // Keep the time text last for live updates.
        self.panel.rotate_left(0);
    }

    fn button_text(&self, m: &FabricatorModel) -> String {
        let running = m.state != FabState::Stopped;
        let base = if running {
            &self.texts.cancel
        } else {
            &self.texts.create
        };
        if self.slider.is_some() && self.max_amount > 1 {
            let n = if running {
                m.amount_remaining
            } else {
                self.amount
            };
            format!("{base} ({n})")
        } else {
            base.clone()
        }
    }

    /// One frame (§8.7, §8.8).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        m: &FabricatorModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        self.time += ctx.input.dt;
        let mut refilter = false;
        let mut resort = false;
        for ev in events {
            match *ev {
                UiEvent::SelectionChanged(id) if id == self.list => {
                    if let Some(&sel) = ui.list_selection(id).first()
                        && let Some(k) = self.recipe_of(ui, sel)
                    {
                        self.select(ui, m, k);
                    }
                }
                UiEvent::TextChanged(id) if id == self.filter => refilter = true,
                UiEvent::Toggled(id, _) if Some(id) == self.available_only => refilter = true,
                UiEvent::Chosen(id, k) if Some(id) == self.sort => {
                    self.sort_by = match k {
                        1 => SortBy::Alphabetical,
                        2 => SortBy::SkillRequirement,
                        3 => SortBy::Price,
                        _ => SortBy::Category,
                    };
                    resort = true;
                }
                UiEvent::Clicked(id) if Some(id) == self.clear => {
                    ui.set_text_box_text(self.filter, "");
                    refilter = true;
                }
                UiEvent::Clicked(id) => {
                    if let Some(&(c, _)) = self.categories.iter().find(|(_, b)| *b == id) {
                        if c.is_none() || self.category == c {
                            self.category = None;
                        } else {
                            self.category = c;
                            ui.set_text_box_text(self.filter, "");
                        }
                        refilter = true;
                    } else if id == self.start {
                        self.on_start(ui, m, ctx);
                    }
                }
                UiEvent::Moved(id, v) if Some(id) == self.slider => {
                    let range = (self.max_amount - 1).max(0) as f32;
                    self.amount = (1.0 + v * range).round() as i32;
                }
                _ => {}
            }
        }
        // A talent brought a recipe, or another viewer has one.
        let locked: Vec<bool> = (0..m.recipes.len()).map(|k| missing(m, k)).collect();
        if locked != self.locked {
            for r in &self.rows {
                let tip = row_tooltip(
                    &m.recipes[r.recipe],
                    locked[r.recipe],
                    &self.texts.requires_recipe,
                );
                ui.set_rich_tooltip(r.frame, Some(tip));
            }
            self.locked = locked;
            resort = true;
            if let Some(k) = self.selected {
                self.select(ui, m, k);
            }
        }
        if self.viewer != m.viewer {
            self.viewer = m.viewer;
            if let Some(k) = self.selected {
                self.select(ui, m, k);
            }
        }
        if resort {
            self.sort(ui, m);
            refilter = true;
        }
        // Keep the list current with the viewer's states (the tick box).
        if refilter || self.available_only.is_some_and(|t| ui.ticked(t)) {
            self.filter(ui, m);
        }
        let running = m.state != FabState::Stopped;
        // Finished things ask to be taken while the machine stands still.
        self.flash_output = !running && m.output_has_items;
        if running != self.was_running {
            self.was_running = running;
            if let Some(s) = self.slider {
                ui.set_enabled(s, !running && self.max_amount > 1);
            }
            ui.set_enabled(self.list, !running);
            if running
                && let Some(h) = m.running
                && let Some(k) = m.recipes.iter().position(|r| r.hash == h)
                && self.selected != Some(k)
            {
                self.select(ui, m, k);
            }
        }
        // §8.8: start button, warning, rows.
        ui.set_enabled(self.start, false);
        ui.set_visible(self.no_power, m.state == FabState::Paused);
        let list_rect = ui.rect(ui.list_content(self.list));
        let normal = named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        let orange = named(ui, "Orange", xna("Orange"));
        let red = named(ui, "Red", xna("Red"));
        for r in &self.rows {
            let rr = ui.rect(r.frame);
            let selected = self.selected == Some(r.recipe);
            let visible_part = rr.y < list_rect.bottom() && rr.bottom() > list_rect.y;
            if !selected && !visible_part {
                continue;
            }
            let state = m.states.get(r.recipe).copied().unwrap_or_default();
            if selected {
                ui.set_enabled(self.start, running || state.can);
            }
            let base = if missing(m, r.recipe) {
                red
            } else if state.degree >= 0.5 {
                normal
            } else {
                orange
            };
            let alpha = if state.can { 1.0 } else { 0.5 };
            ui.set_text_color(r.name, base.mul_alpha(alpha));
            ui.set_visible(r.sold_out, !state.can && state.sold_out);
        }
        if running {
            ui.set_enabled(self.start, true);
        }
        ui.set_text(self.start, &self.button_text(m));
        // The selected recipe's time shows the remaining time while running.
        if running && let Some(&last) = self.panel.last() {
            ui.set_text(last, &readable_time(m.remaining, &self.texts.time));
        }
        // Highlights (§8.5 step 2–3, §8.8).
        self.highlight_timer -= ctx.input.dt;
        if self.highlight_timer <= 0.0 {
            self.highlight_timer = HIGHLIGHT_PERIOD;
            if self.flash_output
                && let Some(out) = self.output
            {
                self.highlights
                    .push((out, 0, named(ui, "Green", xna("Green"))));
            }
        }
    }

    fn on_start(&mut self, ui: &mut Ui, m: &FabricatorModel, ctx: &mut Ctx<'_>) {
        let Some(k) = self.selected else { return };
        let Some(r) = m.recipes.get(k) else { return };
        if m.state != FabState::Stopped {
            ctx.actions.push(MachineAction::CancelFabrication(ctx.item));
            return;
        }
        if !m.output_fits.get(k).copied().unwrap_or(true) {
            // The output cannot take it: flash the output slot red.
            if let Some(out) = self.output {
                self.highlights.push((out, 0, named(ui, "Red", xna("Red"))));
            }
            return;
        }
        ctx.actions.push(MachineAction::StartFabrication {
            item: ctx.item,
            recipe: r.hash,
            amount: self.amount,
        });
    }

    /// Slot highlights requested since the last call.
    pub fn take_highlights(&mut self) -> Vec<(InvKey, usize, Color)> {
        std::mem::take(&mut self.highlights)
    }

    /// The overlays over the holders (§8.5, §8.6).
    pub fn draw_overlay(
        &mut self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        m: &FabricatorModel,
        slots: &dyn Fn(InvKey) -> Vec<Rect>,
        _time: f64,
    ) {
        // Recipe row icons.
        for r in &self.rows {
            if !ui.in_update_list(r.icon) {
                continue;
            }
            let rv = &m.recipes[r.recipe];
            let state = m.states.get(r.recipe).copied().unwrap_or_default();
            let a = if state.can { 1.0 } else { 0.5 };
            let rect = ui.rect(r.icon);
            let content = ui.rect(ui.list_content(self.list));
            list.clip(Some(content.to_f32()));
            draw_icon(
                list,
                rv.icon.as_ref(),
                rect,
                rv.icon_color.mul_alpha(a),
                1.0,
            );
            list.clip(None);
        }
        let target = m
            .running
            .and_then(|h| m.recipes.iter().position(|r| r.hash == h))
            .or(self.selected);
        let Some(k) = target else { return };
        let Some(r) = m.recipes.get(k) else { return };
        // Output: progress fill and the target ghost.
        if let Some(out) = self.output
            && let Some(&slot) = slots(out).first()
        {
            if m.state != FabState::Stopped {
                let h = slot.h as f32 * m.progress.clamp(0.0, 1.0);
                list.rect(
                    [slot.x as f32, slot.bottom() as f32 - h, slot.w as f32, h],
                    named(ui, "Green", xna("Green")).mul_alpha(0.5).to_f32(),
                );
            }
            if !m.output_has_items {
                let c = r.icon_color.lerp(Color::TRANSPARENT, 0.5);
                draw_icon(list, r.icon.as_ref(), slot, c, 0.9);
            }
        }
        // Input: ghost icons of the missing requirements.
        let Some(inv) = self.input else { return };
        let rects = slots(inv);
        let mut missing: Vec<(usize, u32)> = r
            .requirements
            .iter()
            .enumerate()
            .map(|(i, q)| (i, q.amount))
            .collect();
        for (k2, item) in m.input_items.iter().enumerate() {
            let Some(id) = item else { continue };
            let tags = m.input_tags.get(k2).cloned().unwrap_or_default();
            let mut count = m.input_counts.get(k2).copied().unwrap_or(1);
            // Each item of the stack lowers the first requirement it matches.
            while count > 0 {
                let Some(entry) = missing.iter_mut().find(|(i, n)| {
                    *n > 0 && {
                        let q = &r.requirements[*i];
                        match (&q.identifier, &q.tag) {
                            (Some(x), _) => x.eq_ignore_ascii_case(id),
                            (None, Some(t)) => tags.iter().any(|g| g.eq_ignore_ascii_case(t)),
                            _ => false,
                        }
                    }
                }) else {
                    break;
                };
                entry.1 -= 1;
                count -= 1;
            }
        }
        missing.retain(|(_, n)| *n > 0);
        let mut free =
            (0..rects.len()).filter(|&s| m.input_items.get(s).is_none_or(Option::is_none));
        let font = ui.font("SmallFont");
        let line_h = font
            .as_ref()
            .and_then(|f| ui.text_renderer().measure(f, "x9").ok())
            .map_or(12.0, |(_, h)| h);
        for (i, n) in missing {
            let Some(s) = free.next() else { break };
            let slot = rects[s];
            let q = &r.requirements[i];
            let t = self.time;
            let (cand, alpha) = if let Some(d) = q.default_index {
                (q.candidates.get(d), 1.0)
            } else if q.candidates.len() > 1 {
                let idx = (t * ICON_CYCLE) as usize % q.candidates.len();
                let a = ((t * ICON_CYCLE * std::f32::consts::PI).sin().abs() * 2.0).min(1.0);
                (q.candidates.get(idx), a)
            } else {
                (q.candidates.first(), 1.0)
            };
            if let Some((_, _, icon, color)) = cand {
                draw_icon(list, icon.as_ref(), slot, color.mul_alpha(0.3 * alpha), 0.9);
            }
            if n > 1
                && let Some(f) = &font
            {
                let txt = format!("x{n}");
                let pos = [
                    slot.right() as f32 - 4.0,
                    slot.bottom() as f32 - 2.0 - line_h,
                ];
                for (o, c) in [(1.0, Color::BLACK), (0.0, Color::WHITE)] {
                    list.cmds.push(DrawCmd::Text {
                        font: Arc::clone(f),
                        text: txt.clone(),
                        origin: [pos[0] + o, pos[1] + o],
                        color: c.to_f32(),
                        scale: 1.0,
                        align: abyssal_font::LineAlign::Right,
                        colors: None,
                    });
                }
            }
            let bar = if q.use_condition && q.min_condition < 1.0 {
                Some(q.min_condition)
            } else if q.max_condition < 1.0 {
                Some(q.max_condition)
            } else {
                None
            };
            if let Some(fill) = bar {
                let g = ui.scale().scale;
                let inset = 4.0 * g;
                let h = 10.0 * g;
                let x = slot.x as f32 + inset;
                let w = slot.w as f32 - 2.0 * inset;
                let y = slot.bottom() as f32 - inset - h;
                list.rect([x, y, w, h], Color::BLACK.mul_alpha(0.8).to_f32());
                list.rect(
                    [x, y, w * fill.clamp(0.0, 1.0), h],
                    named(ui, "Green", xna("Green")).mul_alpha(0.8).to_f32(),
                );
            }
        }
    }
}

/// A vertical separator line in the top frame.
fn hline_vertical(ui: &mut Ui, parent: NodeId) -> NodeId {
    let id = ui.frame(
        Some(parent),
        Layout::rel(0.01, 0.9).anchor(Anchor::Center),
        StyleRef::Named("VerticalLine"),
    );
    ui.set_focusable(id, false);
    id
}

/// Draws an icon centred in `r`, scaled to fit × `fill`.
fn draw_icon(
    list: &mut UiDrawList,
    icon: Option<&crate::hud::inventory::Icon>,
    r: Rect,
    color: Color,
    fill: f32,
) {
    let Some(i) = icon else { return };
    let (w, h) = (i.source[2], i.source[3]);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let s = (r.w as f32 / w).min(r.h as f32 / h) * fill;
    let c = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
    list.quad(
        crate::draw::TextureKey::File(Arc::clone(&i.texture)),
        [c[0] - w * s / 2.0, c[1] - h * s / 2.0, w * s, h * s],
        Some(i.source),
        color.with_own_alpha().to_f32(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_times() {
        let f = TimeFormats {
            hours: "[hours] h".into(),
            minutes: "[minutes] m".into(),
            seconds: "[seconds] s".into(),
        };
        assert_eq!(readable_time(7.69, &f), "7 s");
        assert_eq!(readable_time(65.0, &f), "1 m 5 s");
        assert_eq!(readable_time(3600.0, &f), "1 h");
    }

    #[test]
    fn lowest_category_flag() {
        assert_eq!(lowest_category((1 << 6) | (1 << 7)), 6);
        assert_eq!(lowest_category(0), u32::MAX);
    }
}

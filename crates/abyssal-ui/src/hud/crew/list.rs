// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew list in the top-left corner: rows, order icons, previous
//! orders, the death animation, the slide, scrolling, rearranging and the
//! switching rules.
//! Rules: docs/specs/crew-and-orders.md §4, §5, §6.

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::inventory::layout::smooth_step;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::Ui;

use super::layout::{CrewListLayout, RowLayout, order_list_width};
use super::{CrewAction, CrewModel, MemberModel, OrderIcon, Tip, draw_style};

/// Death animation: 1 s dark red, then 1 s fold and fade (§4.8).
pub const DEATH_TIME: f32 = 2.0;

/// The XNA `DarkRed`.
const DARK_RED: Color = Color::rgba(139, 0, 0, 255);

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The character.
    pub id: u16,
    /// Current-order icons, in list order.
    pub current: Vec<OrderIcon>,
    /// Previous-order icons, first = newest.
    pub previous: Vec<OrderIcon>,
    /// Seconds since death (the animation runs while set).
    pub death: Option<f32>,
    /// Speaking icon level (§4.11).
    pub speaking: f32,
}

impl Row {
    fn new(id: u16) -> Self {
        Self {
            id,
            current: Vec::new(),
            previous: Vec::new(),
            death: None,
            speaking: 0.0,
        }
    }

    /// Applies an order-list change (§6.1): `orders` = the character's
    /// current orders after the change, `incoming` = the order that changed
    /// it.
    pub fn orders_changed(&mut self, orders: &[OrderIcon], incoming: Option<&OrderIcon>) {
        let mut new_previous = Vec::new();
        let mut updated = false;
        let mut i = 0;
        while i < self.current.len() {
            let icon = &self.current[i];
            if !orders.iter().any(|o| o.matches(icon)) {
                new_previous.push(self.current.remove(i));
                continue;
            }
            if let Some(inc) = incoming
                && inc.matches(icon)
            {
                self.current[i] = inc.clone();
                updated = true;
            }
            i += 1;
        }
        if let Some(inc) = incoming
            && let Some(k) = self.previous.iter().position(|p| p.matches(inc))
        {
            self.previous.remove(k);
        }
        for p in new_previous.into_iter().rev() {
            self.add_previous(p);
        }
        let stop = match incoming {
            None => true,
            Some(inc) => inc.dismissal || updated,
        };
        if !stop && let Some(inc) = incoming {
            if self.current.len() + self.previous.len() >= 3 {
                if self.previous.is_empty() {
                    self.current.pop();
                } else {
                    self.previous.pop();
                }
            }
            let mut icon = inc.clone();
            if let Some(o) = orders.iter().find(|o| o.matches(inc)) {
                icon.priority = o.priority;
            }
            let at = ((3 - icon.priority).max(0) as usize).min(self.current.len());
            self.current.insert(at, icon);
        }
        self.rearrange(orders);
    }

    /// Adds a previous-order icon (§6.2).
    pub fn add_previous(&mut self, icon: OrderIcon) {
        if icon.dismissal {
            return;
        }
        let allowed = 3usize.saturating_sub(self.current.len());
        if allowed < 1 {
            return;
        }
        if self.previous.len() >= allowed {
            self.previous.pop();
        }
        self.previous.insert(0, icon);
    }

    /// Refreshes priorities and sorts the current icons (§6.1 step 7).
    fn rearrange(&mut self, orders: &[OrderIcon]) {
        for icon in &mut self.current {
            if let Some(o) = orders.iter().find(|o| o.matches(icon)) {
                icon.priority = o.priority;
            }
        }
        self.current.sort_by_key(|i| std::cmp::Reverse(i.priority));
    }
}

/// What the mouse pressed in the list.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Press {
    Row {
        index: usize,
        start: [f32; 2],
        grab: f32,
    },
    Icon,
}

/// The crew list state.
#[derive(Debug, Clone, Default)]
pub struct CrewList {
    /// Rows in list order.
    pub rows: Vec<Row>,
    /// Open state s (0 closed … 1 open).
    pub open_state: f32,
    /// The list is shown (crew menu open).
    pub open: bool,
    /// Scroll offset (px).
    pub scroll: i32,
    press: Option<Press>,
    dragging: Option<usize>,
    hover_row: Option<usize>,
}

/// The next/previous switching target (§5.2): a row index.
pub fn switch_target(
    rows: &[u16],
    controlled: Option<u16>,
    forward: bool,
    eligible: &dyn Fn(u16) -> bool,
) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    let n = rows.len() as i32;
    let Some(start) = controlled.and_then(|c| rows.iter().position(|&r| r == c)) else {
        return Some(0);
    };
    let step = if forward { 1 } else { -1 };
    let mut i = start as i32;
    for _ in 0..n {
        i = (i + step).rem_euclid(n);
        if eligible(rows[i as usize]) {
            return Some(i as usize);
        }
    }
    Some(0)
}

/// Can a row click switch to this character (§5.1)?
pub fn click_allowed(member: &MemberModel, switch_allowed: bool) -> bool {
    switch_allowed && member.player_team && member.alive && !member.incapacitated
}

/// Sort rows by saved index (§4.7): unset (−1) ties keep their order;
/// rows without info go last. Returns the renumbered indices.
pub fn sort_by_index(rows: &mut [Row], index_of: &dyn Fn(u16) -> Option<i32>) -> Vec<(u16, i32)> {
    rows.sort_by_key(|r| match index_of(r.id) {
        Some(i) => (0, i),
        None => (1, 0),
    });
    rows.iter()
        .enumerate()
        .map(|(i, r)| (r.id, i as i32))
        .collect()
}

impl CrewList {
    /// A new row at the bottom (§2.3); nothing if one exists.
    pub fn add(&mut self, id: u16) {
        if !self.rows.iter().any(|r| r.id == id) {
            self.rows.push(Row::new(id));
        }
    }

    /// Starts the death animation (§4.8).
    pub fn died(&mut self, id: u16) {
        if let Some(r) = self.rows.iter_mut().find(|r| r.id == id)
            && r.death.is_none()
        {
            r.death = Some(0.0);
        }
    }

    /// Removes a row at once.
    pub fn remove(&mut self, id: u16) {
        self.rows.retain(|r| r.id != id);
    }

    /// The row of a character.
    pub fn row_mut(&mut self, id: u16) -> Option<&mut Row> {
        self.rows.iter_mut().find(|r| r.id == id)
    }

    /// The crew area's slide offset (§4.5).
    pub fn slide_offset(&self, l: &CrewListLayout, p: i32) -> i32 {
        let closed = -(l.area.w + p) as f32;
        (closed + (0.0 - closed) * smooth_step(self.open_state)) as i32
    }

    /// Row rectangle on screen (slide and scroll applied).
    pub fn row_rect(&self, l: &CrewListLayout, i: usize, p: i32) -> Rect {
        let mut r = l.row(i, self.scroll);
        r.x += self.slide_offset(l, p);
        r
    }

    /// Per-update work (§4.4–§4.8): slide, death animations, speaking
    /// levels, scrolling, clicks and drags. Returns the actions.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        l: &CrewListLayout,
        rl: &RowLayout,
        p: i32,
        model: &CrewModel,
        input: &super::CrewInput,
        actions: &mut Vec<CrewAction>,
        mouse_on: &mut bool,
    ) {
        let dt = input.dt;
        // The slide uses s of the previous update, then s moves.
        let target = if self.open { 1.0 } else { 0.0 };
        if self.open_state < target {
            self.open_state = (self.open_state + 2.0 * dt).min(1.0);
        } else {
            self.open_state = (self.open_state - 2.0 * dt).max(0.0);
        }
        for r in &mut self.rows {
            if let Some(t) = &mut r.death {
                *t += dt;
            }
            let player = model.member(r.id).is_some_and(|m| m.voice.is_some());
            if player || Some(r.id) == model.controlled {
                r.speaking = (r.speaking - dt).max(0.0);
            } else {
                r.speaking = 0.0;
            }
        }
        self.rows.retain(|r| r.death.is_none_or(|t| t < DEATH_TIME));
        let visible = self.visible_rows(model);
        let max = l.max_scroll(visible.len());
        // C's row is scrolled into view (selected from code).
        if let Some(c) = model.controlled
            && let Some(k) = visible.iter().position(|&i| self.rows[i].id == c)
        {
            let top = k as i32 * (l.row_h + l.spacing);
            if top < self.scroll {
                self.scroll = top;
            } else if top + l.row_h > self.scroll + l.content.h {
                self.scroll = top + l.row_h - l.content.h;
            }
        }
        let area = Rect::new(
            l.area.x + self.slide_offset(l, p),
            l.area.y,
            l.area.w,
            l.area.h,
        );
        if area.contains(input.mouse) && input.wheel != 0.0 && max > 0 {
            self.scroll -= (input.wheel * 50.0) as i32;
        }
        self.scroll = self.scroll.clamp(0, max);
        if !model.list_shown {
            self.hover_row = None;
            self.press = None;
            self.dragging = None;
            return;
        }
        self.hover_row = None;
        for (k, &i) in visible.iter().enumerate() {
            let r = self.row_rect(l, k, p);
            if r.contains(input.mouse)
                && l.content.contains([
                    input.mouse[0] - self.slide_offset(l, p) as f32,
                    input.mouse[1],
                ])
            {
                self.hover_row = Some(i);
                *mouse_on = true;
            }
        }
        if area.contains(input.mouse)
            && self.hover_row.is_none()
            && l.scroll_bar.contains(input.mouse)
        {
            *mouse_on = true;
        }
        // Presses: the command button and order icons are focusable
        // children (they do not drag the row).
        if input.primary_down
            && let Some(i) = self.hover_row
        {
            let k = visible.iter().position(|&v| v == i).unwrap_or(0);
            let rr = self.row_rect(l, k, p);
            let local = [input.mouse[0] - rr.x as f32, input.mouse[1] - rr.y as f32];
            let row = &self.rows[i];
            if rl.command.contains(local) {
                self.press = Some(Press::Icon);
                if model.can_issue {
                    actions.push(CrewAction::OpenCommand {
                        character: Some(row.id),
                    });
                }
                actions.push(CrewAction::Sound(crate::ui::UiSound::Select));
            } else if let Some(accuse) =
                accuse_of(model, row.id).filter(|_| rl.accuse().contains(local))
            {
                self.press = Some(Press::Icon);
                actions.push(CrewAction::Accuse {
                    character: row.id,
                    on: !accuse.on,
                });
                actions.push(CrewAction::Sound(crate::ui::UiSound::Select));
            } else if let Some(hit) = self.icon_at(row, rl, local) {
                self.press = Some(Press::Icon);
                if let IconHit::Previous(k) = hit {
                    actions.push(CrewAction::Sound(crate::ui::UiSound::Select));
                    if model.can_issue
                        && let Some(icon) = row.previous.get(k)
                    {
                        actions.push(CrewAction::Reissue {
                            character: row.id,
                            order: icon.clone(),
                        });
                    }
                }
            } else {
                self.press = Some(Press::Row {
                    index: i,
                    start: input.mouse,
                    grab: local[1],
                });
            }
        }
        if input.secondary_clicked
            && let Some(i) = self.hover_row
        {
            let k = visible.iter().position(|&v| v == i).unwrap_or(0);
            let rr = self.row_rect(l, k, p);
            let local = [input.mouse[0] - rr.x as f32, input.mouse[1] - rr.y as f32];
            match self.icon_at(&self.rows[i], rl, local) {
                Some(IconHit::Current(k)) if model.can_issue => {
                    let row = &self.rows[i];
                    actions.push(CrewAction::Dismiss {
                        character: row.id,
                        order: row.current[k].clone(),
                    });
                }
                Some(IconHit::Previous(k)) => {
                    self.rows[i].previous.remove(k);
                }
                None => actions.push(CrewAction::PlayerMenu(self.rows[i].id)),
                _ => {}
            }
        }
        if let Some(Press::Row { index, start, .. }) = self.press
            && input.primary_held
            && (input.mouse[1] - start[1]).abs() > 4.0
        {
            self.dragging = Some(index);
        }
        if input.primary_clicked {
            if let Some(Press::Row { index, .. }) = self.press.take() {
                let dragged = self.dragging.take();
                let target = self.drop_index(l, &visible, input.mouse[1]);
                let from = visible.iter().position(|&v| v == index);
                match (dragged, from, target) {
                    (Some(_), Some(from), Some(to)) if from != to => {
                        let row = self.rows.remove(visible[from]);
                        let dest = visible[to].min(self.rows.len());
                        self.rows.insert(dest, row);
                        actions.push(CrewAction::Renumber(
                            self.rows
                                .iter()
                                .enumerate()
                                .map(|(i, r)| (r.id, i as i32))
                                .collect(),
                        ));
                    }
                    _ => {
                        if let Some(row) = self.rows.get(index)
                            && let Some(m) = model.member(row.id)
                            && click_allowed(m, model.switch_allowed)
                        {
                            actions.push(CrewAction::Select(row.id));
                        }
                    }
                }
            }
            self.press = None;
            self.dragging = None;
        }
    }

    fn drop_index(&self, l: &CrewListLayout, visible: &[usize], y: f32) -> Option<usize> {
        if visible.is_empty() {
            return None;
        }
        let rel = y - l.content.y as f32 + self.scroll as f32;
        let k = (rel / (l.row_h + l.spacing) as f32).floor().max(0.0) as usize;
        Some(k.min(visible.len() - 1))
    }

    fn icon_at(&self, row: &Row, rl: &RowLayout, local: [f32; 2]) -> Option<IconHit> {
        for (k, r) in icon_rects(row, rl).into_iter().enumerate() {
            if r.contains(local) {
                return Some(if k < row.current.len() {
                    IconHit::Current(k)
                } else {
                    IconHit::Previous(k - row.current.len())
                });
            }
        }
        None
    }

    /// Rows shown (§4.4): of the player team (or dying) and not removed.
    pub fn visible_rows(&self, model: &CrewModel) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|&i| {
                let r = &self.rows[i];
                r.death.is_some()
                    || model
                        .member(r.id)
                        .is_some_and(|m| !m.removed && m.player_team)
            })
            .collect()
    }

    /// Forgets the hovered row (the command interface covers the list).
    pub fn clear_hover(&mut self) {
        self.hover_row = None;
    }

    /// The character under the mouse (command context, §7.1).
    pub fn hovered(&self) -> Option<u16> {
        self.hover_row.and_then(|i| self.rows.get(i)).map(|r| r.id)
    }

    /// Draws the scroll bar and the rows (§4.3, §4.6, §4.8).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        l: &CrewListLayout,
        rl: &RowLayout,
        p: i32,
        model: &CrewModel,
        art: &super::Art,
        tip: &mut Option<Tip>,
        mouse: [f32; 2],
    ) {
        if self.open_state <= 0.0 && !self.open {
            return;
        }
        let slide = self.slide_offset(l, p);
        let mut bar = l.scroll_bar;
        bar.x += slide;
        // The scroll bar is always drawn (auto-hide off, U2).
        super::draw_child_style(ui, list, "GUIScrollBar", "GUIFrameVertical", bar);
        // The thumb runs inside the frame's padding (style
        // `GUIScrollBar`/`GUIFrameVertical`, vanilla 3,15,3,15), so it never
        // touches the arrows drawn at the frame's ends.
        let pad = ui
            .resources()
            .styles
            .style("GUIScrollBar")
            .and_then(|s| s.child("GUIFrameVertical"))
            .map_or([0.0; 4], |s| s.padding);
        let track = Rect::new(
            bar.x + pad[0] as i32,
            bar.y + pad[1] as i32,
            (bar.w - (pad[0] + pad[2]) as i32).max(1),
            (bar.h - (pad[1] + pad[3]) as i32).max(1),
        );
        let visible_rows = self.visible_rows(model).len();
        let max = l.max_scroll(visible_rows);
        if max > 0 {
            let total = (visible_rows as i32 * (l.row_h + l.spacing)).max(1);
            let bh = ((l.content.h as f32 / total as f32) * track.h as f32).max(20.0) as i32;
            let by = track.y + ((track.h - bh) as f32 * self.scroll as f32 / max as f32) as i32;
            super::draw_child_style(
                ui,
                list,
                "GUIScrollBar",
                "GUIButtonVertical",
                Rect::new(track.x, by, track.w, bh),
            );
        } else {
            // Nothing to scroll: the bar is disabled and its thumb fills the
            // whole track (bar size 1), drawn in the disabled colour — the
            // light strip of the user's screenshot of the original (U2).
            super::draw_child_style_as(ui, list, "GUIScrollBar", "GUIButtonVertical", track, true);
        }
        let content = Rect::new(l.content.x + slide, l.content.y, l.content.w, l.content.h);
        list.clip(Some(content.to_f32()));
        let visible = self.visible_rows(model);
        for (k, &i) in visible.iter().enumerate() {
            let row = &self.rows[i];
            let rect = self.row_rect(l, k, p);
            if rect.bottom() < content.y || rect.y > content.bottom() {
                continue;
            }
            let Some(m) = model.member(row.id) else {
                continue;
            };
            let hover = self.hover_row == Some(i);
            let selected = Some(row.id) == model.controlled;
            self.draw_row(
                ui, list, rect, rl, row, m, model, art, hover, selected, tip, mouse,
            );
        }
        list.clip(None);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        rect: Rect,
        rl: &RowLayout,
        row: &Row,
        m: &MemberModel,
        model: &CrewModel,
        art: &super::Art,
        hover: bool,
        selected: bool,
        tip: &mut Option<Tip>,
        mouse: [f32; 2],
    ) {
        // Death: every element dark red; after 1 s it fades and folds to
        // the centre line over 1 s.
        let (death, fold) = match row.death {
            Some(t) if t < 1.0 => (Some(DARK_RED), 1.0),
            Some(t) => {
                let f = (t - 1.0).clamp(0.0, 1.0);
                (Some(DARK_RED.lerp(Color::TRANSPARENT, f)), 1.0 - f)
            }
            None => (None, 1.0),
        };
        let at = |r: Rect| -> Rect {
            let y = rect.y as f32
                + rect.h as f32 / 2.0
                + ((r.y as f32 + r.h as f32 / 2.0) - rect.h as f32 / 2.0) * fold;
            let h = (r.h as f32 * fold) as i32;
            Rect::new(rect.x + r.x, (y - h as f32 / 2.0) as i32, r.w, h)
        };
        let tint = |c: Color| death.unwrap_or(c);
        let state = match (hover, selected) {
            (true, true) => State::HoverSelected,
            (true, false) => State::Hover,
            (false, true) => State::Selected,
            _ => State::None,
        };
        draw_style(
            ui,
            list,
            "CrewListBackground",
            state,
            at(Rect::new(0, 0, rect.w, rect.h)),
            death,
        );
        if let Some(j) = rl.job {
            let jr = at(j);
            if let Some(disc) = &art.job_disc {
                paint::icon_fit(list, disc, jr.to_f32(), tint(Color::WHITE), 1.0);
            }
            if let Some(icon) = &m.job_icon {
                paint::icon_fit(list, icon, jr.to_f32(), tint(m.job_color), 1.0);
            }
        }
        let nr = at(rl.name);
        let font = if rect.w < 150 { "SmallFont" } else { "Font" };
        let shown = shorten(ui, font, &m.name, nr.w as f32);
        let size = paint::measure(ui, font, &shown);
        if fold > 0.2 {
            paint::text(
                ui,
                list,
                font,
                &shown,
                [nr.x as f32, nr.y as f32 + (nr.h as f32 - size[1]) / 2.0],
                tint(m.job_color),
                1.0,
            );
        }
        draw_style(ui, list, "VerticalLine", State::None, at(rl.line), death);
        // Order icons: current ones then previous ones.
        let rects = icon_rects(row, rl);
        for (k, r) in rects.iter().enumerate() {
            let ir = at(*r);
            let screen = ir;
            let mouse_on = screen.contains(mouse);
            if k < row.current.len() {
                let icon = &row.current[k];
                let base = if icon.colored_when_controlling_giver && icon.giver != model.controlled
                {
                    Color::rgba(211, 211, 211, 255)
                } else {
                    icon.color
                };
                let color = if mouse_on { base } else { base.mul_alpha(0.75) };
                // Order highlight: the glow of the bot's current order.
                if m.highlight
                    .as_ref()
                    .is_some_and(|(id, opt)| *id == icon.identifier && *opt == icon.option)
                {
                    draw_style(
                        ui,
                        list,
                        "OuterGlowCircular",
                        State::None,
                        glow_rect(ir),
                        Some(tint(base)),
                    );
                }
                if let Some(i) = &icon.icon {
                    paint::icon_fit(list, i, ir.to_f32(), tint(color), 1.0);
                }
                if mouse_on {
                    *tip = Some(Tip(screen, icon.tooltip.clone()));
                }
            } else {
                let icon = &row.previous[k - row.current.len()];
                let w = (ir.w as f32 * 0.8) as i32;
                let h = (ir.h as f32 * 0.8) as i32;
                let inner = Rect::new(ir.x, ir.bottom() - h, w, h);
                if let Some(i) = &icon.icon {
                    paint::icon_fit(
                        list,
                        i,
                        inner.to_f32(),
                        tint(icon.color.mul_alpha(0.75)),
                        1.0,
                    );
                }
                if let Some(arrow) = &art.previous_arrow {
                    let ar = Rect::new(ir.right() - w, ir.y, w, h);
                    paint::icon_fit(list, arrow, ar.to_f32(), tint(Color::WHITE), 1.0);
                }
                if mouse_on {
                    *tip = Some(Tip(screen, icon.tooltip.clone()));
                }
            }
        }
        // The objective icon (§4.4 step 3): icon × 0.75, light grey on
        // hover, a light grey circular glow 1.5 × the icon behind it.
        if let Some(obj) = &m.objective
            && obj.icon.is_some()
        {
            let or = at(rl.objective);
            let mouse_on = or.contains(mouse);
            draw_style(
                ui,
                list,
                "OuterGlowCircular",
                State::None,
                glow_rect(or),
                Some(tint(LIGHT_GRAY)),
            );
            let c = if mouse_on {
                LIGHT_GRAY
            } else {
                Color::rgba(191, 191, 191, 255)
            };
            if let Some(i) = &obj.icon {
                paint::icon_fit(list, i, or.to_f32(), tint(c), 1.0);
            }
            if mouse_on {
                *tip = Some(Tip(or, obj.tooltip.clone()));
            }
        }
        // Accusing a player (`net-traitors.md` §5).
        if let Some(accuse) = &m.accuse {
            let ar = at(rl.accuse());
            let state = match (accuse.on, ar.contains(mouse)) {
                (true, _) => State::Selected,
                (false, true) => State::Hover,
                (false, false) => State::None,
            };
            draw_style(ui, list, "TraitorVoteButton", state, ar, death);
            if ar.contains(mouse) {
                *tip = Some(Tip(ar, accuse.tooltip.clone()));
            }
        }
        // Speaking icon (players only, §4.11).
        if let Some(why) = m.voice.as_ref().and_then(|v| v.muted.as_ref()) {
            let sr = at(rl.speaking);
            draw_style(ui, list, super::voice::ICON_MUTED, State::None, sr, death);
            if sr.contains(mouse) {
                *tip = Some(Tip(sr, why.clone()));
            }
        } else if (selected || m.voice.is_some())
            && let Some((col, rowi)) = super::voice::cell(row.speaking)
            && let Some((icon, step)) = &art.sound_icon
        {
            let mut src = icon.source;
            src[0] += col as f32 * step[0];
            src[1] += rowi as f32 * step[1];
            let sr = at(rl.speaking);
            list.quad(
                crate::draw::TextureKey::File(icon.texture.clone()),
                sr.to_f32(),
                Some(src),
                Color::WHITE.to_f32(),
            );
        }
        // The command button over the padding and the job disc.
        let cr = at(rl.command);
        let cstate = if cr.contains(mouse) {
            State::Hover
        } else {
            State::None
        };
        draw_style(ui, list, "CrewListCommandButton", cstate, cr, death);
        if cr.contains(mouse) {
            *tip = Some(Tip(cr, model.texts.command_tooltip.clone()));
        } else if hover && tip.is_none() && !m.tooltip.is_empty() {
            *tip = Some(Tip(rect, m.tooltip.clone()));
        }
    }
}

/// The tick box of a player's row.
fn accuse_of(model: &CrewModel, id: u16) -> Option<&super::Accuse> {
    model.member(id)?.accuse.as_ref()
}

/// `LightGray`, the objective icon's hover and glow colour.
const LIGHT_GRAY: Color = Color::rgba(211, 211, 211, 255);

/// A glow 1.5 × the icon around its centre.
fn glow_rect(r: Rect) -> Rect {
    let w = (r.w as f32 * 1.5) as i32;
    let h = (r.h as f32 * 1.5) as i32;
    Rect::new(r.x + r.w / 2 - w / 2, r.y + r.h / 2 - h / 2, w, h)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum IconHit {
    Current(usize),
    Previous(usize),
}

/// The order icon rectangles of a row, relative to the row: current icons
/// from the order group's left (spacing 2), previous icons after the
/// current list's width (§6.1 step 7).
pub fn icon_rects(row: &Row, rl: &RowLayout) -> Vec<Rect> {
    let g = rl.orders;
    let w = rl.icon_w;
    let mut out = Vec::new();
    for k in 0..row.current.len() {
        out.push(Rect::new(g.x + k as i32 * (w + 2), g.y, w, g.h));
    }
    let start = g.x + order_list_width(row.current.len(), g.w);
    for k in 0..row.previous.len() {
        out.push(Rect::new(start + k as i32 * w, g.y, w, g.h));
    }
    out
}

/// A name shortened to fit `width` (`ui-style.md` §4.4).
pub fn shorten(ui: &mut Ui, font: &str, text: &str, width: f32) -> String {
    if paint::measure(ui, font, text)[0] <= width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for n in (1..chars.len()).rev() {
        let s: String = chars[..n].iter().collect::<String>() + "...";
        if paint::measure(ui, font, &s)[0] <= width {
            return s;
        }
    }
    "...".to_owned()
}

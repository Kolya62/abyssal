// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finds text that does not fit its place (`AGENTS.md` §5 "Text and
//! numbers never overflow"): the layout tests of a screen expect none.

use abyssal_font::LineAlign;

use super::*;

/// Texts are made smaller to fit, but not below this part of their size.
const SMALLEST: f32 = 0.6;

/// A text as it is drawn.
struct Drawn {
    id: NodeId,
    text: String,
    /// The pixels it covers.
    ink: Rect,
    /// Where it may be: its own parent and that one's parent.
    parents: [Option<NodeId>; 2],
}

impl Ui {
    /// The padding of a text block (or label): left, top, right, bottom.
    pub fn text_padding(&self, id: NodeId) -> [f32; 4] {
        match self.node(self.label_of(id)).map(|n| &n.kind) {
            Some(Kind::Text(block)) => block.params.padding,
            _ => [0.0; 4],
        }
    }

    /// A text block's text with the line breaks of its wrapping.
    pub fn wrapped_text(&self, id: NodeId) -> String {
        match self.node(self.label_of(id)).map(|n| &n.kind) {
            Some(Kind::Text(block)) => block
                .layout
                .as_ref()
                .map_or_else(|| block.raw.clone(), |l| l.wrapped.clone()),
            _ => String::new(),
        }
    }

    /// Drops the last lines of a wrapped text until it fits its block, and
    /// says so with `more` at its end. Returns whether it had to.
    pub fn cut_lines(&mut self, id: NodeId, more: &str) -> bool {
        let fits = |ui: &Self| ui.text_size(id)[1] <= ui.rect(id).h as f32;
        if fits(self) {
            return false;
        }
        let whole = self.wrapped_text(id);
        let mut lines: Vec<&str> = whole.split('\n').map(str::trim_end).collect();
        while lines.len() > 1 {
            lines.pop();
            let mut text = lines.join("\n");
            // The mark needs room in the last line.
            loop {
                self.set_text(id, &format!("{text}{more}"));
                let kept = self.text_line_count(id) <= lines.len();
                if kept || text.pop().is_none() {
                    break;
                }
            }
            if fits(self) {
                break;
            }
        }
        true
    }

    /// The texts of the last update and the area each takes: the top of its
    /// component, the size of its letters (layout tests).
    pub fn text_rects(&self) -> Vec<(String, [f32; 4])> {
        let shown = self.update_list.iter().filter_map(|&id| self.node(id));
        shown
            .filter(|n| n.visible)
            .filter_map(|n| {
                let Kind::Text(block) = &n.kind else {
                    return None;
                };
                let l = block.layout.as_ref()?;
                let (r, k) = (n.t.rect, l.scale);
                let area = [r.x as f32, r.y as f32, l.size[0] * k, l.size[1] * k];
                Some((block.raw.clone(), area))
            })
            .collect()
    }

    /// The texts of the last update and the components they stand in
    /// (clicking what a text says in tests).
    pub fn text_places(&self) -> Vec<(String, Rect)> {
        let shown = self.update_list.iter().filter_map(|&id| self.node(id));
        shown
            .filter_map(|n| match &n.kind {
                Kind::Text(block) if n.visible => Some((block.raw.clone(), n.t.rect)),
                _ => None,
            })
            .collect()
    }

    /// Parts of the last update that stick out of what they are in or out of the window, and controls that lie on each
    /// other. `free`: parts that are meant to stick out.
    pub fn frame_problems(&self, free: &[NodeId]) -> Vec<String> {
        let mut out = Vec::new();
        let window = Rect::new(0, 0, self.screen.0 as i32, self.screen.1 as i32);
        let named =
            |id: NodeId, n: &Node| {
                let words = self.children(id).into_iter().chain([id]).find_map(|c| {
                    match &self.node(c)?.kind {
                        Kind::Text(b) if !b.raw.trim().is_empty() => Some(b.raw.clone()),
                        _ => None,
                    }
                });
                format!(
                    "{} {:?} {:?}",
                    kind_name(&n.kind),
                    words.unwrap_or_default(),
                    n.t.rect
                )
            };
        let is_control = |n: &Node| {
            matches!(
                n.kind,
                Kind::Button { .. } | Kind::TextBox(_) | Kind::TickBox { .. } | Kind::Drop(_)
            )
        };
        let shown: Vec<NodeId> = { self.update_list.iter().copied() }
            .filter(|id| {
                self.node(*id)
                    .is_some_and(|n| n.visible && !n.overlay && !n.t.rect.is_empty())
            })
            .collect();
        for &id in &shown {
            let Some(node) = self.node(id) else { continue };
            // A text that was made to fit until nobody can read it.
            if let Kind::Text(block) = &node.kind
                && let Some(l) = &block.layout
                && l.scale < SMALLEST
                && !l.wrapped.trim().is_empty()
            {
                out.push(format!(
                    "{} is only {:.2} of its size",
                    named(id, node),
                    l.scale
                ));
            }
            if matches!(node.kind, Kind::Text(_)) || free.contains(&id) {
                continue;
            }
            let r = node.t.rect;
            let parent = node.t.parent.filter(|p| !self.rect(*p).is_empty());
            let (area, scrolls) = match parent {
                Some(p) => {
                    let list = self.node_parent(p).and_then(|l| self.node(l));
                    let scrolls =
                        list.is_some_and(|l| matches!(&l.kind, Kind::List(l) if l.content == p));
                    (self.rect(p), scrolls)
                }
                None => (window, false),
            };
            let past = r.x < area.x - 2 || r.right() > area.right() + 2;
            let past = past || (!scrolls && (r.y < area.y - 2 || r.bottom() > area.bottom() + 2));
            if past {
                out.push(format!("{} sticks out of {area:?}", named(id, node)));
            }
            if !is_control(node) {
                continue;
            }
            // What is drawn earlier beside it, under the same parent.
            for &other in shown.iter().take_while(|o| **o != id) {
                let Some(o) = self
                    .node(other)
                    .filter(|o| o.t.parent == node.t.parent && is_control(o))
                else {
                    continue;
                };
                let both = o.t.rect.intersect(r);
                if both.w > 2 && both.h > 2 && both != r && both != o.t.rect {
                    out.push(format!("{} lies on {}", named(id, node), named(other, o)));
                }
            }
        }
        out
    }

    /// Controls of the last update that a click in their middle does not reach, and what lies over them there. What a
    /// list has scrolled away is no problem, nor what lies under a window that is open over it; an invisible part over
    /// it is one.
    pub fn mouse_problems(&self) -> Vec<String> {
        let window = Rect::new(0, 0, self.screen.0 as i32, self.screen.1 as i32);
        let whole = |r: Rect| r.w >= window.w - 2 && r.h >= window.h - 2;
        let up = |id: NodeId| std::iter::successors(Some(id), |i| self.node_parent(*i));
        // The page or window something belongs to: its last parent that is not the canvas.
        // What stands on the shade that darkens a page is open over it.
        let own = |n: &Node| {
            let shade =
                |s: &Arc<ComponentStyle>| s.name.eq_ignore_ascii_case("GUIBackgroundBlocker");
            n.own_page || n.style.as_ref().is_some_and(shade)
        };
        let page = |id: NodeId| {
            let mut last = id;
            for i in up(id).take_while(|i| self.node(*i).is_some_and(|n| !n.canvas)) {
                last = i;
                if self.node(i).is_some_and(own) {
                    break;
                }
            }
            last
        };
        let seen = |n: &Node| {
            n.style.is_some() && n.blended.to_f32()[3] > 0.02 || !matches!(n.kind, Kind::Frame)
        };
        let mut out = Vec::new();
        for (place, &id) in self.update_list.iter().enumerate() {
            let Some(node) = self.node(id) else { continue };
            let control = matches!(
                node.kind,
                Kind::Button { .. } | Kind::TextBox(_) | Kind::TickBox { .. } | Kind::Drop(_)
            );
            let r = self.hit_rect(id);
            let usable = node.enabled && node.focusable && !r.is_empty();
            // A click beside a window goes to a button as large as the screen.
            if !control || !usable || whole(r) {
                continue;
            }
            let middle = [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32];
            let name = || format!("{} {:?} {r:?}", kind_name(&node.kind), self.words_of(id));
            if !window.contains(middle) {
                out.push(format!("{} lies outside of the window", name()));
                continue;
            }
            let over: Vec<(NodeId, &Node)> = { self.update_list[place + 1..].iter().rev() }
                .filter(|o| self.hit_rect(**o).contains(middle) && !up(**o).any(|i| i == id))
                .filter_map(|o| Some((*o, self.node(*o)?)))
                .filter(|(_, n)| n.focusable)
                .collect();
            let Some((o, n)) = over.first() else {
                continue;
            };
            // An open list and a question with its shade lie over their own page.
            let dropped = up(*o).any(|i| self.node(i).is_some_and(|n| n.overlay));
            let shade = over.iter().any(|(_, n)| seen(n) && whole(n.t.rect));
            let marked = self.node(page(*o)).is_some_and(own);
            let window = page(*o) != page(id) && (marked || over.iter().any(|(_, n)| seen(n)));
            if dropped || shade || window {
                continue;
            }
            let (kind, at) = (kind_name(&n.kind), n.t.rect);
            let (words, how) = (self.words_of(*o), if seen(n) { "" } else { "invisible " });
            out.push(format!("{} is under {how}{kind} {words:?} {at:?}", name()));
        }
        out
    }

    /// The first words in a component.
    fn words_of(&self, id: NodeId) -> String {
        let mut open = vec![id];
        while let Some(c) = open.pop() {
            if let Some(Kind::Text(b)) = self.node(c).map(|n| &n.kind)
                && !b.raw.trim().is_empty()
            {
                return b.raw.chars().take(40).collect();
            }
            open.extend(self.children(c));
        }
        String::new()
    }

    /// Texts of the last update that are cut off, stick out of their
    /// component or the window, or run into a neighbour.
    pub fn text_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen: Vec<Drawn> = Vec::new();
        let screen = Rect::new(0, 0, self.screen.0 as i32, self.screen.1 as i32);
        for &id in &self.update_list {
            let Some(node) = self.node(id) else { continue };
            let Kind::Text(block) = &node.kind else {
                continue;
            };
            let Some(l) = &block.layout else { continue };
            if l.wrapped.trim().is_empty() || !node.visible {
                continue;
            }
            // Scrolled out of its list.
            if node
                .clip
                .is_some_and(|c| c.intersect(node.t.rect).is_empty())
            {
                continue;
            }
            let text: String = l.wrapped.chars().take(40).collect();
            let r = node.t.rect;
            let lines = l.wrapped.split('\n').count() as i32;
            let (w, h) = (
                (l.size[0] * l.scale) as i32,
                (l.size[1] * l.scale / lines as f32) as i32,
            );
            // Wrapped lines end with a space nobody sees.
            let slack = if lines > 1 { h / 2 } else { 1 };
            // What is typed scrolls in its box.
            let up = |id: &NodeId| self.node_parent(*id);
            let typed = std::iter::successors(up(&id), up)
                .filter_map(|p| self.node(p))
                .any(|n| matches!(n.kind, Kind::TextBox(_)));
            if !typed && (l.overflow || w > r.w + slack) {
                out.push(format!("{text:?}: {w} px wide in {r:?}"));
            }
            if block.params.wrap && text::is_torn(&block.params.text, &l.wrapped) {
                out.push(format!("{text:?}: a word is torn in {r:?}"));
            }
            // The empty rows above and below the letters may stick out.
            if h * lines > r.h + h / 2 {
                out.push(format!("{text:?}: {} px high in {r:?}", h * lines));
            }
            // A long text in a list scrolls.
            if node.clip.is_none() && r.intersect(screen) != r {
                out.push(format!("{text:?}: {r:?} outside the window"));
            }
            let parent = self.node_parent(id);
            if let Some(p) = parent.map(|p| self.rect(p)).filter(|p| !p.is_empty())
                && node.clip.is_none()
                && (r.x < p.x - 1
                    || r.right() > p.right() + 1
                    || r.y < p.y - 1
                    || r.bottom() > p.bottom() + 1)
            {
                out.push(format!("{text:?}: {r:?} outside its parent {p:?}"));
            }
            let ink = Rect::new(
                r.x + left_edge(l.offset[0] as i32, w, l.line_align),
                r.y + l.offset[1] as i32 + h / 6,
                w - slack,
                h * lines - h / 3,
            );
            let here = Drawn {
                id,
                text,
                ink,
                parents: [parent, parent.and_then(|p| self.node_parent(p))],
            };
            for other in &seen {
                let near = other
                    .parents
                    .iter()
                    .flatten()
                    .any(|p| here.parents.contains(&Some(*p)) || *p == here.id)
                    || here.parents.contains(&Some(other.id));
                let both = other.ink.intersect(here.ink);
                // The outline or shadow of a text is the same text in another
                // colour.
                let [dx, dy] = [other.ink.x - here.ink.x, other.ink.y - here.ink.y];
                let near_by = |d: i32| d.abs() < 3 || d.abs() * 4 <= h;
                let outline = other.text == here.text && near_by(dx) && near_by(dy);
                if near && !outline && both.w > 1 && both.h > 1 {
                    out.push(format!(
                        "{:?} at {:?} runs into {:?} at {:?}",
                        here.text, here.ink, other.text, other.ink
                    ));
                }
            }
            seen.push(here);
        }
        out.extend(self.mouse_problems());
        out
    }
}

/// Where a text of this width starts: the offset is the pen's anchor, on
/// the side the lines are aligned to.
fn left_edge(anchor: i32, width: i32, align: LineAlign) -> i32 {
    match align {
        LineAlign::Left => anchor,
        LineAlign::Center => anchor - width / 2,
        LineAlign::Right => anchor - width,
    }
}

/// What a part is, for the reports.
fn kind_name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Button { .. } => "a button",
        Kind::TextBox(_) => "a text box",
        Kind::TickBox { .. } => "a tick box",
        Kind::Drop(_) => "a drop-down",
        Kind::List(_) => "a list",
        Kind::Text(_) => "a text",
        Kind::Group(_) => "a group",
        _ => "a frame",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_anchor_is_on_the_aligned_side() {
        assert_eq!(left_edge(10, 30, LineAlign::Left), 10);
        assert_eq!(left_edge(50, 30, LineAlign::Center), 35);
        assert_eq!(left_edge(100, 30, LineAlign::Right), 70);
    }
}

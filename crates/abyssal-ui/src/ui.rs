// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The component tree: rect transforms, layout groups, component types,
//! states, the update list, the mouse-on rule and drawing.
//! Rules: `docs/specs/gui-layout.md` §2–§7, §10.

use std::collections::HashMap;
use std::sync::Arc;

use abyssal_font::{FontDef, GuiScale, ResolvedFont, TextRenderer};

use crate::color::Color;
use crate::draw::{DrawCmd, UiDrawList};
use crate::input::{InputEvent, MouseButton};
use crate::paint::{self, TextureSizes};
use crate::rect::{
    Anchor, Offsets, Rect, ScaleBasis, clamp_size, place, scale_i, size_from_relative,
};
use crate::style::{ComponentStyle, Fallback, State, StyleRegistry};
use crate::text::{self, Alignment, TextLayout, TextParams};

/// Index of a component in a [`Ui`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(u32);

/// How a component is styled when created (`gui-layout.md` §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleRef<'a> {
    /// The style named after the component type.
    Default,
    /// No style.
    None,
    /// A named style.
    Named(&'a str),
}

/// Size and placement of a new component.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// Relative size (ignored when `absolute` is set).
    pub relative: [f32; 2],
    /// Absolute size in pixels; converted to a relative size at creation.
    pub absolute: Option<[i32; 2]>,
    /// Anchor in the parent.
    pub anchor: Anchor,
    /// Pivot; `None` = the anchor.
    pub pivot: Option<Anchor>,
    /// Minimum size.
    pub min: [i32; 2],
    /// Maximum size.
    pub max: [i32; 2],
    /// Scale basis.
    pub basis: ScaleBasis,
    /// Offsets.
    pub offsets: Offsets,
}

impl Layout {
    /// A relative size, anchored top-left.
    pub fn rel(w: f32, h: f32) -> Self {
        Self {
            relative: [w, h],
            absolute: None,
            anchor: Anchor::TopLeft,
            pivot: None,
            min: [0, 0],
            max: [i32::MAX, i32::MAX],
            basis: ScaleBasis::Normal,
            offsets: Offsets::default(),
        }
    }

    /// An absolute size, anchored top-left.
    pub fn abs(w: i32, h: i32) -> Self {
        Self {
            absolute: Some([w, h]),
            ..Self::rel(1.0, 1.0)
        }
    }

    /// With an anchor (the pivot follows unless set).
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// With a pivot.
    pub fn pivot(mut self, pivot: Anchor) -> Self {
        self.pivot = Some(pivot);
        self
    }

    /// With an absolute offset.
    pub fn offset(mut self, x: i32, y: i32) -> Self {
        self.offsets.absolute = [x, y];
        self
    }

    /// With a relative offset.
    pub fn rel_offset(mut self, x: f32, y: f32) -> Self {
        self.offsets.relative = [x, y];
        self
    }

    /// With min and max sizes.
    pub fn limits(mut self, min: [i32; 2], max: [i32; 2]) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    /// With a scale basis.
    pub fn basis(mut self, basis: ScaleBasis) -> Self {
        self.basis = basis;
        self
    }
}

#[derive(Debug, Clone)]
struct Transform {
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    anchor: Anchor,
    pivot: Anchor,
    relative: [f32; 2],
    /// Size before scaling.
    non_scaled: [i32; 2],
    min: [i32; 2],
    max: [i32; 2],
    basis: ScaleBasis,
    fixed: bool,
    offsets: Offsets,
    rect: Rect,
}

/// Layout-group settings (`gui-layout.md` §3).
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// Stack horizontally.
    pub horizontal: bool,
    /// Anchor and pivot given to every child.
    pub child_anchor: Anchor,
    /// Spacing in pixels.
    pub abs_spacing: i32,
    /// Spacing as a fraction of the group's length.
    pub rel_spacing: f32,
    /// Scale children to fill the group.
    pub stretch: bool,
    dirty: bool,
}

/// A text block's state.
#[derive(Debug, Clone)]
struct TextBlock {
    raw: String,
    params: TextParams,
    font: &'static str,
    force_uppercase: Option<bool>,
    colors: [Color; 6],
    layout: Option<TextLayout>,
    scale: f32,
}

/// How an image scales its sprite (`gui-layout.md` §10.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScaleMode {
    /// Scale 1.
    None,
    /// Whole image visible.
    #[default]
    SmallestExtent,
    /// Image covers the rectangle.
    LargestExtent,
}

#[derive(Debug, Clone)]
enum Kind {
    Frame,
    Image,
    Text(Box<TextBlock>),
    Button { frame: NodeId, label: NodeId },
    Group(Group),
}

#[derive(Debug, Clone)]
struct Node {
    t: Transform,
    kind: Kind,
    visible: bool,
    enabled: bool,
    focusable: bool,
    selected: bool,
    ignore_layout: bool,
    state: State,
    prev_state: State,
    sprite_timer: f32,
    color_timer: f32,
    colors: [Color; 5],
    outline: Color,
    blended: Color,
    style: Option<Arc<ComponentStyle>>,
    tooltip: Option<String>,
    /// The canvas: its rectangle is the whole screen, but its children's
    /// relative sizes refer to the UI rectangle (`gui-layout.md` §2.1).
    canvas: bool,
}

/// Something that happened in an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiEvent {
    /// A button was clicked (released over it).
    Clicked(NodeId),
}

/// UI sound types triggered by components (`gui-layout.md` §12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSound {
    /// Button click, drag start.
    Select,
    /// Tick box.
    TickBox,
}

#[derive(Debug, Clone, Copy, Default)]
struct Mouse {
    pos: [f32; 2],
    held: bool,
    /// Pressed since the last update.
    down: bool,
    /// Released since the last update.
    clicked: bool,
    right_held: bool,
}

/// Shared inputs of the GUI: styles, fonts and the language.
#[derive(Debug, Clone)]
pub struct UiResources {
    /// Component styles, named colours and sprite slots.
    pub styles: Arc<StyleRegistry>,
    /// Font slots.
    pub fonts: Arc<HashMap<&'static str, FontDef>>,
    /// Install root (hard-coded fallback fonts).
    pub install_root: Arc<std::path::Path>,
    /// Active language identifier (e.g. `English`).
    pub language: String,
    /// `hudscale` setting.
    pub hud_scale: f32,
    /// `inventoryscale` setting.
    pub inventory_scale: f32,
    /// `textscale` setting.
    pub text_scale: f32,
}

/// The GUI: a tree of components plus everything needed to lay them out.
pub struct Ui {
    nodes: Vec<Option<Node>>,
    roots: Vec<NodeId>,
    res: UiResources,
    screen: (u32, u32),
    scale: GuiScale,
    fonts: HashMap<&'static str, Arc<ResolvedFont>>,
    text: TextRenderer,
    textures: TextureSizes,
    mouse: Mouse,
    mouse_on: Option<NodeId>,
    update_list: Vec<NodeId>,
    events: Vec<UiEvent>,
    sounds: Vec<UiSound>,
}

impl std::fmt::Debug for Ui {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ui")
            .field("nodes", &self.nodes.len())
            .field("screen", &self.screen)
            .finish_non_exhaustive()
    }
}

impl Ui {
    /// An empty GUI for a screen of `screen` pixels.
    pub fn new(res: UiResources, screen: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        let scale = GuiScale::new(screen.0, screen.1, res.hud_scale, res.inventory_scale);
        Ok(Self {
            nodes: Vec::new(),
            roots: Vec::new(),
            res,
            screen,
            scale,
            fonts: HashMap::new(),
            text: TextRenderer::new()?,
            textures: TextureSizes::default(),
            mouse: Mouse::default(),
            mouse_on: None,
            update_list: Vec::new(),
            events: Vec::new(),
            sounds: Vec::new(),
        })
    }

    /// Removes every component (screens rebuild after a resolution or
    /// language change). Keeps fonts and texture sizes.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.roots.clear();
        self.update_list.clear();
        self.mouse_on = None;
    }

    /// Changes the screen size; callers rebuild their components.
    pub fn resize(&mut self, screen: (u32, u32)) {
        self.screen = screen;
        self.scale = GuiScale::new(
            screen.0,
            screen.1,
            self.res.hud_scale,
            self.res.inventory_scale,
        );
        self.fonts.clear();
    }

    /// Changes the language; callers rebuild their components.
    pub fn set_language(&mut self, language: &str) {
        self.res.language = language.to_owned();
        self.fonts.clear();
    }

    /// The shared resources.
    pub fn resources(&self) -> &UiResources {
        &self.res
    }

    /// Screen size.
    pub fn screen(&self) -> (u32, u32) {
        self.screen
    }

    /// Scale factors for the current screen.
    pub fn scale(&self) -> GuiScale {
        self.scale
    }

    /// The UI rectangle: the 16:9 part on ultrawide screens.
    pub fn ui_rect(&self) -> Rect {
        Rect::new(0, 0, self.scale.ui_width as i32, self.screen.1 as i32)
    }

    /// The text renderer used for measuring.
    pub fn text_renderer(&mut self) -> &mut TextRenderer {
        &mut self.text
    }

    /// Image sizes.
    pub fn textures(&mut self) -> &mut TextureSizes {
        &mut self.textures
    }

    /// A font slot resolved for the language and screen.
    pub fn font(&mut self, slot: &'static str) -> Option<Arc<ResolvedFont>> {
        if let Some(f) = self.fonts.get(slot) {
            return Some(Arc::clone(f));
        }
        let def = self.res.fonts.get(slot)?;
        let font = Arc::new(ResolvedFont::resolve(
            def,
            &self.res.language,
            self.screen.0,
            self.screen.1,
            self.res.text_scale,
            &self.res.install_root,
        ));
        self.fonts.insert(slot, Arc::clone(&font));
        Some(font)
    }

    fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0 as usize).and_then(Option::as_ref)
    }

    fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id.0 as usize).and_then(Option::as_mut)
    }

    // ---- geometry -------------------------------------------------------

    /// Parent rectangle and the size relative sizes refer to.
    fn parent_frame(&self, parent: Option<NodeId>) -> (Rect, [i32; 2]) {
        match parent.and_then(|p| self.node(p)) {
            Some(p) if p.canvas => {
                let ui = self.ui_rect();
                (p.t.rect, [ui.w, ui.h])
            }
            Some(p) => (p.t.rect, p.t.non_scaled),
            None => {
                let ui = self.ui_rect();
                (ui, [ui.w, ui.h])
            }
        }
    }

    fn compute(&mut self, id: NodeId) {
        let Some(node) = self.node(id) else { return };
        let (parent_rect, parent_size) = self.parent_frame(node.t.parent);
        let t = &node.t;
        let non_scaled = if t.fixed {
            t.non_scaled
        } else {
            size_from_relative(parent_size, t.relative, t.basis, t.min, t.max)
        };
        let rect = place(parent_rect, t.anchor, t.pivot, non_scaled, t.offsets);
        if let Some(node) = self.node_mut(id) {
            node.t.non_scaled = non_scaled;
            node.t.rect = rect;
        }
    }

    /// Recomputes every rectangle top-down, running layout groups before
    /// their children (`gui-layout.md` §2.4, §3).
    pub fn recompute(&mut self) {
        let roots = self.roots.clone();
        for root in roots {
            self.recompute_subtree(root);
        }
    }

    fn recompute_subtree(&mut self, id: NodeId) {
        let before = self.node(id).map(|n| n.t.rect);
        self.compute(id);
        let resized = self.node(id).map(|n| n.t.rect) != before;
        if let Some(Node {
            kind: Kind::Group(group),
            ..
        }) = self.node_mut(id)
            && (group.dirty || resized)
        {
            group.dirty = false;
            self.layout_group(id);
        }
        if resized {
            self.relayout_text(id);
        }
        let children = self
            .node(id)
            .map(|n| n.t.children.clone())
            .unwrap_or_default();
        for child in children {
            self.recompute_subtree(child);
        }
    }

    fn layout_group(&mut self, id: NodeId) {
        let Some(node) = self.node(id) else { return };
        let Kind::Group(group) = &node.kind else {
            return;
        };
        let group = group.clone();
        let axis = usize::from(!group.horizontal);
        let length = node.t.non_scaled[axis];
        let children: Vec<NodeId> = node
            .t
            .children
            .iter()
            .copied()
            .filter(|c| self.node(*c).is_some_and(|n| !n.ignore_layout))
            .collect();
        let own_size = node.t.non_scaled;

        // Stretch factor F.
        let mut factor = 1.0_f32;
        if group.stretch && !children.is_empty() && length > 0 {
            let mut min_total = 0.0_f32;
            let mut total = 0.0_f32;
            for c in &children {
                let Some(n) = self.node(*c) else { continue };
                let size = size_from_relative(own_size, n.t.relative, n.t.basis, n.t.min, n.t.max);
                if n.t.fixed {
                    min_total += n.t.non_scaled[axis] as f32;
                    total += n.t.non_scaled[axis] as f32;
                } else {
                    min_total += n.t.min[axis] as f32;
                    total += size[axis] as f32;
                }
            }
            total += (children.len() as f32 - 1.0)
                * (group.abs_spacing as f32 + group.rel_spacing * length as f32);
            if !(total <= 0.0 || min_total >= length as f32 || total == min_total) {
                factor = (length as f32 - min_total) / (total - min_total);
            }
        }

        let mut abs_pos = 0.0_f32;
        let mut rel_pos = 0.0_f32;
        for c in children {
            let Some(n) = self.node_mut(c) else { continue };
            n.t.anchor = group.child_anchor;
            n.t.pivot = group.child_anchor;
            n.t.offsets.screen = [0, 0];
            n.t.offsets.relative[axis] = rel_pos;
            n.t.offsets.absolute[axis] = abs_pos as i32;
            let advance = if n.t.fixed {
                (n.t.non_scaled[axis] + group.abs_spacing) as f32
            } else {
                // The advance uses the size before this child is stretched.
                let size = size_from_relative(own_size, n.t.relative, n.t.basis, n.t.min, n.t.max);
                let f = if n.t.basis == ScaleBasis::Normal {
                    factor
                } else {
                    1.0
                };
                let len = (size[axis] as f32 * f).clamp(n.t.min[axis] as f32, n.t.max[axis] as f32);
                if group.stretch && length > 0 {
                    let rel = n.t.relative[axis] * f * length as f32;
                    n.t.relative[axis] = rel.round_ties_even() / length as f32;
                }
                (len + group.abs_spacing as f32 * f).round_ties_even()
            };
            abs_pos += advance;
            rel_pos += group.rel_spacing * factor;
            if length > 0 {
                rel_pos = (rel_pos * length as f32).round_ties_even() / length as f32;
            }
        }
    }

    // ---- building -------------------------------------------------------

    fn add(&mut self, parent: Option<NodeId>, layout: Layout, kind: Kind) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        let (_, parent_size) = self.parent_frame(parent);
        let mut relative = layout.relative;
        if let Some([w, h]) = layout.absolute {
            let size = clamp_size([w, h], layout.min, layout.max);
            relative = [
                if parent_size[0] != 0 {
                    size[0] as f32 / parent_size[0] as f32
                } else {
                    0.0
                },
                if parent_size[1] != 0 {
                    size[1] as f32 / parent_size[1] as f32
                } else {
                    0.0
                },
            ];
        }
        self.nodes.push(Some(Node {
            t: Transform {
                parent,
                children: Vec::new(),
                anchor: layout.anchor,
                pivot: layout.pivot.unwrap_or(layout.anchor),
                relative,
                non_scaled: [0, 0],
                min: layout.min,
                max: layout.max,
                basis: layout.basis,
                fixed: false,
                offsets: layout.offsets,
                rect: Rect::default(),
            },
            kind,
            visible: true,
            enabled: true,
            focusable: true,
            selected: false,
            ignore_layout: false,
            state: State::None,
            prev_state: State::None,
            sprite_timer: 0.0,
            color_timer: 0.0,
            colors: [Color::TRANSPARENT; 5],
            outline: Color::TRANSPARENT,
            blended: Color::TRANSPARENT,
            style: None,
            tooltip: None,
            canvas: false,
        }));
        match parent {
            Some(p) => {
                if let Some(pn) = self.node_mut(p) {
                    pn.t.children.push(id);
                    if let Kind::Group(g) = &mut pn.kind {
                        g.dirty = true;
                    }
                }
            }
            None => self.roots.push(id),
        }
        self.compute(id);
        id
    }

    fn apply_style(&mut self, id: NodeId, style: Option<Arc<ComponentStyle>>) {
        let (w, h) = self.screen;
        let Some(node) = self.node_mut(id) else {
            return;
        };
        let Some(style) = style else { return };
        node.colors = [
            style.color,
            style.hover_color,
            style.selected_color,
            style.pressed_color,
            style.disabled_color,
        ];
        node.outline = style.outline_color;
        node.blended = style.color;
        // Style sizes fix that dimension (`gui-layout.md` §2.2).
        let (sw, sh) = style.size_at(w, h);
        if let Some(sw) = sw {
            node.t.min[0] = sw as i32;
            node.t.max[0] = sw as i32;
        }
        if let Some(sh) = sh {
            node.t.min[1] = sh as i32;
            node.t.max[1] = sh as i32;
        }
        node.style = Some(style);
        self.compute(id);
    }

    fn style_for(&self, style: StyleRef<'_>, type_name: &str) -> Option<Arc<ComponentStyle>> {
        let name = match style {
            StyleRef::None => return None,
            StyleRef::Default => type_name,
            StyleRef::Named(n) => n,
        };
        let found = self.res.styles.style(name).cloned();
        if found.is_none() {
            tracing::warn!("UI style {name:?} not found");
        }
        found
    }

    /// A frame (`gui-layout.md` §10.1).
    pub fn frame(&mut self, parent: Option<NodeId>, layout: Layout, style: StyleRef<'_>) -> NodeId {
        let id = self.add(parent, layout, Kind::Frame);
        let style = self.style_for(style, "GUIFrame");
        self.apply_style(id, style);
        id
    }

    /// An image showing a style's sprites (`gui-layout.md` §10.2).
    pub fn image(&mut self, parent: Option<NodeId>, layout: Layout, style: StyleRef<'_>) -> NodeId {
        let id = self.add(parent, layout, Kind::Image);
        if let Some(n) = self.node_mut(id) {
            // Unstyled images are white.
            n.colors = [Color::WHITE; 5];
            n.blended = Color::WHITE;
        }
        let style = self.style_for(style, "GUIImage");
        self.apply_style(id, style);
        id
    }

    /// A layout group (`gui-layout.md` §3).
    pub fn group(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        horizontal: bool,
        child_anchor: Anchor,
    ) -> NodeId {
        let id = self.add(
            parent,
            layout,
            Kind::Group(Group {
                horizontal,
                child_anchor,
                abs_spacing: 0,
                rel_spacing: 0.0,
                stretch: false,
                dirty: true,
            }),
        );
        if let Some(n) = self.node_mut(id) {
            n.focusable = false;
            n.enabled = false;
        }
        id
    }

    /// Changes a layout group's spacing and stretching.
    pub fn set_group(&mut self, id: NodeId, abs_spacing: i32, rel_spacing: f32, stretch: bool) {
        if let Some(Node {
            kind: Kind::Group(g),
            ..
        }) = self.node_mut(id)
        {
            g.abs_spacing = abs_spacing.max(0);
            g.rel_spacing = rel_spacing.clamp(-1.0, 1.0);
            g.stretch = stretch;
            g.dirty = true;
        }
    }

    /// A text block (`gui-layout.md` §10.3). A height of 0 with text takes
    /// the measured text height.
    pub fn text(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        text: &str,
        align: Alignment,
        style: StyleRef<'_>,
    ) -> NodeId {
        let block = TextBlock {
            raw: text.to_owned(),
            params: TextParams {
                text: text.to_owned(),
                align,
                wrap: false,
                padding: [0.0; 4],
                auto_scale_horizontal: false,
                auto_scale_vertical: false,
            },
            font: "Font",
            force_uppercase: None,
            colors: [Color::BLACK; 6],
            layout: None,
            scale: 1.0,
        };
        let id = self.add(parent, layout, Kind::Text(Box::new(block)));
        let style = self.style_for(style, "GUITextBlock");
        self.apply_text_style(id, style.as_deref());
        self.apply_style(id, style);
        self.relayout_text(id);
        self.height_from_text(id);
        id
    }

    fn apply_text_style(&mut self, id: NodeId, style: Option<&ComponentStyle>) {
        let Some(style) = style else { return };
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(id)
        {
            block.params.padding = style.padding;
            block.colors = [
                style.text_color,
                style.hover_text_color,
                style.pressed_text_color,
                style.selected_text_color,
                style.disabled_text_color,
                style.hover_selected_text_color,
            ];
            if let Some(font) = style.font {
                block.font = font;
            }
            if style.force_uppercase.is_some() {
                block.force_uppercase = style.force_uppercase;
            }
        }
    }

    fn height_from_text(&mut self, id: NodeId) {
        let Some(node) = self.node(id) else { return };
        let Kind::Text(block) = &node.kind else {
            return;
        };
        if node.t.non_scaled[1] != 0 || block.raw.is_empty() {
            return;
        }
        let Some(layout) = &block.layout else { return };
        let h = (layout.size[1] * layout.scale) as i32;
        self.set_absolute_height(id, h);
    }

    fn set_absolute_height(&mut self, id: NodeId, h: i32) {
        let parent = self.node(id).and_then(|n| n.t.parent);
        let (_, parent_size) = self.parent_frame(parent);
        if let Some(n) = self.node_mut(id) {
            n.t.relative[1] = if parent_size[1] != 0 {
                h as f32 / parent_size[1] as f32
            } else {
                0.0
            };
        }
        self.compute(id);
        self.relayout_text(id);
    }

    /// Sets a text block's options and lays it out again.
    pub fn set_text_options(
        &mut self,
        id: NodeId,
        font: Option<&'static str>,
        wrap: bool,
        force_uppercase: Option<bool>,
    ) {
        let label = self.label_of(id);
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(label)
        {
            if let Some(font) = font {
                block.font = font;
            }
            block.params.wrap = wrap;
            if force_uppercase.is_some() {
                block.force_uppercase = force_uppercase;
            }
        }
        self.relayout_text(label);
    }

    /// Sets every text colour of a text block (or a button's label).
    pub fn set_text_color(&mut self, id: NodeId, color: Color) {
        let label = self.label_of(id);
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(label)
        {
            block.colors = [color; 6];
        }
    }

    /// Turns on horizontal/vertical auto-scaling of a text (or label).
    pub fn set_auto_scale(&mut self, id: NodeId, horizontal: bool, vertical: bool) {
        let label = self.label_of(id);
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(label)
        {
            block.params.auto_scale_horizontal |= horizontal;
            block.params.auto_scale_vertical |= vertical;
            block.scale = 1.0;
        }
        self.relayout_text(label);
    }

    /// Replaces the text of a text block or a button's label.
    pub fn set_text(&mut self, id: NodeId, text: &str) {
        let label = self.label_of(id);
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(label)
        {
            if block.raw == text {
                return;
            }
            block.raw = text.to_owned();
            block.scale = 1.0;
        }
        self.relayout_text(label);
    }

    fn label_of(&self, id: NodeId) -> NodeId {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::Button { label, .. }) => *label,
            _ => id,
        }
    }

    fn relayout_text(&mut self, id: NodeId) {
        let Some(node) = self.node(id) else { return };
        let Kind::Text(block) = &node.kind else {
            return;
        };
        let size = [node.t.rect.w as f32, node.t.rect.h as f32];
        let font_slot = block.font;
        let upper = block.force_uppercase == Some(true);
        let mut params = block.params.clone();
        // Upper-casing is culture-invariant (`ui-style.md` §4.2).
        params.text = if upper {
            block.raw.to_uppercase()
        } else {
            block.raw.clone()
        };
        let start_scale = if params.auto_scale_horizontal || params.auto_scale_vertical {
            1.0
        } else {
            block.scale
        };
        let Some(font) = self.font(font_slot) else {
            return;
        };
        let laid = match text::layout(&mut self.text, &font, &params, size, start_scale) {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!("text layout: {e}");
                return;
            }
        };
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(id)
        {
            block.params.text = params.text;
            block.scale = laid.scale;
            block.layout = Some(laid);
        }
    }

    /// A button (`gui-layout.md` §10.4): a frame showing the style and a
    /// centred label styled by the style's `GUITextBlock` child.
    pub fn button(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        text: &str,
        align: Alignment,
        style: StyleRef<'_>,
    ) -> NodeId {
        let placeholder = NodeId(u32::MAX);
        let id = self.add(
            parent,
            layout,
            Kind::Button {
                frame: placeholder,
                label: placeholder,
            },
        );
        let style = self.style_for(style, "GUIButton");
        // The button itself keeps the style's size limits.
        if let Some(style) = &style {
            let (w, h) = self.screen;
            let (sw, sh) = style.size_at(w, h);
            if let Some(n) = self.node_mut(id) {
                if let Some(sw) = sw {
                    n.t.min[0] = sw as i32;
                    n.t.max[0] = sw as i32;
                }
                if let Some(sh) = sh {
                    n.t.min[1] = sh as i32;
                    n.t.max[1] = sh as i32;
                }
            }
            self.compute(id);
        }
        let frame = self.add(Some(id), Layout::rel(1.0, 1.0), Kind::Frame);
        self.apply_style(frame, style.clone());
        let label_style = style
            .as_ref()
            .and_then(|s| s.child("GUITextBlock").cloned())
            .map(Arc::new);
        let label = self.add(
            Some(id),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            Kind::Text(Box::new(TextBlock {
                raw: text.to_owned(),
                params: TextParams {
                    text: text.to_owned(),
                    align,
                    wrap: false,
                    padding: [0.0; 4],
                    auto_scale_horizontal: false,
                    auto_scale_vertical: false,
                },
                font: "Font",
                force_uppercase: None,
                colors: [Color::BLACK; 6],
                layout: None,
                scale: 1.0,
            })),
        );
        self.apply_text_style(label, label_style.as_deref());
        self.apply_style(label, label_style);
        for part in [frame, label] {
            if let Some(n) = self.node_mut(part) {
                n.focusable = false;
            }
        }
        if let Some(n) = self.node_mut(id) {
            n.kind = Kind::Button { frame, label };
            n.style = style;
        }
        self.relayout_text(label);
        id
    }

    /// The canvas: a root covering the whole screen. On ultrawide screens
    /// its children are sized against the 16:9 UI rectangle but anchored to
    /// the whole screen (`gui-layout.md` §2.1). Not focusable, not drawn.
    pub fn canvas(&mut self) -> NodeId {
        let ui = self.ui_rect();
        let w = self.screen.0 as f32 / ui.w.max(1) as f32;
        let id = self.add(None, Layout::rel(w, 1.0), Kind::Frame);
        if let Some(n) = self.node_mut(id) {
            n.canvas = true;
            n.focusable = false;
        }
        id
    }

    /// Moves a component to the front of its parent's children (drawn
    /// first; placed first by layout groups).
    pub fn move_to_first(&mut self, id: NodeId) {
        let Some(parent) = self.node(id).and_then(|n| n.t.parent) else {
            return;
        };
        if let Some(p) = self.node_mut(parent) {
            p.t.children.retain(|c| *c != id);
            p.t.children.insert(0, id);
            if let Kind::Group(g) = &mut p.kind {
                g.dirty = true;
            }
        }
    }

    /// Shows or hides a component and its subtree.
    pub fn set_visible(&mut self, id: NodeId, visible: bool) {
        if let Some(n) = self.node_mut(id) {
            n.visible = visible;
        }
    }

    /// Enables or disables a component (buttons pass it to their parts).
    pub fn set_enabled(&mut self, id: NodeId, enabled: bool) {
        let parts = match self.node(id).map(|n| &n.kind) {
            Some(Kind::Button { frame, label }) => vec![*frame, *label],
            _ => Vec::new(),
        };
        for part in parts.into_iter().chain([id]) {
            if let Some(n) = self.node_mut(part) {
                n.enabled = enabled;
            }
        }
    }

    /// Makes a component (not) receive the mouse.
    pub fn set_focusable(&mut self, id: NodeId, focusable: bool) {
        if let Some(n) = self.node_mut(id) {
            n.focusable = focusable;
        }
    }

    /// Excludes a child from its layout group.
    pub fn set_ignore_layout(&mut self, id: NodeId, ignore: bool) {
        if let Some(n) = self.node_mut(id) {
            n.ignore_layout = ignore;
        }
    }

    /// Sets all five background colours (buttons: of their frame).
    pub fn set_color(&mut self, id: NodeId, color: Color) {
        let target = match self.node(id).map(|n| &n.kind) {
            Some(Kind::Button { frame, .. }) => *frame,
            _ => id,
        };
        if let Some(n) = self.node_mut(target) {
            n.colors = [color; 5];
            n.blended = color;
        }
    }

    /// Sets the tooltip text.
    pub fn set_tooltip(&mut self, id: NodeId, tooltip: Option<String>) {
        if let Some(n) = self.node_mut(id) {
            n.tooltip = tooltip;
        }
    }

    /// Keeps the size when the parent resizes.
    pub fn set_fixed_size(&mut self, id: NodeId, fixed: bool) {
        if let Some(n) = self.node_mut(id) {
            n.t.fixed = fixed;
        }
    }

    /// Changes the anchor and pivot.
    pub fn set_anchor(&mut self, id: NodeId, anchor: Anchor, pivot: Anchor) {
        if let Some(n) = self.node_mut(id) {
            n.t.anchor = anchor;
            n.t.pivot = pivot;
        }
    }

    /// Changes the relative offset.
    pub fn set_rel_offset(&mut self, id: NodeId, offset: [f32; 2]) {
        if let Some(n) = self.node_mut(id) {
            n.t.offsets.relative = offset;
        }
    }

    /// Changes the absolute offset.
    pub fn set_offset(&mut self, id: NodeId, offset: [i32; 2]) {
        if let Some(n) = self.node_mut(id) {
            n.t.offsets.absolute = offset;
        }
    }

    /// The component's screen rectangle.
    pub fn rect(&self, id: NodeId) -> Rect {
        self.node(id).map(|n| n.t.rect).unwrap_or_default()
    }

    /// Measured width of a text block's (or label's) laid-out text, scaled.
    pub fn text_width(&self, id: NodeId) -> f32 {
        match self.node(self.label_of(id)).map(|n| &n.kind) {
            Some(Kind::Text(block)) => block.layout.as_ref().map_or(0.0, |l| l.size[0] * l.scale),
            _ => 0.0,
        }
    }

    /// True while the component is visible.
    pub fn is_visible(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.visible)
    }

    // ---- input and update ------------------------------------------------

    /// Records an input event for the next update.
    pub fn input(&mut self, event: &InputEvent) {
        match event {
            InputEvent::PointerMoved(p) => self.mouse.pos = *p,
            InputEvent::Button {
                button: MouseButton::Left,
                pressed,
            } => {
                if *pressed {
                    self.mouse.down = true;
                    self.mouse.held = true;
                } else {
                    self.mouse.held = false;
                    self.mouse.clicked = true;
                }
            }
            InputEvent::Button {
                button: MouseButton::Right,
                pressed,
            } => self.mouse.right_held = *pressed,
            InputEvent::Focused(false) => self.mouse.held = false,
            _ => {}
        }
    }

    fn build_update_list(&mut self) {
        self.update_list.clear();
        let roots = self.roots.clone();
        for root in roots {
            self.push_visible(root);
        }
    }

    fn push_visible(&mut self, id: NodeId) {
        let Some(node) = self.node(id) else { return };
        if !node.visible {
            return;
        }
        let children = node.t.children.clone();
        self.update_list.push(id);
        for child in children {
            self.push_visible(child);
        }
    }

    fn hit(&self, id: NodeId) -> bool {
        self.node(id)
            .is_some_and(|n| n.focusable && n.t.rect.contains(self.mouse.pos))
    }

    /// The mouse-on rule (`gui-layout.md` §6).
    fn find_mouse_on(&mut self) {
        let scan = || {
            self.update_list
                .iter()
                .rev()
                .copied()
                .find(|id| self.hit(*id))
        };
        if self.mouse.held || self.mouse.clicked {
            match self.mouse_on {
                Some(_) => {}
                None if !self.mouse.right_held => {
                    self.mouse_on = scan();
                }
                None => {}
            }
        } else {
            self.mouse_on = scan();
        }
    }

    /// True if `id` is the mouse-on component or one of its ancestors.
    pub fn mouse_is_on(&self, id: NodeId) -> bool {
        let mut cur = self.mouse_on;
        while let Some(c) = cur {
            if c == id {
                return true;
            }
            cur = self.node(c).and_then(|n| n.t.parent);
        }
        false
    }

    fn set_state(&mut self, id: NodeId, state: State) {
        let Some(n) = self.node_mut(id) else { return };
        if n.state == state {
            return;
        }
        n.prev_state = n.state;
        n.state = state;
        if let Some(style) = &n.style {
            n.sprite_timer = style.sprite_fade_time;
            n.color_timer = style.color_fade_time;
        }
    }

    /// Runs one GUI update: layout, mouse-on, component updates. Returns
    /// the events of this update.
    pub fn update(&mut self, dt: f32) -> Vec<UiEvent> {
        self.recompute();
        self.build_update_list();
        self.find_mouse_on();
        let list = self.update_list.clone();
        for id in list {
            self.update_node(id, dt);
        }
        self.mouse.down = false;
        self.mouse.clicked = false;
        std::mem::take(&mut self.events)
    }

    /// Sounds requested since the last call.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        std::mem::take(&mut self.sounds)
    }

    fn update_node(&mut self, id: NodeId, dt: f32) {
        if let Some(n) = self.node_mut(id) {
            n.sprite_timer = (n.sprite_timer - dt).max(0.0);
            n.color_timer = (n.color_timer - dt).max(0.0);
        }
        let Some(node) = self.node(id) else { return };
        if let Kind::Button { frame, label } = node.kind {
            let inside = node.t.rect.contains(self.mouse.pos);
            let (enabled, focusable, selected) = (node.enabled, node.focusable, node.selected);
            let state = if inside && enabled && focusable && self.mouse_is_on(id) {
                if self.mouse.held {
                    State::Pressed
                } else if self.mouse.clicked {
                    self.events.push(UiEvent::Clicked(id));
                    self.sounds.push(UiSound::Select);
                    State::Selected
                } else if selected {
                    State::HoverSelected
                } else {
                    State::Hover
                }
            } else if selected {
                State::Selected
            } else {
                State::None
            };
            self.set_state(id, state);
            // Buttons push their state to their direct children.
            let children = self
                .node(id)
                .map(|n| n.t.children.clone())
                .unwrap_or_default();
            for child in children.into_iter().chain([frame, label]) {
                self.set_state(child, state);
            }
        }
    }

    // ---- drawing ---------------------------------------------------------

    /// Draws every visible component in update-list order, then the
    /// tooltip of the mouse-on component.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        let ids = self.update_list.clone();
        for id in ids {
            self.draw_node(id, list);
        }
        self.draw_tooltip(list);
    }

    fn target_color(n: &Node) -> Color {
        let [normal, hover, selected, pressed, disabled] = n.colors;
        if !n.enabled && !matches!(n.kind, Kind::Group(_)) {
            return disabled;
        }
        match n.state {
            State::Hover | State::HoverSelected => hover,
            State::Pressed => pressed,
            State::Selected => selected,
            State::None => normal,
        }
    }

    fn draw_node(&mut self, id: NodeId, list: &mut UiDrawList) {
        let language = self.res.language.clone();
        let slice_scale = self.scale.slice_scale;
        let parent_state = self
            .node(id)
            .and_then(|n| n.t.parent)
            .and_then(|p| self.node(p))
            .map(|p| p.state);
        let Some(node) = self.node_mut(id) else {
            return;
        };
        // Blend toward the state's colour (`gui-layout.md` §4.4).
        let target = Self::target_color(node);
        let fade = node.style.as_ref().map_or(0.0, |s| s.color_fade_time);
        node.blended = if fade > 0.0 {
            let curve = node
                .style
                .as_ref()
                .map(|s| s.color_transition)
                .unwrap_or_default();
            let a = (1.0 - curve.apply(node.color_timer) / fade).clamp(0.0, 1.0);
            node.blended.lerp(target, a)
        } else {
            target
        };
        let rect = node.t.rect;
        let blended = node.blended;
        let style = node.style.clone();
        let kind = node.kind.clone();
        let state = node.state;
        let selected = node.selected;
        let outline = node.outline;
        match kind {
            Kind::Group(_) | Kind::Button { .. } => {}
            Kind::Image => {
                // Images copy their parent's state and draw only that
                // state's sprites (`gui-layout.md` §10.2).
                let state = parent_state.unwrap_or(state);
                if let Some(n) = self.node_mut(id) {
                    n.state = state;
                }
                let color = self
                    .node(id)
                    .map_or(blended, Self::target_color)
                    .with_own_alpha();
                if let Some(style) = style {
                    for sprite in style.sprites_for(state) {
                        paint::draw_ui_sprite(
                            list,
                            sprite,
                            rect,
                            color,
                            &language,
                            slice_scale,
                            &mut self.textures,
                        );
                    }
                }
            }
            Kind::Frame => {
                let has_any = style.as_ref().is_some_and(|s| !s.sprites.is_empty());
                if !has_any && blended.a > 0 {
                    list.rect(rect.to_f32(), blended.with_own_alpha().to_f32());
                }
                self.draw_base(
                    id,
                    list,
                    rect,
                    blended,
                    style.as_deref(),
                    state,
                    selected,
                    &language,
                );
                paint::outline(list, rect, outline, 0);
            }
            Kind::Text(block) => {
                self.draw_base(
                    id,
                    list,
                    rect,
                    blended,
                    style.as_deref(),
                    state,
                    selected,
                    &language,
                );
                self.draw_text(id, &block, rect, list);
            }
        }
    }

    /// The base component's background and style sprites
    /// (`gui-layout.md` §4.5).
    #[allow(clippy::too_many_arguments)]
    fn draw_base(
        &mut self,
        id: NodeId,
        list: &mut UiDrawList,
        rect: Rect,
        blended: Color,
        style: Option<&ComponentStyle>,
        state: State,
        selected: bool,
        language: &str,
    ) {
        if blended.a == 0 {
            return;
        }
        let Some(style) = style else {
            list.rect(rect.to_f32(), blended.with_own_alpha().to_f32());
            return;
        };
        let slice_scale = self.scale.slice_scale;
        let mut current = state;
        if !style.has_sprites_for(current) {
            current = match style.fallback {
                Fallback::State(s) => s,
                Fallback::Toggle if selected => State::Selected,
                Fallback::Toggle | Fallback::Unset => State::None,
            };
        }
        let (timer, prev) = self
            .node(id)
            .map_or((0.0, State::None), |n| (n.sprite_timer, n.prev_state));
        let fade = style.sprite_fade_time;
        if fade > 0.0 && timer > 0.0 && prev != current {
            let prev_color = {
                let [normal, hover, sel, pressed, _] =
                    self.node(id).map_or([blended; 5], |n| n.colors);
                match prev {
                    State::Hover | State::HoverSelected => hover,
                    State::Pressed => pressed,
                    State::Selected => sel,
                    State::None => normal,
                }
            };
            let current_fades_in = style.sprites_for(current).any(|s| s.crossfade_in);
            for sprite in style.sprites_for(prev) {
                if sprite.crossfade_out || current_fades_in {
                    let m = (sprite.transition.apply(timer) / fade).clamp(0.0, 1.0);
                    paint::draw_ui_sprite(
                        list,
                        sprite,
                        rect,
                        prev_color.mul_alpha(m),
                        language,
                        slice_scale,
                        &mut self.textures,
                    );
                }
            }
            let prev_fades_out = style.sprites_for(prev).any(|s| s.crossfade_out);
            for sprite in style.sprites_for(current) {
                let m = if sprite.crossfade_in || prev_fades_out {
                    (1.0 - sprite.transition.apply(timer) / fade).clamp(0.0, 1.0)
                } else {
                    f32::from(blended.a) / 255.0
                };
                paint::draw_ui_sprite(
                    list,
                    sprite,
                    rect,
                    blended.mul_alpha(m),
                    language,
                    slice_scale,
                    &mut self.textures,
                );
            }
        } else {
            let m = f32::from(blended.a) / 255.0;
            for sprite in style.sprites_for(current) {
                paint::draw_ui_sprite(
                    list,
                    sprite,
                    rect,
                    blended.mul_alpha(m),
                    language,
                    slice_scale,
                    &mut self.textures,
                );
            }
        }
    }

    fn draw_text(&mut self, id: NodeId, block: &TextBlock, rect: Rect, list: &mut UiDrawList) {
        let Some(layout) = &block.layout else { return };
        let Some(node) = self.node(id) else { return };
        let [normal, hover, pressed, selected, disabled, hover_selected] = block.colors;
        let color = if !node.enabled {
            disabled
        } else {
            match node.state {
                State::Hover => hover,
                State::Pressed => pressed,
                State::Selected => selected,
                State::HoverSelected => hover_selected,
                State::None => normal,
            }
        };
        let color = color.with_own_alpha();
        if color.a == 0 {
            return;
        }
        let Some(font) = self.font(block.font) else {
            return;
        };
        let [pl, _, pr, _] = block.params.padding;
        let clip = layout.overflow.then(|| {
            [
                rect.x as f32 + pl,
                rect.y as f32,
                (rect.w as f32 - pl - pr).max(0.0),
                rect.h as f32,
            ]
        });
        if clip.is_some() {
            list.clip(clip);
        }
        list.cmds.push(DrawCmd::Text {
            font,
            text: layout.wrapped.clone(),
            origin: [
                (rect.x as f32 + layout.offset[0]).trunc(),
                (rect.y as f32 + layout.offset[1]).trunc(),
            ],
            color: color.to_f32(),
            scale: layout.scale,
            align: layout.line_align,
        });
        if clip.is_some() {
            list.clip(None);
        }
    }

    fn draw_tooltip(&mut self, list: &mut UiDrawList) {
        let Some(id) = self.mouse_on else { return };
        let Some(tip) = self.node(id).and_then(|n| n.tooltip.clone()) else {
            return;
        };
        if tip.trim().is_empty() {
            return;
        }
        let target = self.rect(id);
        let Some(style) = self.res.styles.style("GUIToolTip").cloned() else {
            return;
        };
        let Some(font) = self.font("SmallFont") else {
            return;
        };
        let width = scale_i(400, self.scale.scale) as f32;
        let [pl, pt, pr, pb] = style.padding;
        let Ok(wrapped) = self.text.wrap(&font, &tip, width - pl - pr) else {
            return;
        };
        let Ok((tw, th)) = self.text.measure(&font, &wrapped) else {
            return;
        };
        // Matches original behaviour: left/top padding counts twice.
        let size = [(tw + 2.0 * pl + pr) as i32, (th + 2.0 * pt + pb) as i32];
        let (sw, sh) = (self.screen.0 as i32, self.screen.1 as i32);
        let below_center = [target.x + target.w / 2, target.bottom()];
        let mut pos = below_center;
        let mut right_side = false;
        if pos[0] + size[0] > sw - 10 {
            pos = [target.x - size[0], target.bottom()];
            right_side = true;
        }
        if pos[1] + size[1] > sh - 10 {
            pos[1] = target.y - size[1];
            if !right_side {
                pos[0] = below_center[0];
            }
        }
        let rect = Rect::new(pos[0], pos[1], size[0], size[1]);
        let language = self.res.language.clone();
        let slice_scale = self.scale.slice_scale;
        for sprite in style.sprites_for(State::None) {
            paint::draw_ui_sprite(
                list,
                sprite,
                rect,
                style.color.with_own_alpha(),
                &language,
                slice_scale,
                &mut self.textures,
            );
        }
        list.cmds.push(DrawCmd::Text {
            font,
            text: wrapped,
            origin: [(rect.x as f32 + pl).trunc(), (rect.y as f32 + pt).trunc()],
            color: style.text_color.with_own_alpha().to_f32(),
            scale: 1.0,
            align: abyssal_font::LineAlign::Left,
        });
    }
}

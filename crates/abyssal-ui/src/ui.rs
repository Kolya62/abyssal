// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The component tree: rect transforms, layout groups, component types,
//! states, the update list, the mouse-on rule and drawing.
//! Rules: `docs/specs/gui-layout.md` §2–§7, §10.

mod bitmap;
mod checks;
mod context_menu;
mod cursor;
mod list_box;
mod progress;
mod text_box;
mod tree;

pub use context_menu::MenuOption;
pub use list_box::{DragMode, SelectMode};
pub use text_box::{Clipboard, MemoryClipboard};

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_font::{FontDef, GuiScale, ResolvedFont, TextRenderer};

use crate::color::Color;
use crate::draw::{DrawCmd, UiDrawList};
use crate::input::{InputEvent, Key, Modifiers, MouseButton};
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
    /// Colour ranges of rich text.
    rich: Vec<text::RichRange>,
    /// Horizontal text position shift (text boxes keep the caret visible).
    shift: f32,
    /// Strikethrough: thickness and how far it extends past both ends.
    strike: Option<(f32, f32)>,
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
    /// An image: the style's sprites, or a given sprite.
    Image(Option<Box<(crate::style::SpriteDef, ScaleMode)>>),
    Text(Box<TextBlock>),
    Button {
        frame: NodeId,
        label: NodeId,
    },
    Group(Group),
    TickBox {
        boxed: NodeId,
        label: NodeId,
    },
    Scroll(Box<ScrollBar>),
    List(Box<ListBox>),
    Drop(Box<DropDown>),
    /// A text box (`host-server-menu.md` §8.1).
    TextBox(Box<text_box::TextBox>),
    /// The caret and selection layer of a text box (its owner).
    Caret(NodeId),
    /// A one-bit bitmap (QR code).
    Bitmap(Box<bitmap::Bitmap>),
    /// The outline a list draws at a hidden dragged item's slot (its list).
    DragSlot(NodeId),
}

/// A scroll bar or slider (`gui-layout.md` §10.6).
#[derive(Debug, Clone)]
struct ScrollBar {
    track: NodeId,
    bar: NodeId,
    /// Stored position 0–1 (unrounded).
    value: f32,
    /// Bar length as a fraction of the track.
    bar_size: f32,
    /// Step of the reported value (0 = none).
    step: f32,
    horizontal: bool,
    dragging: bool,
}

impl ScrollBar {
    fn reported(&self) -> f32 {
        if self.step > 0.0 {
            (self.value / self.step).round_ties_even() * self.step
        } else {
            self.value
        }
    }
}

/// A list box (`gui-layout.md` §10.7).
#[derive(Debug, Clone)]
struct ListBox {
    background: NodeId,
    content: NodeId,
    scrollbar: NodeId,
    spacing: i32,
    /// Selected items in selection order; the first is "the" selected
    /// item (`gui-layout.md` §10.7.1).
    selection: Vec<NodeId>,
    selectable: bool,
    /// Drag state and settings (`gui-layout.md` §10.7.2).
    drag: list_box::ListDrag,
    /// Length of the visible content area along the axis.
    content_len: i32,
    /// Unclamped bar size (content / total).
    unclamped: f32,
    /// The scroll bar is never shown.
    bar_hidden: bool,
    /// The scroll bar is shown even when nothing scrolls (auto-hide off;
    /// disabled then).
    bar_always: bool,
    /// Padding set by code instead of the style's (left, top, right,
    /// bottom).
    padding: Option<[i32; 4]>,
}

/// A dropdown (`gui-layout.md` §10.8).
#[derive(Debug, Clone)]
struct DropDown {
    button: NodeId,
    list: NodeId,
    items: Vec<NodeId>,
    selected: Option<usize>,
    dropped: bool,
    /// List width as a multiple of the dropdown's, and the element count
    /// its height is made for (`None`: the item count).
    list_size: (f32, Option<usize>),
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
    /// The tooltip is rich text (`‖…‖` tags parsed); plain otherwise.
    tooltip_rich: bool,
    /// The canvas: its rectangle is the whole screen, but its children's
    /// relative sizes refer to the UI rectangle (`gui-layout.md` §2.1).
    canvas: bool,
    /// Drawn and hit-tested after everything else (open dropdown lists).
    overlay: bool,
    /// Clip rectangle from enclosing list boxes, set each update.
    clip: Option<Rect>,
    /// Remaining flash time (`gui-layout.md` §4.5).
    flash: f32,
    /// Total flash time.
    flash_duration: f32,
    /// Flash colour.
    flash_color: Color,
    /// Non-sliced style sprites are drawn mirrored horizontally.
    flip_h: bool,
    flip_v: bool,
    /// How far a given image is turned about its upright middle: 1 the front, −1 the back.
    turn: f32,
    /// Sound of a button click.
    click_sound: Option<UiSound>,
    /// The mouse finds it only inside of its parent, though it is drawn beyond it.
    mouse_in_parent: bool,
    /// It opens over its page: what lies under it is not to be clicked (layout tests).
    own_page: bool,
    /// Children are clipped to this component's rectangle (and only hit
    /// inside it).
    clip_children: bool,
}

/// Something that happened in an update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiEvent {
    /// A button was clicked (released over it).
    Clicked(NodeId),
    /// A tick box was toggled to the given state.
    Toggled(NodeId, bool),
    /// A slider or scroll bar moved to the given (stepped) value.
    Moved(NodeId, f32),
    /// A dropdown or list box entry was chosen (index).
    Chosen(NodeId, usize),
    /// A text box's text changed by user input.
    TextChanged(NodeId),
    /// A text box lost keyboard focus.
    FocusLost(NodeId),
    /// Enter was pressed in a focused text box.
    Submitted(NodeId),
    /// A list box's selection changed by user input.
    SelectionChanged(NodeId),
    /// A drag in a list box ended (released), whether or not items moved.
    Reordered(NodeId),
    /// The primary button was released; the mouse-on component, and
    /// whether it was a double click (`gui-layout.md` §6).
    MouseClicked {
        /// The mouse-on component.
        on: Option<NodeId>,
        /// Second click within 0.4 s close to the first.
        double: bool,
    },
    /// The secondary button was released over this mouse-on component.
    SecondaryClicked(Option<NodeId>),
    /// An option of a context menu was chosen (menu, option index).
    MenuChosen(NodeId, usize),
    /// An option of the menu beside an option of a context menu was chosen
    /// (the first menu, its option, the option beside it).
    SubMenuChosen(NodeId, usize, usize),
}

/// UI sound types (`gui-layout.md` §12, `audio.md` §4.3: the
/// `guisoundtype` values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSound {
    /// Button click, drag start.
    Select,
    /// Tick box.
    TickBox,
    /// Decrease buttons.
    Decrease,
    /// Increase buttons.
    Increase,
    /// HUD messages.
    UiMessage,
    /// Chat messages.
    ChatMessage,
    /// Radio messages.
    RadioMessage,
    /// Messages of the dead.
    DeadMessage,
    /// Picking up an item.
    PickItem,
    /// Picking up failed, invalid input.
    PickItemFail,
    /// Dropping an item.
    DropItem,
    /// Popups.
    PopupMenu,
    /// Machine switches.
    UiSwitch,
    /// Purchases.
    ConfirmTransaction,
    /// Store cart.
    Cart,
}

impl UiSound {
    /// The `guisoundtype` value.
    pub fn type_name(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::TickBox => "TickBox",
            Self::Decrease => "Decrease",
            Self::Increase => "Increase",
            Self::UiMessage => "UIMessage",
            Self::ChatMessage => "ChatMessage",
            Self::RadioMessage => "RadioMessage",
            Self::DeadMessage => "DeadMessage",
            Self::PickItem => "PickItem",
            Self::PickItemFail => "PickItemFail",
            Self::DropItem => "DropItem",
            Self::PopupMenu => "PopupMenu",
            Self::UiSwitch => "UISwitch",
            Self::ConfirmTransaction => "ConfirmTransaction",
            Self::Cart => "Cart",
        }
    }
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
    /// Wheel movement since the last update, in notches.
    wheel: f32,
    /// Pointer position at the previous update.
    last_pos: [f32; 2],
    /// Secondary button released since the last update.
    right_clicked: bool,
    /// Position of the last primary press (double clicks).
    press_pos: [f32; 2],
    /// GUI time of the last click that can start a double click.
    last_click: Option<f64>,
    /// The pointer is inside the window (the cursor is drawn).
    inside: bool,
}

/// Where a tooltip box goes relative to its target (`gui-layout.md` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooltipPlacement {
    /// Top-left at the target's bottom-centre (the default form).
    BelowCenter,
    /// Top-left at the target's bottom-right corner (inventory slots,
    /// `inventory-hud.md` §9.1).
    BottomRight,
    /// This point of the tool tip at that point of the target.
    At(Anchor, Anchor),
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
    /// The text box with keyboard focus (`host-server-menu.md` §8.1).
    focus: Option<NodeId>,
    /// Key presses (and repeats) since the last update.
    keys: Vec<Key>,
    /// The key presses the last update saw.
    last_keys: Vec<Key>,
    /// Text typed since the last update.
    typed: Vec<String>,
    /// Modifier keys held.
    mods: Modifiers,
    /// System clipboard (or an in-memory one).
    clipboard: Box<dyn Clipboard>,
    /// Seconds since the GUI was created (double-click timing).
    time: f64,
    /// The open context menu (`gui-layout.md` §10.12).
    context_menu: Option<context_menu::Menu>,
    /// Components drawn by the owner (machine meters, graphs).
    custom: abyssal_core::collections::HashSet<NodeId>,
    /// Components that are not fully there, with everything in them.
    fades: HashMap<NodeId, f32>,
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
            fonts: HashMap::default(),
            text: TextRenderer::measuring()?,
            textures: TextureSizes::default(),
            mouse: Mouse::default(),
            mouse_on: None,
            update_list: Vec::new(),
            events: Vec::new(),
            sounds: Vec::new(),
            focus: None,
            keys: Vec::new(),
            last_keys: Vec::new(),
            typed: Vec::new(),
            mods: Modifiers::default(),
            clipboard: Box::new(MemoryClipboard::default()),
            time: 0.0,
            context_menu: None,
            custom: abyssal_core::collections::HashSet::default(),
            fades: HashMap::default(),
        })
    }

    /// Removes every component (screens rebuild after a resolution or
    /// language change). Keeps fonts and texture sizes.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.roots.clear();
        self.update_list.clear();
        self.mouse_on = None;
        self.focus = None;
        self.context_menu = None;
        self.custom.clear();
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
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::TickBox { .. }) => self.layout_tick_box(id),
            Some(Kind::Scroll(_)) => self.layout_scroll(id),
            Some(Kind::List(_)) => self.layout_list(id),
            Some(Kind::Drop(_)) => self.layout_drop_down(id),
            _ => {}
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
            tooltip_rich: false,
            canvas: false,
            overlay: false,
            clip: None,
            flash: 0.0,
            flash_duration: 0.0,
            flash_color: Color::TRANSPARENT,
            flip_h: false,
            flip_v: false,
            turn: 1.0,
            click_sound: Some(UiSound::Select),
            mouse_in_parent: false,
            own_page: false,
            clip_children: false,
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

    /// A frame with the style of a part of another style, such as the
    /// visible frame of a message box.
    pub fn frame_part(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        style: &str,
        part: &str,
    ) -> NodeId {
        let id = self.add(parent, layout, Kind::Frame);
        let whole = self.res.styles.style(style).cloned();
        let style = self
            .child_style(whole.as_ref(), part)
            .or_else(|| self.style_for(StyleRef::Default, "GUIFrame"));
        self.apply_style(id, style);
        id
    }

    /// An image showing a style's sprites (`gui-layout.md` §10.2).
    pub fn image(&mut self, parent: Option<NodeId>, layout: Layout, style: StyleRef<'_>) -> NodeId {
        let id = self.add(parent, layout, Kind::Image(None));
        if let Some(n) = self.node_mut(id) {
            // Unstyled images are white.
            n.colors = [Color::WHITE; 5];
            n.blended = Color::WHITE;
        }
        let style = self.style_for(style, "GUIImage");
        self.apply_style(id, style);
        id
    }

    /// An image showing a given sprite, scaled by `mode`
    /// (`gui-layout.md` §10.2).
    pub fn image_sprite(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        sprite: crate::style::SpriteDef,
        mode: ScaleMode,
    ) -> NodeId {
        let id = self.add(parent, layout, Kind::Image(Some(Box::new((sprite, mode)))));
        if let Some(n) = self.node_mut(id) {
            n.colors = [Color::WHITE; 5];
            n.blended = Color::WHITE;
        }
        id
    }

    /// Sets the spacing between list items.
    pub fn set_list_spacing(&mut self, id: NodeId, spacing: i32) {
        if let Some(Node {
            kind: Kind::List(l),
            ..
        }) = self.node_mut(id)
        {
            l.spacing = spacing;
        }
    }

    /// Scrolls a list box to a position 0–1.
    pub fn set_list_scroll(&mut self, id: NodeId, value: f32) {
        let bar = match self.node(id).map(|n| &n.kind) {
            Some(Kind::List(l)) => l.scrollbar,
            _ => return,
        };
        self.set_scroll_value(bar, value);
    }

    /// Scroll position of a list box and the hidden length in pixels.
    pub fn list_scroll(&self, id: NodeId) -> (f32, i32) {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::List(l)) => {
                let total = if l.unclamped > 0.0 {
                    (l.content_len as f32 / l.unclamped) as i32
                } else {
                    0
                };
                (
                    self.scroll_value(l.scrollbar),
                    (total - l.content_len).max(0),
                )
            }
            _ => (0.0, 0),
        }
    }

    /// Hides a list box's scroll bar for good (credits).
    pub fn hide_list_scroll_bar(&mut self, id: NodeId) {
        if let Some(Node {
            kind: Kind::List(l),
            ..
        }) = self.node_mut(id)
        {
            l.bar_hidden = true;
        }
    }

    /// Overrides a list box's padding (left, top, right, bottom).
    pub fn set_list_padding(&mut self, id: NodeId, padding: [i32; 4]) {
        if let Some(Node {
            kind: Kind::List(l),
            ..
        }) = self.node_mut(id)
        {
            l.padding = Some(padding);
        }
        self.layout_list(id);
    }

    /// Keeps a list box's scroll bar visible when nothing scrolls
    /// (`gui-layout.md` §10.7 auto-hide off): the content area always
    /// leaves room for it.
    pub fn set_list_scroll_always(&mut self, id: NodeId, always: bool) {
        if let Some(Node {
            kind: Kind::List(l),
            ..
        }) = self.node_mut(id)
        {
            l.bar_always = always;
        }
        self.layout_list(id);
    }

    /// Replaces the sprite of an image made by [`Ui::image_sprite`]
    /// (`None`: draws nothing).
    pub fn set_image_sprite(&mut self, id: NodeId, sprite: Option<crate::style::SpriteDef>) {
        if let Some(n) = self.node_mut(id)
            && let Kind::Image(given) = &mut n.kind
        {
            let mode = given.as_ref().map_or(ScaleMode::SmallestExtent, |g| g.1);
            *given = sprite.map(|s| Box::new((s, mode)));
        }
    }

    /// A spacer at the start of a row, as wide as the left padding of the
    /// first text in `column`, so that the row lines up with the texts.
    pub fn indent_like_text(&mut self, row: NodeId, column: NodeId) {
        let left =
            self.children(column)
                .into_iter()
                .find_map(|c| match self.node(c).map(|n| &n.kind) {
                    Some(Kind::Text(b)) => Some(b.params.padding[0] as i32),
                    _ => None,
                });
        if let Some(w) = left.filter(|w| *w > 0) {
            self.custom(Some(row), Layout::abs(w, 1));
        }
    }

    /// Sets a text block's padding (left, top, right, bottom).
    pub fn set_text_padding(&mut self, id: NodeId, padding: [f32; 4]) {
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(id)
        {
            block.params.padding = padding;
        }
        self.relayout_text(id);
    }

    /// Selects a list box entry by index (no event).
    pub fn select_list_item(&mut self, id: NodeId, index: usize) {
        let content = self.list_content(id);
        let item = self
            .node(content)
            .and_then(|n| n.t.children.get(index).copied());
        if let Some(Node {
            kind: Kind::List(l),
            ..
        }) = self.node_mut(id)
        {
            l.selection = item.into_iter().collect();
        }
    }

    /// Whether a component is a button.
    pub(crate) fn is_button(&self, id: NodeId) -> bool {
        matches!(self.node(id).map(|n| &n.kind), Some(Kind::Button { .. }))
    }

    /// Sets a text block's text scale.
    pub fn set_text_scale(&mut self, id: NodeId, scale: f32) {
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(id)
        {
            block.scale = scale;
        }
        self.relayout_text(id);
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
            rich: Vec::new(),
            shift: 0.0,
            strike: None,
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

    /// Sets a text block's height to its measured (wrapped) text height
    /// and returns it.
    pub fn fit_text_height(&mut self, id: NodeId) -> i32 {
        self.relayout_text(id);
        let h = match self.node(id).map(|n| &n.kind) {
            Some(Kind::Text(block)) if !block.raw.is_empty() => block
                .layout
                .as_ref()
                .map_or(0, |l| (l.size[1] * l.scale) as i32),
            _ => 0,
        };
        self.set_absolute_height(id, h);
        h
    }

    /// Resizes a component to an absolute size (kept as a fraction of its
    /// parent afterwards, like the original's explicit resize).
    pub fn set_abs_size(&mut self, id: NodeId, size: [i32; 2]) {
        let parent = self.node(id).and_then(|n| n.t.parent);
        let (_, parent_size) = self.parent_frame(parent);
        if let Some(n) = self.node_mut(id) {
            let size = clamp_size(size, n.t.min, n.t.max);
            for axis in 0..2 {
                n.t.relative[axis] = if parent_size[axis] != 0 {
                    size[axis] as f32 / parent_size[axis] as f32
                } else {
                    0.0
                };
            }
            // A fixed-size component takes its size from `non_scaled`
            // alone; without this it kept its old size (console rows
            // stayed one line tall, `debug-console.md` §2.2).
            if n.t.fixed {
                n.t.non_scaled = size;
            }
        }
        self.compute(id);
        self.relayout_text(id);
    }

    /// Height of the style a component has (its `Size` table at this
    /// screen), if any.
    pub fn style_height(&self, name: &str) -> Option<i32> {
        self.res
            .styles
            .style(name)
            .and_then(|s| s.size_at(self.screen.0, self.screen.1).1)
            .map(|h| h as i32)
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
        let label = self.tick_box_label(id).unwrap_or_else(|| self.label_of(id));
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
        let source = if upper {
            block.raw.to_uppercase()
        } else {
            block.raw.clone()
        };
        let (plain, rich) = text::parse_rich(&source);
        params.text = plain;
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
            block.rich = rich;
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
        // `gui-layout.md` §10.4: a style without a `GUITextBlock` child gives
        // the label the default text-block colours and font, but none of its
        // state sprites (the original's switches show no hover backdrop).
        let label_style = match &style {
            Some(st) => st.child("GUITextBlock").cloned().map(Arc::new).or_else(|| {
                self.res.styles.style("GUITextBlock").map(|d| {
                    let mut d = (**d).clone();
                    d.sprites.clear();
                    Arc::new(d)
                })
            }),
            None => None,
        };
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
                rich: Vec::new(),
                shift: 0.0,
                strike: None,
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

    /// The component's enabled flag.
    pub fn is_enabled(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.enabled)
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

    /// Sets the five state colours (normal, hover, selected, pressed,
    /// disabled; buttons: of their frame).
    pub fn set_state_colors(&mut self, id: NodeId, colors: [Color; 5]) {
        let target = match self.node(id).map(|n| &n.kind) {
            Some(Kind::Button { frame, .. }) => *frame,
            _ => id,
        };
        if let Some(n) = self.node_mut(target) {
            n.colors = colors;
        }
    }

    /// Sets only the normal-state colour (the other states keep the
    /// style's colours).
    pub fn set_normal_color(&mut self, id: NodeId, color: Color) {
        if let Some(n) = self.node_mut(id) {
            n.colors[0] = color;
            if n.state == State::None {
                n.blended = color;
            }
        }
    }

    /// Sets a button's normal, hover and pressed colours (its frame's);
    /// selected and disabled keep the style's (`pause-menu.md` §6.3).
    pub fn set_button_colors(&mut self, id: NodeId, normal: Color, hover: Color, pressed: Color) {
        let target = match self.node(id).map(|n| &n.kind) {
            Some(Kind::Button { frame, .. }) => *frame,
            _ => id,
        };
        if let Some(n) = self.node_mut(target) {
            n.colors[0] = normal;
            n.colors[1] = hover;
            n.colors[3] = pressed;
            if n.state == State::None {
                n.blended = normal;
            }
        }
    }

    /// Draws a line through a text block's text (`campaign-setup.md` §4.4).
    pub fn set_strikethrough(&mut self, id: NodeId, strike: Option<(f32, f32)>) {
        let label = self.label_of(id);
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(label)
        {
            block.strike = strike;
        }
    }

    /// Whether the mouse finds a component only inside of its parent, though it is drawn beyond it.
    pub fn set_mouse_in_parent(&mut self, id: NodeId, only: bool) {
        if let Some(n) = self.node_mut(id) {
            n.mouse_in_parent = only;
        }
    }

    /// Tells the layout tests that a component opens over its page like a window.
    pub fn set_own_page(&mut self, id: NodeId) {
        if let Some(n) = self.node_mut(id) {
            n.own_page = true;
        }
    }

    /// Clips a component's children to its rectangle.
    pub fn set_clip_children(&mut self, id: NodeId, clip: bool) {
        if let Some(n) = self.node_mut(id) {
            n.clip_children = clip;
        }
    }

    /// True while the primary button is held on this button.
    pub fn is_pressed(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.state == State::Pressed)
    }

    /// Changes a text block's alignment.
    pub fn set_text_align(&mut self, id: NodeId, align: Alignment) {
        let label = self.label_of(id);
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(label)
        {
            block.params.align = align;
        }
        self.relayout_text(label);
    }

    /// Puts a component's children in a new order (sorting list rows).
    /// `order` must hold exactly the current children.
    pub fn set_children_order(&mut self, parent: NodeId, order: Vec<NodeId>) {
        let Some(n) = self.node_mut(parent) else {
            return;
        };
        let mut current = n.t.children.clone();
        let mut wanted = order.clone();
        current.sort();
        wanted.sort();
        if current == wanted {
            n.t.children = order;
            if let Kind::Group(g) = &mut n.kind {
                g.dirty = true;
            }
        }
    }

    /// Sets a text block's text cut to one line with `...` so it fits its
    /// inner width (`ui-style.md` §4.4); blank text becomes empty.
    pub fn set_text_truncated(&mut self, id: NodeId, text: &str) {
        let label = self.label_of(id);
        let Some(Node {
            kind: Kind::Text(block),
            t,
            ..
        }) = self.node(label)
        else {
            return;
        };
        if text.trim().is_empty() {
            self.set_text(id, "");
            return;
        }
        let inner = t.rect.w as f32 - block.params.padding[0] - block.params.padding[2];
        let (slot, scale) = (block.font, block.scale);
        let Some(font) = self.font(slot) else {
            self.set_text(id, text);
            return;
        };
        let mut width = self.text.measure(&font, "...").map_or(0.0, |m| m.0) * scale;
        let mut cut = None;
        for (i, c) in text.chars().enumerate() {
            let mut buf = [0; 4];
            width += self
                .text
                .measure(&font, c.encode_utf8(&mut buf))
                .map_or(0.0, |m| m.0)
                * scale;
            if width > inner {
                cut = Some(i);
                break;
            }
        }
        let shown = match cut {
            Some(i) => {
                let keep: String = text.chars().take(i.saturating_sub(2).max(1)).collect();
                format!("{keep}...")
            }
            None => text.to_owned(),
        };
        self.set_text(id, &shown);
    }

    /// Number of lines of a text block after wrapping.
    pub fn text_line_count(&self, id: NodeId) -> usize {
        match self.node(self.label_of(id)).map(|n| &n.kind) {
            Some(Kind::Text(block)) => block
                .layout
                .as_ref()
                .map_or(0, |l| l.wrapped.split('\n').count()),
            _ => 0,
        }
    }

    /// Sets the tooltip text, shown as written (a plain string: `‖…‖`
    /// tags stay visible, as in the original, `gui-layout.md` §7).
    pub fn set_tooltip(&mut self, id: NodeId, tooltip: Option<String>) {
        if let Some(n) = self.node_mut(id) {
            n.tooltip = tooltip;
            n.tooltip_rich = false;
        }
    }

    /// The colours of a component's states (a button: of its frame), as the
    /// style gave them or [`Self::set_color`] set them.
    pub fn state_colors(&self, id: NodeId) -> Option<[Color; 5]> {
        let target = match self.node(id).map(|n| &n.kind) {
            Some(Kind::Button { frame, .. }) => *frame,
            _ => id,
        };
        self.node(target).map(|n| n.colors)
    }

    /// Sets a rich-text tooltip (`texts.md` §4 tags parsed), for the places
    /// where the original builds the tooltip as rich text.
    pub fn set_rich_tooltip(&mut self, id: NodeId, tooltip: Option<String>) {
        if let Some(n) = self.node_mut(id) {
            n.tooltip = tooltip;
            n.tooltip_rich = true;
        }
    }

    /// Keeps the size when the parent resizes.
    pub fn set_fixed_size(&mut self, id: NodeId, fixed: bool) {
        if let Some(n) = self.node_mut(id) {
            n.t.fixed = fixed;
        }
    }

    /// Makes a list row as high as the `column` of wrapped texts in it, at
    /// least `min` px: minimum heights, so that the texts keep theirs when
    /// the row grows. Call it again after a layout pass, because a list gets
    /// narrower when its scroll bar appears.
    pub fn fit_text_column(&mut self, row: NodeId, column: NodeId, gap: i32, min: i32) {
        let mut total = 0;
        for id in self.children(column) {
            let text = matches!(self.node(id).map(|n| &n.kind), Some(Kind::Text(_)));
            if text {
                self.set_min_height(id, 0);
            }
            let h = if text {
                self.fit_text_height(id)
            } else {
                self.rect(id).h
            };
            self.set_min_height(id, h);
            total += h + gap;
        }
        self.set_min_height(row, total.max(min));
    }

    /// The height is `h` px whatever the parent's is.
    fn set_min_height(&mut self, id: NodeId, h: i32) {
        if let Some(n) = self.node_mut(id) {
            n.t.min[1] = h;
            n.t.relative[1] = 0.0;
        }
        self.compute(id);
    }

    /// Draws a component and its subtree after everything else, unclipped
    /// and first for the mouse, while its parent is drawn (like an open
    /// dropdown list, `gui-layout.md` §10.8; the New Game head selection
    /// list, `campaign-setup.md` §6.6).
    pub fn set_overlay(&mut self, id: NodeId, overlay: bool) {
        if let Some(n) = self.node_mut(id) {
            n.overlay = overlay;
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

    /// Changes the minimum and maximum size.
    pub fn set_limits(&mut self, id: NodeId, min: [i32; 2], max: [i32; 2]) {
        if let Some(n) = self.node_mut(id) {
            n.t.min = min;
            n.t.max = max;
        }
        self.compute(id);
    }

    /// Changes the screen-space offset (never mirrored).
    pub fn set_screen_offset(&mut self, id: NodeId, offset: [i32; 2]) {
        if let Some(n) = self.node_mut(id) {
            n.t.offsets.screen = offset;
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

    /// Measured size of a text block's (or label's) laid-out text, scaled.
    pub fn text_size(&self, id: NodeId) -> [f32; 2] {
        match self.node(self.label_of(id)).map(|n| &n.kind) {
            Some(Kind::Text(block)) => block
                .layout
                .as_ref()
                .map_or([0.0; 2], |l| [l.size[0] * l.scale, l.size[1] * l.scale]),
            _ => [0.0; 2],
        }
    }

    /// The button the mouse is on (the mouse-on component or its nearest
    /// button ancestor), as of the last update.
    pub fn hovered_button(&self) -> Option<NodeId> {
        let mut cur = self.mouse_on;
        while let Some(id) = cur {
            if matches!(self.node(id).map(|n| &n.kind), Some(Kind::Button { .. })) {
                return Some(id);
            }
            cur = self.node_parent(id);
        }
        None
    }

    /// The parent of a component.
    pub fn node_parent(&self, id: NodeId) -> Option<NodeId> {
        self.node(id).and_then(|n| n.t.parent)
    }

    /// The component's selected flag.
    pub fn is_selected(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.selected)
    }

    /// The mouse position while the pointer is inside the window (the
    /// cursor is drawn then).
    pub fn pointer(&self) -> Option<[f32; 2]> {
        self.mouse.inside.then_some(self.mouse.pos)
    }

    /// The mouse position in window pixels.
    pub fn mouse_pos(&self) -> [f32; 2] {
        self.mouse.pos
    }

    /// True while the component is visible.
    pub fn is_visible(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.visible)
    }

    // ---- input and update ------------------------------------------------

    /// The component this one lies in.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.node(id)?.t.parent
    }

    /// Records an input event for the next update.
    pub fn input(&mut self, event: &InputEvent) {
        match event {
            InputEvent::PointerMoved(p) => {
                self.mouse.pos = *p;
                self.mouse.inside = true;
            }
            InputEvent::PointerLeft => self.mouse.inside = false,
            InputEvent::Button {
                button: MouseButton::Left,
                pressed,
            } => {
                if *pressed {
                    self.mouse.down = true;
                    self.mouse.held = true;
                    self.mouse.press_pos = self.mouse.pos;
                } else {
                    // Pressed elsewhere (a box above this interface took
                    // it): no click here, wherever this one last saw the
                    // mouse.
                    self.mouse.clicked |= self.mouse.held;
                    self.mouse.held = false;
                }
            }
            InputEvent::Button {
                button: MouseButton::Right,
                pressed,
            } => {
                if !*pressed && self.mouse.right_held {
                    self.mouse.right_clicked = true;
                }
                self.mouse.right_held = *pressed;
            }
            InputEvent::Focused(false) => self.mouse.held = false,
            InputEvent::Wheel(lines) => self.mouse.wheel += *lines,
            InputEvent::Key {
                key, pressed: true, ..
            } => self.keys.push(key.clone()),
            InputEvent::Text(t) => self.typed.push(t.clone()),
            InputEvent::Modifiers(m) => self.mods = *m,
            _ => {}
        }
    }

    fn build_update_list(&mut self) {
        self.update_list.clear();
        let roots = self.roots.clone();
        let mut overlays = Vec::new();
        for root in roots {
            self.push_visible(root, None, &mut overlays, false);
        }
        // Open dropdown lists come last: drawn on top, first for the mouse.
        for overlay in overlays {
            self.push_visible(overlay, None, &mut Vec::new(), true);
        }
    }

    fn push_visible(
        &mut self,
        id: NodeId,
        clip: Option<Rect>,
        overlays: &mut Vec<NodeId>,
        as_overlay: bool,
    ) {
        let Some(node) = self.node(id) else { return };
        if !node.visible {
            return;
        }
        if node.overlay && !as_overlay {
            overlays.push(id);
            return;
        }
        let children = node.t.children.clone();
        let (content, dragged) = match &node.kind {
            Kind::List(l) => (Some(l.content), l.drag.floating()),
            _ => (None, None),
        };
        let hide_dragged = match &node.kind {
            Kind::List(l) => l.drag.hide,
            _ => false,
        };
        let child_clip = if node.clip_children {
            let r = node.t.rect;
            Some(clip.map_or(r, |c| c.intersect(r)))
        } else {
            clip
        };
        if let Some(n) = self.node_mut(id) {
            n.clip = clip;
        }
        self.update_list.push(id);
        let mut inner_clip = clip;
        for child in children {
            if Some(child) == content {
                // Items are clipped to the content area and skipped when
                // outside it (`gui-layout.md` §8, §10.7).
                let area = self.rect(child);
                let inner = clip.map_or(area, |c| c.intersect(area));
                inner_clip = Some(inner);
                if let Some(n) = self.node_mut(child) {
                    n.clip = Some(inner);
                }
                self.update_list.push(child);
                let items = self
                    .node(child)
                    .map(|n| n.t.children.clone())
                    .unwrap_or_default();
                for item in items {
                    // A dragged item that may leave the box is drawn
                    // unclipped after the items (§10.7.2).
                    if Some(item) == dragged {
                        continue;
                    }
                    let r = self.rect(item);
                    if r.bottom() >= area.y
                        && r.y <= area.bottom()
                        && r.right() >= area.x
                        && r.x <= area.right()
                    {
                        self.push_visible(item, Some(inner), overlays, false);
                    }
                }
            } else if matches!(self.node(child).map(|n| &n.kind), Some(Kind::DragSlot(_))) {
                if dragged.is_some() && hide_dragged {
                    if let Some(n) = self.node_mut(child) {
                        n.clip = inner_clip;
                    }
                    self.update_list.push(child);
                }
            } else {
                self.push_visible(child, child_clip, overlays, false);
            }
        }
        if let Some(item) = dragged {
            if hide_dragged {
                // The owner's job in the original: drawn above everything
                // in the page (`workshop-menu.md` §5.5).
                overlays.push(item);
            } else {
                self.push_visible(item, None, overlays, false);
            }
        }
    }

    /// The hit area: the rectangle, clamped to enclosing list boxes.
    fn hit_rect(&self, id: NodeId) -> Rect {
        let Some(n) = self.node(id) else {
            return Rect::default();
        };
        let r = n.clip.map_or(n.t.rect, |c| n.t.rect.intersect(c));
        // What is in a component that keeps the mouse inside of its parent does so, too.
        let kept = std::iter::successors(Some(id), |i| self.node_parent(*i))
            .filter(|i| self.node(*i).is_some_and(|n| n.mouse_in_parent))
            .filter_map(|i| self.node_parent(i));
        kept.fold(r, |r, p| r.intersect(self.rect(p)))
    }

    fn hit(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.focusable) && self.hit_rect(id).contains(self.mouse.pos)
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

    /// The mouse-on component (`gui-layout.md` §6), if any.
    pub fn mouse_on(&self) -> Option<NodeId> {
        self.mouse_on
    }

    /// True while the primary mouse button is held down.
    pub fn primary_held(&self) -> bool {
        self.mouse.held
    }

    /// A transparent component whose contents the owner draws
    /// ([`Ui::draw_layers`] calls back at its place in the draw order).
    /// Not focusable unless made so.
    pub fn custom(&mut self, parent: Option<NodeId>, layout: Layout) -> NodeId {
        let id = self.add(parent, layout, Kind::Frame);
        if let Some(n) = self.node_mut(id) {
            n.colors = [Color::TRANSPARENT; 5];
            n.blended = Color::TRANSPARENT;
            n.focusable = false;
        }
        self.custom.insert(id);
        id
    }

    /// The label text block of a tick box.
    pub fn tick_box_label(&self, id: NodeId) -> Option<NodeId> {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::TickBox { label, .. }) => Some(*label),
            _ => None,
        }
    }

    /// The box frame of a tick box.
    pub fn tick_box_box(&self, id: NodeId) -> Option<NodeId> {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::TickBox { boxed, .. }) => Some(*boxed),
            _ => None,
        }
    }

    /// Is a scroll bar's bar being dragged?
    pub fn scroll_dragging(&self, id: NodeId) -> bool {
        matches!(self.node(id).map(|n| &n.kind), Some(Kind::Scroll(s)) if s.dragging)
    }

    /// Scale of a text block (or a button's or tick box's label) after
    /// its last layout.
    pub fn text_scale(&self, id: NodeId) -> f32 {
        let label = self.tick_box_label(id).unwrap_or_else(|| self.label_of(id));
        match self.node(label).map(|n| &n.kind) {
            Some(Kind::Text(b)) => b.scale,
            _ => 1.0,
        }
    }

    /// Lays a text block (or a button's or tick box's label) out again at
    /// its current rectangle (auto-scaling starts over).
    pub fn refresh_text(&mut self, id: NodeId) {
        self.recompute();
        let label = self.tick_box_label(id).unwrap_or_else(|| self.label_of(id));
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(label)
        {
            block.scale = 1.0;
        }
        self.relayout_text(label);
    }

    /// Turns auto-scaling of a text block (or label) off, keeping its
    /// current scale (`machine-interfaces.md` §2.8 normalize).
    pub fn freeze_text_scale(&mut self, id: NodeId, scale: f32) {
        let label = self.tick_box_label(id).unwrap_or_else(|| self.label_of(id));
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(label)
        {
            block.params.auto_scale_horizontal = false;
            block.params.auto_scale_vertical = false;
            block.scale = scale;
        }
        self.relayout_text(label);
    }

    /// Gives several wrapped labels one scale: the largest up to `largest`
    /// at which every word of them is whole and every line has room.
    pub fn fit_words(&mut self, ids: &[NodeId], largest: f32) {
        const STEP: f32 = 0.05;
        const SMALLEST: f32 = 0.3;
        let mut scale = largest;
        loop {
            for &id in ids {
                self.freeze_text_scale(id, scale);
            }
            if scale - STEP < SMALLEST || ids.iter().all(|&id| self.words_fit(id)) {
                return;
            }
            scale -= STEP;
        }
    }

    /// Makes the letters of a wrapped text smaller, down to `smallest`, until
    /// none of its words is broken in two. Whether all lines have room is
    /// another matter ([`Self::cut_lines`]).
    pub fn keep_words(&mut self, id: NodeId, smallest: f32) {
        const STEP: f32 = 0.05;
        let mut scale = 1.0;
        while scale - STEP >= smallest && self.is_torn(id) {
            scale -= STEP;
            self.freeze_text_scale(id, scale);
        }
    }

    fn is_torn(&self, id: NodeId) -> bool {
        let block = self.node(id).and_then(|n| match &n.kind {
            Kind::Text(block) => Some(block),
            _ => None,
        });
        block.is_some_and(|b| {
            let torn = |l: &TextLayout| text::is_torn(&b.params.text, &l.wrapped);
            b.layout.as_ref().is_some_and(torn)
        })
    }

    /// The text of a label is whole inside its block.
    fn words_fit(&self, id: NodeId) -> bool {
        let id = self.tick_box_label(id).unwrap_or_else(|| self.label_of(id));
        let Some(node) = self.node(id) else {
            return true;
        };
        let Kind::Text(block) = &node.kind else {
            return true;
        };
        let Some(l) = &block.layout else { return true };
        let [left, top, right, bottom] = block.params.padding;
        let room = [
            node.t.rect.w as f32 - left - right,
            node.t.rect.h as f32 - top - bottom,
        ];
        let size = [l.size[0] * l.scale, l.size[1] * l.scale];
        !text::is_torn(&block.params.text, &l.wrapped)
            && size[0] <= room[0] + 1.0
            && size[1] <= room[1] + 1.0
    }

    /// Is a component currently in the update list (visible with all its
    /// ancestors)?
    pub fn in_update_list(&self, id: NodeId) -> bool {
        self.update_list.contains(&id)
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
        self.time += f64::from(dt);
        self.recompute();
        self.check_context_menu();
        self.build_update_list();
        self.find_mouse_on();
        if self.mouse.clicked {
            let double = self.double_click();
            self.events.push(UiEvent::MouseClicked {
                on: self.mouse_on,
                double,
            });
        }
        if self.mouse.right_clicked {
            self.events.push(UiEvent::SecondaryClicked(self.mouse_on));
        }
        let list = self.update_list.clone();
        for id in &list {
            self.update_node(*id, dt);
        }
        for id in list {
            if matches!(self.node(id).map(|n| &n.kind), Some(Kind::Drop(_))) {
                self.update_drop_down(id);
            }
        }
        self.context_menu_events();
        self.crossed_text_boxes();
        self.mouse.down = false;
        self.mouse.clicked = false;
        self.mouse.right_clicked = false;
        self.mouse.wheel = 0.0;
        self.mouse.last_pos = self.mouse.pos;
        self.last_keys = std::mem::take(&mut self.keys);
        self.typed.clear();
        std::mem::take(&mut self.events)
    }

    /// Queues a UI sound.
    pub fn push_sound(&mut self, sound: UiSound) {
        self.sounds.push(sound);
    }

    /// The children of a component, in order.
    pub fn children(&self, id: NodeId) -> Vec<NodeId> {
        self.node(id)
            .map(|n| n.t.children.clone())
            .unwrap_or_default()
    }

    /// Sounds requested since the last call.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        std::mem::take(&mut self.sounds)
    }

    fn update_node(&mut self, id: NodeId, dt: f32) {
        if let Some(n) = self.node_mut(id) {
            n.sprite_timer = (n.sprite_timer - dt).max(0.0);
            n.color_timer = (n.color_timer - dt).max(0.0);
            n.flash = (n.flash - dt).max(0.0);
        }
        let Some(node) = self.node(id) else { return };
        match &node.kind {
            Kind::TickBox { .. } => return self.update_tick_box(id),
            Kind::Scroll(_) => return self.update_scroll(id),
            Kind::List(_) => return self.update_list_box(id),
            // Dropdowns react to their parts' events after every other
            // update (below).
            Kind::Drop(_) => return,
            Kind::TextBox(_) => return self.update_text_box(id, dt),
            _ => {}
        }
        if let Kind::Button { frame, label } = node.kind {
            let inside = node.t.rect.contains(self.mouse.pos);
            let (enabled, focusable, selected) = (node.enabled, node.focusable, node.selected);
            let click_sound = node.click_sound;
            let state = if inside && enabled && focusable && self.mouse_is_on(id) {
                if self.mouse.held {
                    State::Pressed
                } else if self.mouse.clicked {
                    self.events.push(UiEvent::Clicked(id));
                    self.sounds.extend(click_sound);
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

    /// How much of a component and of what is in it can be seen: 0 nothing, 1 all of it. It keeps its
    /// place and takes clicks all the same.
    pub fn set_fade(&mut self, id: NodeId, alpha: f32) {
        if alpha >= 1.0 {
            self.fades.remove(&id);
        } else {
            self.fades.insert(id, alpha.max(0.0));
        }
    }

    /// [`Ui::set_fade`] of a component with what it is in.
    #[must_use]
    pub fn fade(&self, id: NodeId) -> f32 {
        if self.fades.is_empty() {
            return 1.0;
        }
        let up = |id: &NodeId| self.node(*id).and_then(|n| n.t.parent);
        std::iter::successors(Some(id), up)
            .filter_map(|id| self.fades.get(&id))
            .product()
    }

    /// Draws a component as far as it is there; `more` draws into it.
    fn draw_faded(
        &mut self,
        id: NodeId,
        list: &mut UiDrawList,
        more: &mut dyn FnMut(&mut Ui, NodeId, &mut UiDrawList),
    ) {
        let fade = self.fade(id);
        if fade <= 0.0 {
            return;
        }
        let from = list.cmds.len();
        self.draw_node(id, list);
        more(self, id, list);
        if fade < 1.0 {
            list.fade_from(from, fade);
        }
    }

    /// Draws every visible component in update-list order, then the
    /// tooltip of the mouse-on component.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        let ids = self.update_list.clone();
        let mut current: Option<Rect> = None;
        for id in ids {
            let clip = self.node(id).and_then(|n| n.clip);
            if clip != current {
                list.clip(clip.map(Rect::to_f32));
                current = clip;
            }
            self.draw_faded(id, list, &mut |_, _, _| {});
        }
        if current.is_some() {
            list.clip(None);
        }
        self.draw_tooltip(list);
        self.draw_cursor(list);
    }

    /// Draws every visible component like [`Ui::draw`] but without the
    /// tooltip and the cursor, calling `custom` after each component made
    /// with [`Ui::custom`] (with the clip of its place set).
    pub fn draw_layers(
        &mut self,
        list: &mut UiDrawList,
        custom: &mut dyn FnMut(&mut Ui, NodeId, &mut UiDrawList),
    ) {
        let ids = self.update_list.clone();
        let mut current: Option<Rect> = None;
        for id in ids {
            let clip = self.node(id).and_then(|n| n.clip);
            if clip != current {
                list.clip(clip.map(Rect::to_f32));
                current = clip;
            }
            if self.custom.contains(&id) {
                self.draw_faded(id, list, custom);
                // The callback may clip; restore this place's clip.
                list.clip(current.map(Rect::to_f32));
            } else {
                self.draw_faded(id, list, &mut |_, _, _| {});
            }
        }
        if current.is_some() {
            list.clip(None);
        }
    }

    /// Draws only the mouse-on component's tooltip.
    pub fn draw_tooltip_layer(&mut self, list: &mut UiDrawList) {
        self.draw_tooltip(list);
    }

    /// Draws only the cursor, for owners that draw more after their components.
    pub fn draw_cursor_layer(&mut self, list: &mut UiDrawList) {
        self.draw_cursor(list);
    }

    /// [`Ui::draw`] with a callback after each [`Ui::custom`] component
    /// (as [`Ui::draw_layers`]), then the tooltip and the cursor.
    pub fn draw_with(
        &mut self,
        list: &mut UiDrawList,
        custom: &mut dyn FnMut(&mut Ui, NodeId, &mut UiDrawList),
    ) {
        self.draw_layers(list, custom);
        self.draw_tooltip(list);
        self.draw_cursor(list);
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
        let flash =
            (node.flash > 0.0).then_some((node.flash, node.flash_duration, node.flash_color));
        match kind {
            Kind::Group(_)
            | Kind::Button { .. }
            | Kind::TickBox { .. }
            | Kind::Scroll(_)
            | Kind::List(_)
            | Kind::Drop(_) => {}
            Kind::Image(given) => {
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
                if let Some(given) = given {
                    let (sprite, mode) = *given;
                    if let Some(r) = paint::resolve(&sprite, &language, &mut self.textures) {
                        let (sw, sh) = (r.source.w as f32, r.source.h as f32);
                        let scale = if sw <= 0.0 || sh <= 0.0 {
                            1.0
                        } else {
                            match mode {
                                ScaleMode::None => 1.0,
                                ScaleMode::SmallestExtent => {
                                    (rect.w as f32 / sw).min(rect.h as f32 / sh)
                                }
                                ScaleMode::LargestExtent => {
                                    (rect.w as f32 / sw).max(rect.h as f32 / sh)
                                }
                            }
                        };
                        let clip = mode == ScaleMode::LargestExtent;
                        let outer = self.node(id).and_then(|n| n.clip);
                        if clip {
                            let area = outer.map_or(rect, |o| o.intersect(rect));
                            list.clip(Some(area.to_f32()));
                        }
                        let turn = self.node(id).map_or(1.0, |n| n.turn);
                        paint::turned(list, &r, rect, scale, turn, color);
                        if clip {
                            list.clip(outer.map(Rect::to_f32));
                        }
                    } else {
                        paint::missing(list, rect);
                    }
                } else if let Some(style) = style {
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
            Kind::TextBox(_) => {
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
            }
            Kind::Caret(owner) => self.draw_caret(owner, list),
            Kind::DragSlot(owner) => self.draw_drag_slot(owner, list),
            Kind::Bitmap(bitmap) => Self::draw_bitmap(&bitmap, rect, list),
        }
        if let Some((timer, duration, color)) = flash {
            self.draw_flash(list, rect, timer, duration, color);
        }
    }

    /// The flash of `gui-layout.md` §4.5: the `UIGlow` sprite pulsing in the
    /// flash colour.
    fn draw_flash(
        &mut self,
        list: &mut UiDrawList,
        rect: Rect,
        timer: f32,
        duration: f32,
        color: Color,
    ) {
        let cycles = duration.trunc().max(1.0);
        let cycle = duration / cycles;
        if cycle <= 0.0 {
            return;
        }
        let intensity = ((timer % cycle) / cycle * 0.8 * std::f32::consts::PI).sin();
        let color = color.mul_alpha(intensity.max(0.0));
        let language = self.res.language.clone();
        let slice_scale = self.scale.slice_scale;
        let styles = Arc::clone(&self.res.styles);
        match styles.sprite("UIGlow") {
            Some(sprite) => paint::draw_ui_sprite(
                list,
                sprite,
                rect,
                color,
                &language,
                slice_scale,
                &mut self.textures,
            ),
            None => list.rect(rect.to_f32(), color.with_own_alpha().to_f32()),
        }
    }

    /// Starts a flash (`gui-layout.md` §4.5); `None` = the named colour
    /// `Red`, for 1.5 s. A text box flashes its frame.
    pub fn flash(&mut self, id: NodeId, color: Option<Color>) {
        let target = match self.node(id).map(|n| &n.kind) {
            Some(Kind::TextBox(b)) => b.frame,
            _ => id,
        };
        let color = color
            .or_else(|| self.res.styles.color("Red"))
            .unwrap_or(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            });
        if let Some(n) = self.node_mut(target) {
            n.flash = 1.5;
            n.flash_duration = 1.5;
            n.flash_color = color;
        }
    }

    /// A flash of the component is still running (`gui-layout.md` §4.5).
    pub fn is_flashing(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.flash > 0.0)
    }

    /// Mirrors a component's non-sliced style sprites horizontally.
    pub fn set_flip_horizontal(&mut self, id: NodeId, flip: bool) {
        if let Some(n) = self.node_mut(id) {
            n.flip_h = flip;
        }
    }

    /// Turns a given image about its upright middle like a card: 1 is the front, 0 its edge,
    /// −1 the back, where it is mirrored.
    pub fn set_image_turn(&mut self, id: NodeId, turn: f32) {
        if let Some(n) = self.node_mut(id) {
            n.turn = turn.clamp(-1.0, 1.0);
        }
    }

    /// Mirrors a component's non-sliced style sprites vertically.
    pub fn set_flip_vertical(&mut self, id: NodeId, flip: bool) {
        if let Some(n) = self.node_mut(id) {
            n.flip_v = flip;
        }
    }

    /// The sound a button plays when clicked (default `Select`).
    pub fn set_click_sound(&mut self, id: NodeId, sound: UiSound) {
        if let Some(n) = self.node_mut(id) {
            n.click_sound = Some(sound);
        }
    }

    /// Makes a button play no sound when clicked ("play sound on select"
    /// off, `audio.md` §4.4).
    pub fn set_click_silent(&mut self, id: NodeId) {
        if let Some(n) = self.node_mut(id) {
            n.click_sound = None;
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
        let flip = self.node(id).map_or([false; 2], |n| [n.flip_h, n.flip_v]);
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
                    paint::draw_ui_sprite_flipped(
                        flip,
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
                paint::draw_ui_sprite_flipped(
                    flip,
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
                paint::draw_ui_sprite_flipped(
                    flip,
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
        let outer = node.clip;
        let Some(font) = self.font(block.font) else {
            return;
        };
        let [pl, _, pr, _] = block.params.padding;
        let clip = layout.overflow.then(|| {
            let inner = Rect::new(
                rect.x + pl as i32,
                rect.y,
                (rect.w - (pl + pr) as i32).max(0),
                rect.h,
            );
            outer.map_or(inner, |o| o.intersect(inner)).to_f32()
        });
        if clip.is_some() {
            list.clip(clip);
        }
        list.cmds.push(DrawCmd::Text {
            font,
            text: layout.wrapped.clone(),
            origin: [
                (rect.x as f32 + layout.offset[0] + block.shift).trunc(),
                // A part of a pixel only when the text is scaled; the text
                // is drawn at whole ones, so the nearest.
                (rect.y as f32 + layout.offset[1]).round(),
            ],
            color: color.to_f32(),
            scale: layout.scale,
            align: layout.line_align,
            colors: self.glyph_colors(block, &layout.wrapped, color),
        });
        if let Some((thickness, extend)) = block.strike {
            let w = layout.size[0] * layout.scale;
            let x = rect.x as f32 + layout.offset[0]
                - match layout.line_align {
                    abyssal_font::LineAlign::Left => 0.0,
                    abyssal_font::LineAlign::Center => w / 2.0,
                    abyssal_font::LineAlign::Right => w,
                };
            let y = rect.y as f32 + layout.offset[1] + layout.size[1] * layout.scale / 2.0;
            list.rect(
                [
                    x - extend,
                    (y - thickness / 2.0).trunc(),
                    w + 2.0 * extend,
                    thickness,
                ],
                color.to_f32(),
            );
        }
        if clip.is_some() {
            list.clip(outer.map(Rect::to_f32));
        }
    }

    /// Per-glyph colours of rich text: ranges refer to the plain text;
    /// line breaks inserted by wrapping have no glyph (`ui-style.md` §4.3).
    fn glyph_colors(
        &self,
        block: &TextBlock,
        wrapped: &str,
        color: Color,
    ) -> Option<Arc<[[f32; 4]]>> {
        self.rich_colors(&block.params.text, &block.rich, wrapped, color)
    }

    /// Per-glyph colours of a wrapped rich text for immediate-mode draws
    /// (HUD widgets): `plain` and `rich` from [`text::parse_rich`],
    /// `wrapped` the wrapped plain text, `color` the block colour.
    pub fn rich_text_colors(
        &self,
        plain: &str,
        rich: &[text::RichRange],
        wrapped: &str,
        color: Color,
    ) -> Option<Arc<[[f32; 4]]>> {
        self.rich_colors(plain, rich, wrapped, color)
    }

    /// Per-glyph colours of a wrapped rich text whose plain text is
    /// `plain` (`ui-style.md` §4.3).
    fn rich_colors(
        &self,
        plain: &str,
        rich: &[text::RichRange],
        wrapped: &str,
        color: Color,
    ) -> Option<Arc<[[f32; 4]]>> {
        if rich.is_empty() {
            return None;
        }
        let plain: Vec<char> = plain.chars().collect();
        let mut out = Vec::with_capacity(plain.len());
        let mut index = 0;
        for c in wrapped.chars() {
            let original = plain.get(index).copied();
            if c == '\n' {
                if original == Some('\n') {
                    index += 1;
                }
                continue;
            }
            let range = rich.iter().find(|r| (r.start..r.end).contains(&index));
            let mut glyph = color;
            if let Some(r) = range {
                // A range takes the block's alpha.
                if let Some(value) = r
                    .color
                    .as_deref()
                    .filter(|v| !v.eq_ignore_ascii_case("null"))
                    && let Ok(c) = self.res.styles.parse_color(value)
                {
                    glyph = Color { a: color.a, ..c };
                }
                if r.metadata {
                    glyph = glyph.lerp(
                        Color {
                            a: glyph.a,
                            ..Color::WHITE
                        },
                        0.5,
                    );
                }
            }
            out.push(glyph.to_f32());
            index += 1;
        }
        Some(out.into())
    }

    /// Draws a `GUIToolTip` box with rich text next to `target`
    /// (`gui-layout.md` §7 rectangle form; `placement` picks the default
    /// corner, `inventory-hud.md` §9.1 uses the slot's bottom-right).
    pub fn draw_tooltip_at(
        &mut self,
        list: &mut UiDrawList,
        target: Rect,
        tip: &str,
        placement: TooltipPlacement,
    ) {
        self.draw_tooltip_box(list, target, tip, placement, true);
    }

    /// A `GUIToolTip` box next to `target`; `rich` parses `‖…‖` tags,
    /// otherwise the text is shown as written (`gui-layout.md` §7).
    fn draw_tooltip_box(
        &mut self,
        list: &mut UiDrawList,
        target: Rect,
        tip: &str,
        placement: TooltipPlacement,
        rich: bool,
    ) {
        if tip.trim().is_empty() {
            return;
        }
        let Some(style) = self.res.styles.style("GUIToolTip").cloned() else {
            return;
        };
        let Some(font) = self.font("SmallFont") else {
            return;
        };
        let (plain, rich) = if rich {
            text::parse_rich(tip)
        } else {
            (tip.to_owned(), Vec::new())
        };
        let width = scale_i(400, self.scale.scale) as f32;
        let [pl, pt, pr, pb] = style.padding;
        let Ok(wrapped) = self.text.wrap(&font, &plain, width - pl - pr) else {
            return;
        };
        let Ok((tw, th)) = self.text.measure(&font, &wrapped) else {
            return;
        };
        // Matches original behaviour: left/top padding counts twice.
        let size = [(tw + 2.0 * pl + pr) as i32, (th + 2.0 * pt + pb) as i32];
        let (sw, sh) = (self.screen.0 as i32, self.screen.1 as i32);
        let pos = match placement {
            TooltipPlacement::BelowCenter => {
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
                pos
            }
            TooltipPlacement::BottomRight => {
                let mut pos = [target.right(), target.bottom()];
                if pos[0] + size[0] > sw - 10 {
                    pos[0] = target.x - size[0];
                }
                if pos[1] + size[1] > sh - 10 {
                    pos[1] = target.y - size[1];
                }
                pos
            }
            TooltipPlacement::At(own, there) => {
                let from = own.point(Rect::new(0, 0, size[0], size[1]));
                let to = there.point(target);
                [
                    (to[0] - from[0]).min(sw - size[0] - 10).max(10),
                    (to[1] - from[1]).min(sh - size[1] - 10).max(10),
                ]
            }
        };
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
        let color = style.text_color.with_own_alpha();
        let colors = self.rich_colors(&plain, &rich, &wrapped, color);
        list.cmds.push(DrawCmd::Text {
            font,
            text: wrapped,
            origin: [(rect.x as f32 + pl).trunc(), (rect.y as f32 + pt).trunc()],
            color: color.to_f32(),
            scale: 1.0,
            align: abyssal_font::LineAlign::Left,
            colors,
        });
    }

    /// The mouse-on component's tool tip below its centre: plain text as
    /// written, or rich text when set with [`Ui::set_rich_tooltip`]
    /// (`gui-layout.md` §7).
    fn draw_tooltip(&mut self, list: &mut UiDrawList) {
        let Some(id) = self.mouse_on else { return };
        let Some((tip, rich)) = self
            .node(id)
            .and_then(|n| n.tooltip.clone().map(|t| (t, n.tooltip_rich)))
        else {
            return;
        };
        let target = self.rect(id);
        self.draw_tooltip_box(list, target, &tip, TooltipPlacement::BelowCenter, rich);
    }

    // ---- compound components ---------------------------------------------

    /// Sets a component's size directly (fixed) and its top-left offset in
    /// the parent.
    fn place_fixed(&mut self, id: NodeId, offset: [i32; 2], size: [i32; 2]) {
        if let Some(n) = self.node_mut(id) {
            n.t.fixed = true;
            n.t.non_scaled = clamp_size(size, n.t.min, n.t.max);
            n.t.anchor = Anchor::TopLeft;
            n.t.pivot = Anchor::TopLeft;
            n.t.offsets = Offsets {
                absolute: offset,
                ..Offsets::default()
            };
        }
    }

    fn child_style(
        &self,
        style: Option<&Arc<ComponentStyle>>,
        name: &str,
    ) -> Option<Arc<ComponentStyle>> {
        style.and_then(|s| s.child(name)).cloned().map(Arc::new)
    }

    /// A tick box with a label (`gui-layout.md` §10.5).
    pub fn tick_box(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        label: &str,
        style: StyleRef<'_>,
    ) -> NodeId {
        let placeholder = NodeId(u32::MAX);
        let id = self.add(
            parent,
            layout,
            Kind::TickBox {
                boxed: placeholder,
                label: placeholder,
            },
        );
        let style = self.style_for(style, "GUITickBox");
        let boxed = self.add(Some(id), Layout::rel(1.0, 1.0), Kind::Frame);
        if let Some(n) = self.node_mut(boxed) {
            // Fallback colours before the style (dark grey).
            n.colors = [Color::rgba(64, 64, 64, 255); 5];
        }
        self.apply_style(boxed, style.clone());
        // A style height fixes the whole tick box's height.
        if let Some(h) = style
            .as_ref()
            .and_then(|s| s.size_at(self.screen.0, self.screen.1).1)
            && let Some(n) = self.node_mut(id)
        {
            n.t.min[1] = h as i32;
            n.t.max[1] = h as i32;
        }
        let label_style = self.child_style(style.as_ref(), "GUITextBlock");
        let text = self.add(
            Some(id),
            Layout::rel(1.0, 1.0),
            Kind::Text(Box::new(TextBlock {
                raw: label.to_owned(),
                params: TextParams {
                    text: label.to_owned(),
                    align: Alignment::CENTER_LEFT,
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
                rich: Vec::new(),
                shift: 0.0,
                strike: None,
            })),
        );
        self.apply_text_style(text, label_style.as_deref());
        self.apply_style(text, label_style);
        for part in [boxed, text] {
            if let Some(n) = self.node_mut(part) {
                n.focusable = false;
            }
        }
        if let Some(n) = self.node_mut(id) {
            n.kind = Kind::TickBox { boxed, label: text };
            n.style = style;
        }
        self.compute(id);
        self.layout_tick_box(id);
        self.compute(boxed);
        self.compute(text);
        self.relayout_text(text);
        id
    }

    fn layout_tick_box(&mut self, id: NodeId) {
        let Some(Node {
            kind: Kind::TickBox { boxed, label },
            t,
            ..
        }) = self.node(id)
        else {
            return;
        };
        let (boxed, label, [w, h]) = (*boxed, *label, t.non_scaled);
        self.place_fixed(boxed, [0, 0], [h, h]);
        self.place_fixed(label, [h, 0], [(w - h).max(0), h]);
    }

    fn update_tick_box(&mut self, id: NodeId) {
        let Some(node) = self.node(id) else { return };
        let Kind::TickBox { boxed, label } = node.kind else {
            return;
        };
        let rect = node.t.rect;
        let (enabled, selected) = (node.enabled, node.selected);
        // Only the box and the label's text react to the mouse.
        let pad = self.node(label).and_then(|n| match &n.kind {
            Kind::Text(b) => Some(b.params.padding),
            _ => None,
        });
        let [pl, _, pr, _] = pad.unwrap_or([0.0; 4]);
        let content = self.rect(boxed).w as f32 + pl + self.text_width(label) + pr;
        let inside =
            self.mouse_on == Some(id) && enabled && self.mouse.pos[0] < rect.x as f32 + content;
        let mut checked = selected;
        let state = if inside {
            if self.mouse.clicked {
                checked = !selected;
                self.sounds.push(UiSound::TickBox);
                self.events.push(UiEvent::Toggled(id, checked));
            }
            if self.mouse.held {
                State::Selected
            } else if checked {
                State::HoverSelected
            } else {
                State::Hover
            }
        } else if checked {
            State::Selected
        } else {
            State::None
        };
        if let Some(n) = self.node_mut(id) {
            n.selected = checked;
        }
        for part in [id, boxed, label] {
            self.set_state(part, state);
        }
    }

    /// True if a tick box is ticked.
    pub fn ticked(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.selected)
    }

    /// Ticks or unticks a tick box (no event).
    pub fn set_ticked(&mut self, id: NodeId, ticked: bool) {
        if let Some(n) = self.node_mut(id) {
            n.selected = ticked;
        }
    }

    /// A scroll bar or slider (`gui-layout.md` §10.6). `step` 0 = no
    /// stepping; `bar_size` is the bar's length as a fraction of the track.
    pub fn scroll_bar(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        style: StyleRef<'_>,
        horizontal: bool,
        bar_size: f32,
        step: f32,
    ) -> NodeId {
        let placeholder = NodeId(u32::MAX);
        let id = self.add(
            parent,
            layout,
            Kind::Scroll(Box::new(ScrollBar {
                track: placeholder,
                bar: placeholder,
                value: 0.0,
                bar_size,
                step,
                horizontal,
                dragging: false,
            })),
        );
        let style = self.style_for(style, "GUIScrollBar");
        let (track_name, bar_name) = if horizontal {
            ("GUIFrameHorizontal", "GUIButtonHorizontal")
        } else {
            ("GUIFrameVertical", "GUIButtonVertical")
        };
        let track = self.add(Some(id), Layout::rel(1.0, 1.0), Kind::Frame);
        let track_style = self.child_style(style.as_ref(), track_name);
        self.apply_style(track, track_style);
        let bar = self.add(Some(id), Layout::rel(1.0, 1.0), Kind::Frame);
        let bar_style = self.child_style(style.as_ref(), bar_name);
        self.apply_style(bar, bar_style);
        if let Some(n) = self.node_mut(id) {
            if let Kind::Scroll(s) = &mut n.kind {
                s.track = track;
                s.bar = bar;
            }
            n.style = style;
        }
        self.layout_scroll(id);
        id
    }

    fn layout_scroll(&mut self, id: NodeId) {
        let Some(Node {
            kind: Kind::Scroll(s),
            t,
            ..
        }) = self.node(id)
        else {
            return;
        };
        let (track, bar, value, bar_size, horizontal) =
            (s.track, s.bar, s.reported(), s.bar_size, s.horizontal);
        let [w, h] = t.non_scaled;
        let pad = self
            .node(track)
            .and_then(|n| n.style.as_ref())
            .map_or([0.0; 4], |s| s.padding)
            .map(|p| p as i32);
        let [pl, pt, pr, pb] = pad;
        self.place_fixed(track, [0, 0], [w, h]);
        let (min, max) = self
            .node(bar)
            .map_or(([0, 0], [i32::MAX; 2]), |n| (n.t.min, n.t.max));
        if horizontal {
            let inner = w - pl - pr;
            let len = scale_i(inner, bar_size).clamp(min[0], max[0].max(min[0]));
            let across = (h - pt - pb).clamp(min[1], max[1].max(min[1]));
            let travel = (w - len - pl - pr).max(0);
            let pos = (pl + scale_i(travel, value)).clamp(pl, (w - len - pr).max(pl));
            self.place_fixed(bar, [pos, (h - across) / 2], [len, across]);
        } else {
            let inner = h - pt - pb;
            let len = scale_i(inner, bar_size).clamp(min[1], max[1].max(min[1]));
            let across = (w - pl - pr).clamp(min[0], max[0].max(min[0]));
            let travel = (h - len - pt - pb).max(0);
            let pos = (pt + scale_i(travel, value)).clamp(pt, (h - len - pb).max(pt));
            self.place_fixed(bar, [(w - across) / 2, pos], [across, len]);
        }
    }

    fn update_scroll(&mut self, id: NodeId) {
        let Some(Node {
            kind: Kind::Scroll(s),
            t,
            enabled,
            ..
        }) = self.node(id)
        else {
            return;
        };
        if !enabled {
            return;
        }
        let (track, bar, horizontal, bar_size, mut dragging) =
            (s.track, s.bar, s.horizontal, s.bar_size, s.dragging);
        let before = s.reported();
        let mut value = s.value;
        let rect = t.rect;
        let axis = usize::from(!horizontal);
        let pad = self
            .node(track)
            .and_then(|n| n.style.as_ref())
            .map_or([0.0; 4], |s| s.padding);
        let bar_rect = self.rect(bar);
        let (len, bar_len, pads) = if horizontal {
            (rect.w as f32, bar_rect.w as f32, pad[0] + pad[2])
        } else {
            (rect.h as f32, bar_rect.h as f32, pad[1] + pad[3])
        };
        let travel = (len - bar_len - pads).max(1.0);
        if self.mouse.down && self.mouse_on == Some(bar) && bar_size < 1.0 {
            dragging = true;
            self.sounds.push(UiSound::Select);
        }
        if dragging {
            // A dragged scroll bar keeps the mouse (`gui-layout.md` §6).
            self.mouse_on = Some(bar);
            let (lo, hi) = if horizontal {
                (rect.x as f32, rect.right() as f32)
            } else {
                (rect.y as f32, rect.bottom() as f32)
            };
            let p = self.mouse.pos[axis];
            if p > lo && p < hi {
                value += (p - self.mouse.last_pos[axis]) / travel;
            }
            if !self.mouse.held {
                dragging = false;
            }
        } else if self.mouse.clicked && self.mouse_on == Some(track) {
            // Clicking the track moves one bar length toward the mouse.
            let bar_centre = if horizontal {
                bar_rect.x as f32 + bar_len / 2.0
            } else {
                bar_rect.y as f32 + bar_len / 2.0
            };
            let step = bar_size.max(0.01);
            value += if self.mouse.pos[axis] < bar_centre {
                -step
            } else {
                step
            };
        }
        value = value.clamp(0.0, 1.0);
        let bar_state = if dragging {
            State::Pressed
        } else if self.mouse_on == Some(bar) {
            State::Hover
        } else {
            State::None
        };
        let track_state = if self.mouse_on == Some(track) {
            if self.mouse.held {
                State::Pressed
            } else {
                State::Hover
            }
        } else {
            State::None
        };
        self.set_state(bar, bar_state);
        self.set_state(track, track_state);
        let mut after = before;
        if let Some(Node {
            kind: Kind::Scroll(s),
            ..
        }) = self.node_mut(id)
        {
            s.value = value;
            s.dragging = dragging;
            after = s.reported();
        }
        if after != before {
            self.events.push(UiEvent::Moved(id, after));
            self.layout_scroll(id);
            self.compute(bar);
        }
    }

    /// The stepped value of a scroll bar or slider.
    pub fn scroll_value(&self, id: NodeId) -> f32 {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::Scroll(s)) => s.reported(),
            _ => 0.0,
        }
    }

    /// Sets a scroll bar's position (0–1, clamped; no event).
    pub fn set_scroll_value(&mut self, id: NodeId, value: f32) {
        if let Some(Node {
            kind: Kind::Scroll(s),
            ..
        }) = self.node_mut(id)
        {
            s.value = value.clamp(0.0, 1.0);
            if s.step > 0.0 {
                s.value = s.reported();
            }
        }
        self.layout_scroll(id);
    }

    /// Changes the step of a scroll bar (0 = none).
    pub fn set_scroll_step(&mut self, id: NodeId, step: f32) {
        if let Some(Node {
            kind: Kind::Scroll(s),
            ..
        }) = self.node_mut(id)
        {
            s.step = step.max(0.0);
        }
    }

    /// A list box (`gui-layout.md` §10.7). Add items with
    /// [`Ui::list_content`] as their parent.
    pub fn list_box(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        style: StyleRef<'_>,
    ) -> NodeId {
        let placeholder = NodeId(u32::MAX);
        let id = self.add(
            parent,
            layout,
            Kind::List(Box::new(ListBox {
                background: placeholder,
                content: placeholder,
                scrollbar: placeholder,
                spacing: 0,
                selection: Vec::new(),
                selectable: true,
                drag: list_box::ListDrag::default(),
                content_len: 0,
                unclamped: 1.0,
                bar_hidden: false,
                bar_always: false,
                padding: None,
            })),
        );
        let style = self.style_for(style, "GUIListBox");
        let background = self.add(Some(id), Layout::rel(1.0, 1.0), Kind::Frame);
        let bg_style = self
            .child_style(style.as_ref(), "GUIFrame")
            .or_else(|| style.clone());
        self.apply_style(background, bg_style);
        let content = self.add(Some(id), Layout::rel(1.0, 1.0), Kind::Frame);
        let scrollbar = self.scroll_bar(
            Some(id),
            Layout::rel(0.05, 1.0),
            StyleRef::Default,
            false,
            1.0,
            0.0,
        );
        // Outline at a hidden dragged item's slot (§10.7.2).
        let slot = self.add(Some(id), Layout::rel(1.0, 1.0), Kind::DragSlot(id));
        for part in [background, content, slot] {
            if let Some(n) = self.node_mut(part) {
                n.focusable = false;
            }
        }
        if let Some(n) = self.node_mut(id) {
            if let Kind::List(l) = &mut n.kind {
                l.background = background;
                l.content = content;
                l.scrollbar = scrollbar;
            }
            n.style = style;
        }
        self.layout_list(id);
        id
    }

    /// The node list items are added to.
    pub fn list_content(&self, id: NodeId) -> NodeId {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::List(l)) => l.content,
            _ => id,
        }
    }

    /// Makes list items (not) selectable by clicking.
    pub fn set_list_selectable(&mut self, id: NodeId, selectable: bool) {
        if let Some(Node {
            kind: Kind::List(l),
            ..
        }) = self.node_mut(id)
        {
            l.selectable = selectable;
        }
    }

    fn layout_list(&mut self, id: NodeId) {
        let Some(Node {
            kind: Kind::List(l),
            t,
            style,
            ..
        }) = self.node(id)
        else {
            return;
        };
        let (background, content, scrollbar, spacing, bar_hidden, bar_always) = (
            l.background,
            l.content,
            l.scrollbar,
            l.spacing,
            l.bar_hidden,
            l.bar_always,
        );
        let padding = l.padding;
        let drag = l.drag.clone();
        let [w, h] = t.non_scaled;
        let [pl, pt, pr, pb] = padding.unwrap_or_else(|| {
            style
                .as_ref()
                .map_or([0.0; 4], |s| s.padding)
                .map(|p| p as i32)
        });
        let thickness = ((25.0 + 25.0 * self.scale.scale) / 2.0).min((h / 3) as f32) as i32;
        let full = [w - pl - pr, h - pt - pb];
        let items: Vec<NodeId> = self
            .node(content)
            .map(|n| n.t.children.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|i| self.node(*i).is_some_and(|n| n.visible))
            .collect();
        let item_size = |ui: &Self, item: NodeId, area: [i32; 2]| {
            ui.node(item).map_or([0, 0], |n| {
                if n.t.fixed {
                    n.t.non_scaled
                } else {
                    size_from_relative(area, n.t.relative, n.t.basis, n.t.min, n.t.max)
                }
            })
        };
        let total: i32 = items
            .iter()
            .map(|i| item_size(self, *i, full)[1] + spacing)
            .sum();
        let scrolls = total > full[1];
        let bar_visible = (scrolls || bar_always) && !bar_hidden;
        let area = [
            if bar_visible {
                full[0] - thickness
            } else {
                full[0]
            },
            full[1],
        ];
        self.place_fixed(background, [0, 0], [w, h]);
        self.place_fixed(content, [pl, pt], area);
        let unclamped = if total > 0 {
            (area[1] as f32 / total as f32).min(1.0)
        } else {
            1.0
        };
        let bar_size = unclamped.max(20.0 / area[1].max(1) as f32);
        self.place_fixed(scrollbar, [w - pr - thickness, pt], [thickness, full[1]]);
        let scroll = self.scroll_value(scrollbar);
        if let Some(n) = self.node_mut(scrollbar) {
            n.visible = bar_visible;
            n.enabled = bar_visible && scrolls;
            if let Kind::Scroll(s) = &mut n.kind {
                s.bar_size = bar_size;
            }
        }
        let mut pos = if total > area[1] {
            -scale_i(total - area[1], scroll)
        } else {
            0
        };
        let content_rect = self.rect(content);
        let mut slot = None;
        for item in items {
            let size = item_size(self, item, area);
            let offset = if drag.item == Some(item) && drag.mode != DragMode::NoDragging {
                // The dragged item keeps its grab point under the mouse;
                // its slot is remembered for the outline (§10.7.2).
                slot = Some(Rect {
                    x: content_rect.x + drag.home_x,
                    y: content_rect.y + pos,
                    w: size[0],
                    h: size[1],
                });
                let mx = self.mouse.pos[0] as i32 - content_rect.x - drag.grab[0];
                let my = self.mouse.pos[1] as i32 - content_rect.y - drag.grab[1];
                if drag.mode == DragMode::WithinBox {
                    [drag.home_x, my]
                } else {
                    [mx, my]
                }
            } else {
                [i32::MIN, pos]
            };
            // Only the offset along the list's axis is managed; anchors
            // and the other axis stay as the item set them (§10.7).
            if let Some(n) = self.node_mut(item) {
                if offset[0] != i32::MIN {
                    n.t.offsets.absolute[0] = offset[0];
                }
                n.t.offsets.absolute[1] = offset[1];
                n.t.offsets.relative[1] = 0.0;
            }
            pos += size[1] + spacing;
        }
        if let Some(Node {
            kind: Kind::List(l),
            ..
        }) = self.node_mut(id)
        {
            l.content_len = area[1];
            l.unclamped = unclamped;
            l.drag.slot = slot;
        }
        self.layout_scroll(scrollbar);
    }

    /// A dropdown (`gui-layout.md` §10.8).
    pub fn drop_down(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        entries: &[String],
        selected: Option<usize>,
        style: StyleRef<'_>,
    ) -> NodeId {
        let placeholder = NodeId(u32::MAX);
        let id = self.add(
            parent,
            layout,
            Kind::Drop(Box::new(DropDown {
                button: placeholder,
                list: placeholder,
                items: Vec::new(),
                selected,
                dropped: false,
                list_size: (1.0, None),
            })),
        );
        let style = self.style_for(style, "GUIDropDown");
        self.apply_style(id, style.clone());
        let caption = selected
            .and_then(|i| entries.get(i))
            .cloned()
            .unwrap_or_default();
        let name = style
            .as_ref()
            .map_or("GUIDropDown".to_owned(), |s| s.name.clone());
        let button = self.button(
            Some(id),
            Layout::rel(1.0, 1.0),
            &caption,
            Alignment::CENTER_LEFT,
            StyleRef::Named(&name),
        );
        if let Some(icon_style) = self.child_style(style.as_ref(), "DropDownIcon") {
            let h = self.rect(button).h;
            let side = scale_i(h, 0.6);
            let icon = self.add(
                Some(button),
                Layout::abs(side, side)
                    .anchor(Anchor::CenterRight)
                    .offset(5, 0),
                Kind::Image(None),
            );
            self.apply_style(icon, Some(icon_style));
            if let Some(n) = self.node_mut(icon) {
                n.focusable = false;
            }
            let label = self.label_of(button);
            if let Some(Node {
                kind: Kind::Text(b),
                ..
            }) = self.node_mut(label)
            {
                b.params.padding[2] += side as f32;
            }
        }
        let list_style = self.child_style(style.as_ref(), "GUIListBox");
        let list = self.list_box(
            Some(id),
            Layout::rel(1.0, 1.0)
                .anchor(Anchor::BottomCenter)
                .pivot(Anchor::TopCenter),
            StyleRef::None,
        );
        if let Some(ls) = list_style {
            self.apply_style(list, Some(Arc::clone(&ls)));
            if let Some(Node {
                kind: Kind::List(l),
                ..
            }) = self.node(list)
            {
                let bg = l.background;
                self.apply_style(bg, Some(ls));
            }
        }
        if let Some(n) = self.node_mut(list) {
            n.overlay = true;
            n.visible = false;
        }
        let content = self.list_content(list);
        let button_h = self.rect(button).h;
        let mut items = Vec::new();
        for entry in entries {
            let item = self.text(
                Some(content),
                Layout::rel(1.0, 1.0),
                entry,
                Alignment::CENTER_LEFT,
                StyleRef::Named("ListBoxElement"),
            );
            self.set_fixed_height(item, button_h);
            items.push(item);
        }
        if let Some(n) = self.node_mut(id) {
            if let Kind::Drop(d) = &mut n.kind {
                d.button = button;
                d.list = list;
                d.items = items;
            }
            n.style = style;
        }
        self.layout_drop_down(id);
        id
    }

    fn set_fixed_height(&mut self, id: NodeId, h: i32) {
        if let Some(n) = self.node_mut(id) {
            n.t.min[1] = h;
            n.t.max[1] = h;
        }
        self.compute(id);
        self.relayout_text(id);
    }

    fn layout_drop_down(&mut self, id: NodeId) {
        let Some(Node {
            kind: Kind::Drop(d),
            t,
            ..
        }) = self.node(id)
        else {
            return;
        };
        let (list, count, [w, h]) = (d.list, d.items.len(), t.non_scaled);
        let (scale, elements) = d.list_size;
        let rows = elements.unwrap_or(count).clamp(2, 10) as i32;
        if let Some(n) = self.node_mut(list) {
            n.t.fixed = true;
            n.t.non_scaled = [(w as f32 * scale) as i32, h * rows];
        }
    }

    /// The button and the list box of a dropdown; owners may put their own
    /// (non-text) items into the list's content (`gui-layout.md` §10.8).
    pub fn drop_down_parts(&self, id: NodeId) -> Option<(NodeId, NodeId)> {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::Drop(d)) => Some((d.button, d.list)),
            _ => None,
        }
    }

    /// Sizes a dropdown's list: `scale` × the dropdown's width, the height
    /// of `elements` entries (clamped to 2–10) instead of the item count
    /// (`gui-layout.md` §10.8 list size and list scale).
    pub fn set_drop_down_list_size(&mut self, id: NodeId, scale: f32, elements: usize) {
        if let Some(Node {
            kind: Kind::Drop(d),
            ..
        }) = self.node_mut(id)
        {
            d.list_size = (scale, Some(elements));
        }
        self.layout_drop_down(id);
    }

    /// True while a dropdown's list is open.
    pub fn drop_down_open(&self, id: NodeId) -> bool {
        matches!(self.node(id).map(|n| &n.kind), Some(Kind::Drop(d)) if d.dropped)
    }

    /// Closes a dropdown's list (no event, no sound).
    pub fn close_drop_down(&mut self, id: NodeId) {
        let list = match self.node_mut(id) {
            Some(Node {
                kind: Kind::Drop(d),
                ..
            }) => {
                d.dropped = false;
                d.list
            }
            _ => return,
        };
        if let Some(n) = self.node_mut(list) {
            n.visible = false;
        }
    }

    fn update_drop_down(&mut self, id: NodeId) {
        let Some(Node {
            kind: Kind::Drop(d),
            ..
        }) = self.node(id)
        else {
            return;
        };
        let (button, list, mut dropped) = (d.button, d.list, d.dropped);
        let items = d.items.clone();
        let events: Vec<UiEvent> = self.events.clone();
        let mut selected = None;
        for event in &events {
            match event {
                UiEvent::Clicked(b) if *b == button => dropped = !dropped,
                UiEvent::Chosen(l, index) if *l == list => selected = Some(*index),
                _ => {}
            }
        }
        if let Some(index) = selected {
            dropped = false;
            if let Some(text) = items.get(index).and_then(|i| self.raw_text(*i)) {
                self.set_text(button, &text);
            }
            self.sounds.push(UiSound::Select);
            self.events.push(UiEvent::Chosen(id, index));
            if let Some(Node {
                kind: Kind::Drop(d),
                ..
            }) = self.node_mut(id)
            {
                d.selected = Some(index);
            }
        } else if dropped
            && self.mouse.clicked
            && !self.mouse_is_on(list)
            && !self.mouse_is_on(button)
        {
            dropped = false;
        }
        if let Some(n) = self.node_mut(list) {
            n.visible = dropped;
        }
        if let Some(Node {
            kind: Kind::Drop(d),
            ..
        }) = self.node_mut(id)
        {
            d.dropped = dropped;
        }
    }

    /// Selects a dropdown entry from code: button text and selection
    /// change, no sound, no event (`host-server-menu.md` §8.5). Out of
    /// range does nothing.
    pub fn select_drop_down(&mut self, id: NodeId, index: usize) {
        let Some(Node {
            kind: Kind::Drop(d),
            ..
        }) = self.node(id)
        else {
            return;
        };
        let (button, list) = (d.button, d.list);
        let Some(item) = d.items.get(index).copied() else {
            return;
        };
        if let Some(text) = self.raw_text(item) {
            self.set_text(button, &text);
        }
        self.select_list_item(list, index);
        if let Some(Node {
            kind: Kind::Drop(d),
            ..
        }) = self.node_mut(id)
        {
            d.selected = Some(index);
        }
    }

    /// Gives a dropdown entry a tooltip and a normal text colour.
    pub fn set_drop_down_item_style(
        &mut self,
        id: NodeId,
        index: usize,
        tooltip: Option<String>,
        color: Option<Color>,
    ) {
        let Some(item) = (match self.node(id).map(|n| &n.kind) {
            Some(Kind::Drop(d)) => d.items.get(index).copied(),
            _ => None,
        }) else {
            return;
        };
        self.set_tooltip(item, tooltip);
        if let Some(c) = color
            && let Some(Node {
                kind: Kind::Text(b),
                ..
            }) = self.node_mut(item)
        {
            b.colors[0] = c;
        }
    }

    /// Runs a layout group's layout again (after children were shown,
    /// hidden or excluded).
    pub fn relayout_group(&mut self, id: NodeId) {
        if let Some(Node {
            kind: Kind::Group(g),
            ..
        }) = self.node_mut(id)
        {
            g.dirty = true;
        }
    }

    fn raw_text(&self, id: NodeId) -> Option<String> {
        match self.node(self.label_of(id)).map(|n| &n.kind) {
            Some(Kind::Text(b)) => Some(b.raw.clone()),
            _ => None,
        }
    }

    /// The selected entry of a dropdown.
    pub fn drop_down_selected(&self, id: NodeId) -> Option<usize> {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::Drop(d)) => d.selected,
            _ => None,
        }
    }

    /// Detaches a component and its subtree from the tree (it is no longer
    /// updated or drawn).
    pub fn remove(&mut self, id: NodeId) {
        let parent = self.node(id).and_then(|n| n.t.parent);
        match parent {
            Some(p) => {
                if let Some(pn) = self.node_mut(p) {
                    pn.t.children.retain(|c| *c != id);
                    if let Kind::Group(g) = &mut pn.kind {
                        g.dirty = true;
                    }
                }
            }
            None => self.roots.retain(|r| *r != id),
        }
        if let Some(n) = self.node_mut(id) {
            n.visible = false;
        }
    }

    /// A component's own or its label's text (tests).
    #[cfg(test)]
    pub(crate) fn words(&self, id: NodeId) -> Option<String> {
        match &self.node(self.label_of(id))?.kind {
            Kind::Text(b) => Some(b.raw.clone()),
            _ => None,
        }
    }

    /// The component's current interaction state (tests).
    #[cfg(test)]
    pub(crate) fn state_of(&self, id: NodeId) -> Option<State> {
        self.node(id).map(|n| n.state)
    }

    /// Selects a component (buttons show `Selected`; tab buttons use it).
    pub fn set_selected(&mut self, id: NodeId, selected: bool) {
        if let Some(n) = self.node_mut(id) {
            n.selected = selected;
        }
    }
}

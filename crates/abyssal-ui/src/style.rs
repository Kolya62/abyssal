// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Component styles, colour slots and sprite slots from UI style files.
//! Rules: `docs/specs/ui-style.md` §1.1–1.4, §5.1;
//! `docs/specs/gui-layout.md` §4.2, §9.1–9.2.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_font::{SizeEntry, font_slot, parse_size_entries, pick_size};
use abyssal_xml::{Element, values};

use crate::color::{Color, gui_color_slots, parse_color};

/// Sprite slots of UI style files (`ui-style.md` §1.2).
const SPRITE_SLOTS: [&str; 28] = [
    "SubmarineLocationIcon",
    "Arrow",
    "SpeechBubbleIcon",
    "SpeechBubbleIconSliced",
    "InteractionLabelBackground",
    "BrokenIcon",
    "YouAreHereCircle",
    "SubLocationIcon",
    "ShuttleIcon",
    "WreckIcon",
    "CaveIcon",
    "OutpostIcon",
    "RuinIcon",
    "EnemyIcon",
    "CorpseIcon",
    "BeaconIcon",
    "Radiation",
    "UIGlow",
    "TalentGlow",
    "PingCircle",
    "UIGlowCircular",
    "UIGlowSolidCircular",
    "UIThermalGlow",
    "ButtonPulse",
    "WalletPortraitBG",
    "CrewWalletIconSmall",
    "EndRoundButtonPulse",
    "IconOverflowIndicator",
];

/// Sprite-sheet slots (`ui-style.md` §1.2); the HUD's focus indicator
/// (`character-hud.md` §10.1) uses one.
const SPRITE_SHEET_SLOTS: [&str; 4] = [
    "RadiationAnimSpriteSheet",
    "SavingIndicator",
    "GenericThrobber",
    "FocusIndicator",
];

/// A component's interaction state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum State {
    /// Normal.
    #[default]
    None,
    /// Mouse over it.
    Hover,
    /// Primary button held on it.
    Pressed,
    /// Selected.
    Selected,
    /// Selected and hovered.
    HoverSelected,
}

impl State {
    /// Parses a sprite `state` attribute: exact names only (`ui-style.md`
    /// §1.3); anything else is `None`.
    fn parse_exact(value: &str) -> Self {
        match value {
            "Hover" => Self::Hover,
            "Pressed" => Self::Pressed,
            "Selected" => Self::Selected,
            "HoverSelected" => Self::HoverSelected,
            _ => Self::None,
        }
    }

    fn parse_ignore_case(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" => Some(Self::None),
            "hover" => Some(Self::Hover),
            "pressed" => Some(Self::Pressed),
            "selected" => Some(Self::Selected),
            "hoverselected" => Some(Self::HoverSelected),
            _ => None,
        }
    }
}

/// Easing curve of colour and sprite fades (`gui-layout.md` §4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transition {
    /// t.
    #[default]
    Linear,
    /// t²(3 − 2t).
    Smooth,
    /// t³(t(6t − 15) + 10).
    Smoother,
    /// 1 − cos(t·π/2).
    EaseIn,
    /// sin(t·π/2).
    EaseOut,
    /// t².
    Exponential,
}

impl Transition {
    fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "smooth" => Self::Smooth,
            "smoother" => Self::Smoother,
            "easein" => Self::EaseIn,
            "easeout" => Self::EaseOut,
            "exponential" => Self::Exponential,
            _ => Self::Linear,
        }
    }

    /// Applies the curve to `t` (not normalised; the original feeds raw
    /// remaining seconds).
    pub fn apply(self, t: f32) -> f32 {
        use std::f32::consts::FRAC_PI_2;
        match self {
            Self::Linear => t,
            Self::Smooth => t * t * (3.0 - 2.0 * t),
            Self::Smoother => t * t * t * (t * (6.0 * t - 15.0) + 10.0),
            Self::EaseIn => 1.0 - (t * FRAC_PI_2).cos(),
            Self::EaseOut => (t * FRAC_PI_2).sin(),
            Self::Exponential => t * t,
        }
    }
}

/// What a style's sprites fall back to when the current state has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fallback {
    /// A fixed state.
    State(State),
    /// `Selected` if the component is selected, else `None`.
    Toggle,
    /// `None` (the default).
    #[default]
    Unset,
}

/// A sprite element (`gui-layout.md` §9.1).
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteDef {
    /// Texture file; `None` when missing (drawn as a magenta outline).
    pub texture: Option<Arc<Path>>,
    /// Source rectangle in texture pixels; a zero width or height means the
    /// texture's; `None` = the whole texture.
    pub source: Option<[i32; 4]>,
    /// Multiplier of the source size.
    pub size: [f32; 2],
    /// Per-language texture/source overrides, in document order.
    pub overrides: Vec<SpriteOverride>,
}

/// An `<override language="…">` of a sprite.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteOverride {
    /// Languages it applies to.
    pub languages: Vec<String>,
    /// Replacement texture.
    pub texture: Option<Arc<Path>>,
    /// Replacement source rectangle.
    pub source: Option<[i32; 4]>,
}

impl SpriteDef {
    /// Reads a sprite element; texture paths go through `resolve`.
    pub fn parse(element: &Element, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> Self {
        let texture = |e: &Element| {
            e.attr("texture")
                .and_then(resolve)
                .map(|p| Arc::<Path>::from(p.as_path()))
        };
        let mut source = element.attr("sourcerect").and_then(parse_rect);
        if source.is_none()
            && let (Some(index), Some(size)) =
                (element.attr("sheetindex"), element.attr("sheetelementsize"))
            && let (Ok(i), Ok(s)) = (values::parse_vec2(index), values::parse_vec2(size))
        {
            source = Some([
                (i[0] * s[0]) as i32,
                (i[1] * s[1]) as i32,
                s[0] as i32,
                s[1] as i32,
            ]);
        }
        Self {
            texture: texture(element),
            source,
            size: element
                .attr("size")
                .and_then(|v| values::parse_vec2(v).ok())
                .unwrap_or([1.0, 1.0]),
            overrides: element
                .children_named("override")
                .map(|o| SpriteOverride {
                    languages: o
                        .attr("language")
                        .map(|l| values::identifier_list(l).map(str::to_owned).collect())
                        .unwrap_or_default(),
                    texture: texture(o),
                    source: o.attr("sourcerect").and_then(parse_rect),
                })
                .collect(),
        }
    }

    /// Texture and source rectangle for a language (first matching override).
    pub fn for_language(&self, language: &str) -> (Option<&Arc<Path>>, Option<[i32; 4]>) {
        match self
            .overrides
            .iter()
            .find(|o| o.languages.iter().any(|l| l.eq_ignore_ascii_case(language)))
        {
            Some(o) => (
                o.texture.as_ref().or(self.texture.as_ref()),
                o.source.or(self.source),
            ),
            None => (self.texture.as_ref(), self.source),
        }
    }
}

/// A style sprite (`gui-layout.md` §9.2).
#[derive(Debug, Clone, PartialEq)]
pub struct UiSprite {
    /// The sprite.
    pub sprite: SpriteDef,
    /// Stretchable centre in absolute texture coordinates x1, y1, x2, y2.
    pub slice: Option<[i32; 4]>,
    /// Repeat at native size instead of stretching (default true).
    pub tile: bool,
    /// Fit uniformly, centred.
    pub maintain_aspect: bool,
    /// Sliced: scale border widths with the uniform fit factor.
    pub maintain_border_aspect: bool,
    /// Lower bound of the border scale.
    pub min_border_scale: f32,
    /// Upper bound of the border scale.
    pub max_border_scale: f32,
    /// Fade in when becoming current.
    pub crossfade_in: bool,
    /// Fade out when no longer current.
    pub crossfade_out: bool,
    /// Fade curve.
    pub transition: Transition,
    /// `bannercolor` of play-style banners (`host-server-menu.md` §4.1).
    pub banner_color: Option<Color>,
}

impl UiSprite {
    /// Reads a style `<Sprite>`.
    pub fn parse(element: &Element, resolve: &dyn Fn(&str) -> Option<PathBuf>) -> Self {
        let flag = |name: &str, default: bool| {
            element
                .attr(name)
                .map_or(default, |v| values::parse_bool(v).unwrap_or(default))
        };
        let min_border = element
            .attr("minborderscale")
            .and_then(|v| values::parse_f32(v).ok());
        Self {
            sprite: SpriteDef::parse(element, resolve),
            slice: element.attr("slice").and_then(parse_rect),
            tile: flag("tile", true),
            maintain_aspect: flag("maintainaspectratio", false),
            maintain_border_aspect: flag("maintainborderaspectratio", false),
            min_border_scale: min_border.unwrap_or(0.1),
            // Matches original behaviour: a given minimum is also the maximum.
            max_border_scale: min_border.unwrap_or(10.0),
            crossfade_in: flag("crossfadein", true),
            crossfade_out: flag("crossfadeout", true),
            transition: element
                .attr("transition")
                .map_or(Transition::Linear, Transition::parse),
            banner_color: element
                .attr("bannercolor")
                .and_then(|v| parse_color(v, &|_| None).ok()),
        }
    }
}

/// A component style (`ui-style.md` §1.3).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ComponentStyle {
    /// Name as written.
    pub name: String,
    /// Background colours: normal, hover, selected, pressed, disabled.
    pub color: Color,
    /// Hover colour.
    pub hover_color: Color,
    /// Selected colour.
    pub selected_color: Color,
    /// Pressed colour.
    pub pressed_color: Color,
    /// Disabled colour.
    pub disabled_color: Color,
    /// Outline colour.
    pub outline_color: Color,
    /// Text colours: normal, hover, pressed, selected, disabled, hover-selected.
    pub text_color: Color,
    /// Hover text colour.
    pub hover_text_color: Color,
    /// Pressed text colour.
    pub pressed_text_color: Color,
    /// Selected text colour.
    pub selected_text_color: Color,
    /// Disabled text colour.
    pub disabled_text_color: Color,
    /// Hover-selected text colour.
    pub hover_selected_text_color: Color,
    /// Padding: left, top, right, bottom.
    pub padding: [f32; 4],
    /// Sprite cross-fade time (s).
    pub sprite_fade_time: f32,
    /// Colour fade time (s).
    pub color_fade_time: f32,
    /// Colour fade curve.
    pub color_transition: Transition,
    /// Sprite fallback state.
    pub fallback: Fallback,
    /// Font slot (`"SubHeadingFont"`, …), if the style names one.
    pub font: Option<&'static str>,
    /// Upper-case texts, if the style says so.
    pub force_uppercase: Option<bool>,
    /// Sprites with the state they apply to (`None` = every state).
    pub sprites: Vec<(Option<State>, UiSprite)>,
    /// `<Size>` widths.
    pub widths: Vec<SizeEntry>,
    /// `<Size>` heights.
    pub heights: Vec<SizeEntry>,
    /// Child styles by lower-case name.
    pub children: HashMap<String, ComponentStyle>,
}

impl ComponentStyle {
    fn parse(
        element: &Element,
        resolve: &dyn Fn(&str) -> Option<PathBuf>,
        gui: &dyn Fn(&str) -> Option<Color>,
    ) -> Self {
        let color = |name: &str| {
            element.attr(name).map(|v| {
                parse_color(v, gui).unwrap_or_else(|e| {
                    tracing::warn!("style {}: {e}", element.name);
                    Color::WHITE
                })
            })
        };
        let base = color("color").unwrap_or(Color::TRANSPARENT);
        let text = color("textcolor").unwrap_or(Color::BLACK);
        let hover_text = color("hovertextcolor").unwrap_or(text);
        let float = |name: &str| {
            element
                .attr(name)
                .and_then(|v| values::parse_f32(v).ok())
                .unwrap_or(0.0)
        };
        let padding = element
            .attr("padding")
            .map(|v| {
                let mut p = [0.0; 4];
                for (slot, item) in p.iter_mut().zip(v.split(',')) {
                    *slot = values::parse_f32(item.trim()).unwrap_or(0.0);
                }
                p
            })
            .unwrap_or_default();
        let mut style = Self {
            name: element.name.clone(),
            color: base,
            hover_color: color("hovercolor").unwrap_or(base),
            selected_color: color("selectedcolor").unwrap_or(base),
            pressed_color: color("pressedcolor").unwrap_or(base),
            disabled_color: color("disabledcolor").unwrap_or(base),
            outline_color: color("outlinecolor").unwrap_or(Color::TRANSPARENT),
            text_color: text,
            hover_text_color: hover_text,
            pressed_text_color: color("pressedtextcolor").unwrap_or(text),
            selected_text_color: color("selectedtextcolor").unwrap_or(text),
            disabled_text_color: color("disabledtextcolor").unwrap_or(text),
            hover_selected_text_color: color("hoverselectedtextcolor").unwrap_or(hover_text),
            padding,
            sprite_fade_time: float("spritefadetime"),
            color_fade_time: float("colorfadetime"),
            color_transition: element
                .attr("colortransition")
                .map_or(Transition::Linear, Transition::parse),
            fallback: match element.attr("fallbackstate") {
                Some(v) if v.trim().eq_ignore_ascii_case("toggle") => Fallback::Toggle,
                Some(v) => State::parse_ignore_case(v).map_or(Fallback::Unset, Fallback::State),
                None => Fallback::Unset,
            },
            font: element.attr("font").and_then(font_slot),
            force_uppercase: element
                .attr("forceuppercase")
                .map(|v| values::parse_bool(v).unwrap_or(false)),
            sprites: Vec::new(),
            widths: parse_size_entries(element, "width"),
            heights: parse_size_entries(element, "height"),
            children: HashMap::default(),
        };
        for child in &element.children {
            if child.is("sprite") {
                let state = child.attr("state").map(State::parse_exact);
                style.sprites.push((state, UiSprite::parse(child, resolve)));
            } else if child.is("size") {
                // Already read.
            } else {
                let key = child.name.to_ascii_lowercase();
                if style.children.contains_key(&key) {
                    tracing::warn!(
                        "style {}: duplicate child style {}",
                        element.name,
                        child.name
                    );
                }
                style.children.insert(key, Self::parse(child, resolve, gui));
            }
        }
        style
    }

    /// The child style for a sub-component, by name (case-insensitive).
    pub fn child(&self, name: &str) -> Option<&ComponentStyle> {
        self.children.get(&name.to_ascii_lowercase())
    }

    /// Sprites for a state: those for exactly that state plus the ones
    /// without a state.
    pub fn sprites_for(&self, state: State) -> impl Iterator<Item = &UiSprite> {
        self.sprites
            .iter()
            .filter(move |(s, _)| s.is_none_or(|s| s == state))
            .map(|(_, sprite)| sprite)
    }

    /// True if some sprite applies to `state`.
    pub fn has_sprites_for(&self, state: State) -> bool {
        self.sprites_for(state).next().is_some()
    }

    /// Width and height from the `<Size>` tables at a screen size (0 or
    /// missing = not set).
    pub fn size_at(&self, width: u32, height: u32) -> (Option<f32>, Option<f32>) {
        let w = pick_size(&self.widths, width, height).filter(|v| *v > 0.0);
        let h = pick_size(&self.heights, width, height).filter(|v| *v > 0.0);
        (w, h)
    }
}

/// One UI style file of a package (`ui-style.md` §1.1).
pub struct StyleSource<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Priority of the owning package (0 = highest).
    pub priority: usize,
    /// Resolves content paths of this file.
    pub resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
}

/// Everything UI style files define besides fonts.
#[derive(Debug, Clone, Default)]
pub struct StyleRegistry {
    styles: HashMap<String, Arc<ComponentStyle>>,
    colors: HashMap<String, Color>,
    sprites: HashMap<String, UiSprite>,
    sheets: HashMap<String, SpriteSheet>,
    cursors: HashMap<CursorKind, CursorSprite>,
}

/// A sprite-sheet slot: the sprite and its grid (`columns`, `rows`).
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteSheet {
    /// The whole sheet.
    pub sprite: UiSprite,
    /// Columns (at least 1).
    pub columns: u32,
    /// Rows (at least 1).
    pub rows: u32,
}

/// The cursor states of the `Cursor` slot (`ui-style.md` §1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CursorKind {
    /// Arrow.
    #[default]
    Default,
    /// Over buttons and list items.
    Hand,
    /// Over draggable list items.
    Move,
    /// Over text boxes.
    IBeam,
    /// While a list item is dragged.
    Dragging,
    /// Busy.
    Waiting,
    /// Busy, in the background.
    WaitingBackground,
}

impl CursorKind {
    /// Parses a `state` value ignoring case; unknown → `Default`.
    pub fn parse(value: &str) -> Self {
        [
            Self::Default,
            Self::Hand,
            Self::Move,
            Self::IBeam,
            Self::Dragging,
            Self::Waiting,
            Self::WaitingBackground,
        ]
        .into_iter()
        .find(|k| format!("{k:?}").eq_ignore_ascii_case(value.trim()))
        .unwrap_or_default()
    }
}

/// A cursor sprite and its origin (fraction of the source size).
#[derive(Debug, Clone, PartialEq)]
pub struct CursorSprite {
    /// The sprite.
    pub sprite: SpriteDef,
    /// The hot spot as a fraction of the sprite size.
    pub origin: [f32; 2],
}

/// Where an element of a style file lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Font,
    Sprite,
    SpriteSheet,
    Color,
    Cursor,
    Component,
}

fn classify(name: &str) -> Slot {
    if font_slot(name).is_some() {
        Slot::Font
    } else if SPRITE_SLOTS.iter().any(|s| s.eq_ignore_ascii_case(name)) {
        Slot::Sprite
    } else if SPRITE_SHEET_SLOTS
        .iter()
        .any(|s| s.eq_ignore_ascii_case(name))
    {
        Slot::SpriteSheet
    } else if gui_color_slots().any(|(s, _)| s.eq_ignore_ascii_case(name)) {
        Slot::Color
    } else if name.eq_ignore_ascii_case("cursor") {
        Slot::Cursor
    } else {
        Slot::Component
    }
}

/// The winning element for each name: an override from the highest-priority
/// package, else the base.
struct Ranked<'a> {
    bases: HashMap<String, (usize, &'a Element)>,
    overrides: HashMap<String, (usize, usize, &'a Element)>,
}

impl<'a> Ranked<'a> {
    fn new() -> Self {
        Self {
            bases: HashMap::default(),
            overrides: HashMap::default(),
        }
    }

    fn add(&mut self, file: usize, priority: usize, element: &'a Element, is_override: bool) {
        let key = element.name.to_ascii_lowercase();
        if is_override {
            match self.overrides.get(&key) {
                Some((p, _, _)) if *p <= priority => {}
                _ => {
                    self.overrides.insert(key, (priority, file, element));
                }
            }
        } else {
            match self.bases.entry(key) {
                std::collections::hash_map::Entry::Occupied(_) => {
                    tracing::warn!("UI style {} already exists; try overriding", element.name);
                }
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert((file, element));
                }
            }
        }
    }

    fn winners(self) -> HashMap<String, (usize, &'a Element)> {
        let mut out = self.bases;
        for (key, (_, file, element)) in self.overrides {
            out.insert(key, (file, element));
        }
        out
    }
}

fn visit<'a>(element: &'a Element, is_override: bool, f: &mut dyn FnMut(&'a Element, bool)) {
    if element.is("override") || element.is("style") {
        let flag = is_override || element.is("override");
        for child in &element.children {
            visit(child, flag, f);
        }
    } else {
        f(element, is_override);
    }
}

impl StyleRegistry {
    /// Every texture file the styles can draw in `language`, sorted and
    /// without repeats (the GUI preload list, `docs/adr/0027-interface-hitches.md`).
    /// Files that only the styles named in `without` draw are left out.
    pub fn texture_files(&self, language: &str, without: &[&str]) -> Vec<Arc<Path>> {
        let wanted = |name: &str| !without.iter().any(|w| w.eq_ignore_ascii_case(name));
        fn add(out: &mut Vec<Arc<Path>>, sprite: &SpriteDef, language: &str) {
            if let (Some(t), _) = sprite.for_language(language) {
                out.push(Arc::clone(t));
            }
        }
        fn style(out: &mut Vec<Arc<Path>>, s: &ComponentStyle, language: &str) {
            for (_, sprite) in &s.sprites {
                add(out, &sprite.sprite, language);
            }
            for child in s.children.values() {
                style(out, child, language);
            }
        }
        let mut out = Vec::new();
        for (_, s) in self.styles.iter().filter(|(name, _)| wanted(name)) {
            style(&mut out, s, language);
        }
        for (_, s) in self.sprites.iter().filter(|(name, _)| wanted(name)) {
            add(&mut out, &s.sprite, language);
        }
        for s in self.sheets.values() {
            add(&mut out, &s.sprite.sprite, language);
        }
        for c in self.cursors.values() {
            add(&mut out, &c.sprite, language);
        }
        out.sort();
        out.dedup();
        out
    }

    /// Builds the registry from all UI style files of the enabled packages.
    pub fn build(files: &[StyleSource<'_>]) -> Self {
        let mut colors = Ranked::new();
        let mut sprites = Ranked::new();
        let mut sheets = Ranked::new();
        let mut styles = Ranked::new();
        let mut cursors = Ranked::new();
        for (index, file) in files.iter().enumerate() {
            visit(
                file.root,
                false,
                &mut |element, is_override| match classify(&element.name) {
                    Slot::Color => colors.add(index, file.priority, element, is_override),
                    Slot::Sprite => sprites.add(index, file.priority, element, is_override),
                    Slot::Component => styles.add(index, file.priority, element, is_override),
                    Slot::Cursor => cursors.add(index, file.priority, element, is_override),
                    Slot::SpriteSheet => sheets.add(index, file.priority, element, is_override),
                    Slot::Font => {}
                },
            );
        }
        // Colours first, so styles can refer to them (`gui.<Name>`).
        let mut color_map: HashMap<String, Color> = gui_color_slots()
            .map(|(name, c)| (name.to_ascii_lowercase(), c))
            .collect();
        for (key, (_, element)) in colors.winners() {
            let value = element
                .attr("color")
                .map_or(Ok(Color::WHITE), |v| parse_color(v, &|_| None));
            color_map.insert(key, value.unwrap_or(Color::WHITE));
        }
        let gui = |name: &str| color_map.get(&name.to_ascii_lowercase()).copied();
        let sprite_map = sprites
            .winners()
            .into_iter()
            .filter_map(|(key, (file, element))| {
                let sprite = element.child("sprite").unwrap_or(element);
                Some((key, UiSprite::parse(sprite, files.get(file)?.resolve)))
            })
            .collect();
        let sheet_map = sheets
            .winners()
            .into_iter()
            .filter_map(|(key, (file, element))| {
                let count = |name: &str| {
                    element
                        .attr(name)
                        .and_then(|v| v.trim().parse::<u32>().ok())
                        .unwrap_or(1)
                        .max(1)
                };
                Some((
                    key,
                    SpriteSheet {
                        sprite: UiSprite::parse(element, files.get(file)?.resolve),
                        columns: count("columns"),
                        rows: count("rows"),
                    },
                ))
            })
            .collect();
        let style_map = styles
            .winners()
            .into_iter()
            .filter_map(|(key, (file, element))| {
                let style = ComponentStyle::parse(element, files.get(file)?.resolve, &gui);
                Some((key, Arc::new(style)))
            })
            .collect();
        let mut cursor_map = HashMap::default();
        for (_, (file, element)) in cursors.winners() {
            let Some(source) = files.get(file) else {
                continue;
            };
            for sprite in element.children_named("sprite") {
                let kind = CursorKind::parse(sprite.attr("state").unwrap_or(""));
                let origin = sprite
                    .attr("origin")
                    .map(|v| {
                        let mut it = v
                            .split(',')
                            .map(|p| values::parse_f32(p.trim()).unwrap_or(0.0));
                        [it.next().unwrap_or(0.0), it.next().unwrap_or(0.0)]
                    })
                    .unwrap_or([0.0, 0.0]);
                cursor_map.insert(
                    kind,
                    CursorSprite {
                        sprite: SpriteDef::parse(sprite, source.resolve),
                        origin,
                    },
                );
            }
        }
        Self {
            styles: style_map,
            colors: color_map,
            sprites: sprite_map,
            sheets: sheet_map,
            cursors: cursor_map,
        }
    }

    /// The cursor sprite of a state, if the styles define it.
    pub fn cursor(&self, kind: CursorKind) -> Option<&CursorSprite> {
        self.cursors.get(&kind)
    }

    /// A component style by name (case-insensitive).
    pub fn style(&self, name: &str) -> Option<&Arc<ComponentStyle>> {
        self.styles.get(&name.to_ascii_lowercase())
    }

    /// A named UI colour, with the built-in fallbacks. The `gui.` prefix that
    /// data and rich text use is optional.
    pub fn color(&self, name: &str) -> Option<Color> {
        let name = name.to_ascii_lowercase();
        let slot = name.strip_prefix("gui.").unwrap_or(&name);
        self.colors.get(slot).copied()
    }

    /// A sprite slot (`UIGlow`, …).
    pub fn sprite(&self, name: &str) -> Option<&UiSprite> {
        self.sprites.get(&name.to_ascii_lowercase())
    }

    /// A sprite-sheet slot by name.
    pub fn sprite_sheet(&self, name: &str) -> Option<&SpriteSheet> {
        self.sheets.get(&name.to_ascii_lowercase())
    }

    /// Parses a colour value with this registry's named UI colours.
    pub fn parse_color(&self, value: &str) -> Result<Color, String> {
        parse_color(value, &|n| self.color(n))
    }

    /// Number of component styles.
    pub fn len(&self) -> usize {
        self.styles.len()
    }

    /// True if there are no component styles.
    pub fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }
}

/// Parses `x,y,w,h` (at least two components; missing ones are 0).
fn parse_rect(value: &str) -> Option<[i32; 4]> {
    let parts: Vec<i32> = value
        .split(',')
        .map(|p| values::parse_f32(p.trim()).map(|v| v as i32).unwrap_or(0))
        .collect();
    if parts.len() < 2 {
        return None;
    }
    let get = |i: usize| parts.get(i).copied().unwrap_or(0);
    Some([get(0), get(1), get(2), get(3)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn resolve(p: &str) -> Option<PathBuf> {
        Some(PathBuf::from(p))
    }

    #[test]
    fn dispatch_overrides_and_children() {
        let vanilla = Document::parse(
            r#"<style>
                 <Orange color="1,2,3,255"/>
                 <SubHeading file="x.otf"/>
                 <UIGlow><Sprite texture="glow.png"/></UIGlow>
                 <GUIButton color="gui.Orange" textcolor="16,34,33" padding="10,0,10,0" font="SubHeading" colortransition="smooth" fallbackstate="Toggle">
                   <Sprite texture="a.png" sourcerect="0,0,10,10" slice="2,2,8,8" state="Hover"/>
                   <Sprite texture="a.png" state="hover"/>
                   <Size maxresolution="1920,1080" height="35"/><Size height="3.4vh"/>
                   <GUITextBlock textcolor="White"/>
                 </GUIButton>
                 <style><GUIFrame color="255,255,255,242"/></style>
               </style>"#,
        )
        .unwrap();
        let modded =
            Document::parse(r#"<override><GUIFrame color="0,0,0,255"/></override>"#).unwrap();
        let registry = StyleRegistry::build(&[
            StyleSource {
                root: &vanilla.root,
                priority: 0,
                resolve: &resolve,
            },
            StyleSource {
                root: &modded.root,
                priority: 1,
                resolve: &resolve,
            },
        ]);
        assert_eq!(registry.color("ORANGE"), Some(Color::rgba(1, 2, 3, 255)));
        assert_eq!(registry.color("Red"), Some(Color::rgba(245, 105, 105, 255)));
        assert!(
            registry.style("SubHeading").is_none(),
            "fonts are not styles"
        );
        assert!(registry.sprite("uiglow").is_some());
        let button = registry.style("guibutton").unwrap();
        assert_eq!(
            button.color,
            Color::rgba(1, 2, 3, 255),
            "gui. colour resolved"
        );
        assert_eq!(registry.color("gui.Orange"), registry.color("Orange"));
        assert_eq!(registry.color("gui.orange"), Some(button.color));
        assert_eq!(registry.color("gui.NoSuchColour"), None);
        assert_eq!(button.hover_color, button.color);
        assert_eq!(button.text_color, Color::rgba(16, 34, 33, 255));
        assert_eq!(button.font, Some("SubHeadingFont"));
        assert_eq!(button.color_transition, Transition::Smooth);
        assert_eq!(button.fallback, Fallback::Toggle);
        assert_eq!(button.padding, [10.0, 0.0, 10.0, 0.0]);
        assert_eq!(button.sprites[0].0, Some(State::Hover));
        assert_eq!(
            button.sprites[1].0,
            Some(State::None),
            "state names are case-sensitive"
        );
        assert_eq!(button.sprites[0].1.slice, Some([2, 2, 8, 8]));
        assert!(button.sprites[0].1.tile, "tile defaults to true");
        assert_eq!(button.size_at(1920, 1080), (None, Some(35.0)));
        assert_eq!(button.size_at(2560, 1440), (None, Some(48.0)));
        assert_eq!(
            button.child("GUITextBlock").unwrap().text_color,
            Color::WHITE
        );
        assert_eq!(
            registry.style("GUIFrame").unwrap().color,
            Color::BLACK,
            "override from any package replaces the base"
        );
    }

    #[test]
    fn min_border_scale_pins_the_maximum() {
        let doc = Document::parse(r#"<Sprite texture="a.png" minborderscale="1"/>"#).unwrap();
        let sprite = UiSprite::parse(&doc.root, &resolve);
        assert_eq!(
            (sprite.min_border_scale, sprite.max_border_scale),
            (1.0, 1.0)
        );
        let doc = Document::parse(r#"<Sprite texture="a.png"/>"#).unwrap();
        let sprite = UiSprite::parse(&doc.root, &resolve);
        assert_eq!(
            (sprite.min_border_scale, sprite.max_border_scale),
            (0.1, 10.0)
        );
    }

    #[test]
    fn transitions() {
        assert_eq!(Transition::Smooth.apply(0.5), 0.5);
        assert_eq!(Transition::Exponential.apply(0.5), 0.25);
        assert!((Transition::EaseOut.apply(1.0) - 1.0).abs() < 1e-6);
    }
}

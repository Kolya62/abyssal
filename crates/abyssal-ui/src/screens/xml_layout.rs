// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building components from XML (credits, remote menu content).
//! Rules: `docs/specs/gui-layout.md` §11.

use std::path::PathBuf;

use abyssal_xml::{Element, values};

use crate::rect::{Anchor, ScaleBasis};
use crate::style::SpriteDef;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui};

/// What conditions and paths are checked against.
pub struct XmlContext<'a> {
    /// Active language identifier.
    pub language: &'a str,
    /// Target game version (major, minor, build, revision).
    pub game_version: [u32; 4],
    /// Dismissed notification identifiers.
    pub dismissed: &'a [String],
    /// Resolves content paths (textures).
    pub resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
}

/// Buttons created from XML that do something when clicked.
#[derive(Debug, Clone, Default)]
pub struct XmlLoaded {
    /// `Link` buttons and their URLs.
    pub links: Vec<(NodeId, String)>,
    /// Buttons with an `identifier` (dismissed when clicked).
    pub dismiss: Vec<(NodeId, String)>,
}

/// The value of an attribute whose name must match exactly (§11.4–11.5).
fn exact<'a>(e: &'a Element, name: &str) -> Option<&'a str> {
    e.attributes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

fn parse_version(v: &str) -> Result<[u32; 4], String> {
    let mut out = [0; 4];
    let parts: Vec<&str> = v.trim().split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return Err(format!("invalid version {v:?}"));
    }
    for (slot, part) in out.iter_mut().zip(parts) {
        *slot = part.parse().map_err(|_| format!("invalid version {v:?}"))?;
    }
    Ok(out)
}

/// Checks the `Conditional` children of an element (§11.2). An unparseable
/// version is an error that aborts the load.
fn conditions_pass(e: &Element, ctx: &XmlContext<'_>) -> Result<bool, String> {
    for cond in e.children.iter().filter(|c| c.is("conditional")) {
        if !condition(cond, ctx)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn condition(cond: &Element, ctx: &XmlContext<'_>) -> Result<bool, String> {
    for (name, value) in &cond.attributes {
        match name.to_ascii_lowercase().as_str() {
            "language" => {
                if !values::identifier_list(value).any(|l| l.eq_ignore_ascii_case(ctx.language)) {
                    return Ok(false);
                }
            }
            "gameversion" if ctx.game_version != parse_version(value)? => return Ok(false),
            "mingameversion" if ctx.game_version < parse_version(value)? => return Ok(false),
            "maxgameversion" if ctx.game_version > parse_version(value)? => return Ok(false),
            "identifierdismissed" => {
                if ctx
                    .dismissed
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(value.trim()))
                {
                    return Ok(false);
                }
            }
            // These decide at once (§11.2). Abyssal counts as a release build;
            // there is no launch statistic and no Steam subscription yet.
            "buildconfiguration" => return Ok(value.trim().eq_ignore_ascii_case("release")),
            "mingamelaunches" => {
                return Ok(value.trim().parse::<i64>().is_ok_and(|n| 0 > n));
            }
            "appsubscribed" | "appnotsubscribed" => return Ok(false),
            _ => {}
        }
    }
    Ok(true)
}

fn point(e: &Element, name: &str) -> Option<[i32; 2]> {
    exact(e, name).map(|v| {
        values::parse_vec2(v)
            .map(|[x, y]| [x as i32, y as i32])
            .unwrap_or([0, 0])
    })
}

fn vec2(e: &Element, name: &str) -> Option<[f32; 2]> {
    e.attr(name)
        .map(|v| values::parse_vec2(v).unwrap_or([0.0, 0.0]))
}

/// Rect attributes (§11.4).
fn rect_layout(e: &Element) -> Layout {
    let anchor = e
        .attr("anchor")
        .map_or(Some(Anchor::TopLeft), Anchor::parse_exact);
    let anchor = anchor.unwrap_or(Anchor::TopLeft);
    let pivot = e
        .attr("pivot")
        .map(|p| Anchor::parse_exact(p).unwrap_or(Anchor::TopLeft));
    let mut layout = match point(e, "absolutesize") {
        Some([w, h]) => Layout::abs(w, h),
        None => {
            let [w, h] = vec2(e, "relativesize").unwrap_or([1.0, 1.0]);
            Layout::rel(w, h)
        }
    };
    layout = layout.anchor(anchor);
    if let Some(p) = pivot {
        layout = layout.pivot(p);
    }
    let min = point(e, "minsize").unwrap_or([0, 0]);
    let max = point(e, "maxsize").unwrap_or([i32::MAX, i32::MAX]);
    layout = layout.limits(min, max);
    if let Some(b) = e.attr("scalebasis") {
        layout = layout.basis(ScaleBasis::parse(b));
    }
    if let Some([x, y]) = vec2(e, "relativeoffset") {
        layout = layout.rel_offset(x, y);
    }
    if let Some([x, y]) = vec2(e, "absoluteoffset") {
        layout = layout.offset(x as i32, y as i32);
    }
    layout
}

fn style_ref<'a>(e: &'a Element, default: StyleRef<'a>) -> StyleRef<'a> {
    match e.attr("style") {
        Some(s) if s.eq_ignore_ascii_case("null") => StyleRef::None,
        Some(s) => StyleRef::Named(s),
        None => default,
    }
}

/// The element's text: `text` (exact name) or the inner text; `\n` → newline.
fn element_text(e: &Element) -> String {
    exact(e, "text")
        .map_or_else(|| e.inner_text(), str::to_owned)
        .replace("\\n", "\n")
}

/// A font slot named with its `Font` suffix (§11.5); anything else → `Font`.
fn font_slot(name: &str) -> &'static str {
    abyssal_font::FONT_SLOTS
        .iter()
        .find(|s| s.eq_ignore_ascii_case(name.trim()))
        .copied()
        .unwrap_or("Font")
}

fn bool_attr(e: &Element, name: &str, default: bool) -> bool {
    e.attr(name)
        .map_or(default, |v| values::parse_bool(v).unwrap_or(default))
}

/// Loads every child of `root` into `parent`. An error aborts the rest; what
/// was created stays (§11.9).
pub fn load_children(
    ui: &mut Ui,
    parent: NodeId,
    root: &Element,
    ctx: &XmlContext<'_>,
) -> (XmlLoaded, Option<String>) {
    let mut out = XmlLoaded::default();
    for child in &root.children {
        if let Err(e) = load(ui, parent, child, ctx, &mut out) {
            tracing::warn!("UI layout: {e}");
            return (out, Some(e));
        }
    }
    (out, None)
}

fn load(
    ui: &mut Ui,
    parent: NodeId,
    e: &Element,
    ctx: &XmlContext<'_>,
    out: &mut XmlLoaded,
) -> Result<Option<NodeId>, String> {
    if e.is("conditional") || !conditions_pass(e, ctx)? {
        return Ok(None);
    }
    let layout = rect_layout(e);
    let name = e.name.to_ascii_lowercase();
    let id = match name.as_str() {
        "text" | "guitextblock" => text_block(ui, parent, e, layout),
        "gridtext" => {
            grid_text(ui, parent, e);
            return Ok(None);
        }
        "frame" | "guiframe" | "spacing" => {
            let default = if name == "spacing" {
                StyleRef::None
            } else {
                StyleRef::Default
            };
            ui.frame(Some(parent), layout, style_ref(e, default))
        }
        "button" | "guibutton" | "link" | "accordion" => {
            let align = exact(e, "textalignment").map_or(Alignment::CENTER, |a| {
                Alignment::parse(a, true).unwrap_or(Alignment::NONE)
            });
            let id = ui.button(
                Some(parent),
                layout,
                &element_text(e),
                align,
                style_ref(e, StyleRef::Default),
            );
            if name == "link"
                && let Some(url) = e.attr("url")
            {
                out.links.push((id, url.to_owned()));
            }
            if let Some(identifier) = e.attr("identifier") {
                out.dismiss.push((id, identifier.to_owned()));
            }
            if name == "accordion" {
                // Content goes into the button's parent, hidden (§11.7).
                for child in &e.children {
                    if let Some(c) = load(ui, parent, child, ctx, out)? {
                        ui.set_visible(c, false);
                        ui.set_ignore_layout(c, true);
                    }
                }
                return Ok(Some(id));
            }
            id
        }
        "listbox" | "guilistbox" => {
            let id = ui.list_box(Some(parent), layout, style_ref(e, StyleRef::Default));
            let content = ui.list_content(id);
            for child in &e.children {
                load(ui, content, child, ctx, out)?;
            }
            finish(ui, id, e);
            return Ok(Some(id));
        }
        "layoutgroup" | "guilayoutgroup" => {
            let horizontal = bool_attr(e, "ishorizontal", !bool_attr(e, "isvertical", true));
            let child_anchor = exact(e, "childanchor").map_or(Anchor::TopLeft, |a| {
                Anchor::parse_exact(a).unwrap_or(Anchor::TopLeft)
            });
            let id = ui.group(Some(parent), layout, horizontal, child_anchor);
            let rel = e
                .attr("relativespacing")
                .and_then(|v| values::parse_f32(v).ok())
                .unwrap_or(0.0);
            let abs = e
                .attr("absolutespacing")
                .and_then(|v| values::parse_i32(v).ok())
                .unwrap_or(0);
            ui.set_group(id, abs, rel, bool_attr(e, "stretch", false));
            id
        }
        "image" | "guiimage" => {
            if e.attr("url").is_some() {
                // Remote images are opt-in and not fetched here (ADR 0006).
                return Ok(None);
            }
            let mode = match e.attr("scaletofit").map(str::to_ascii_lowercase).as_deref() {
                Some("none") => ScaleMode::None,
                Some("scaletofitlargestextent") => ScaleMode::LargestExtent,
                _ => ScaleMode::SmallestExtent,
            };
            ui.image_sprite(Some(parent), layout, SpriteDef::parse(e, ctx.resolve), mode)
        }
        other => return Err(format!("unknown UI element <{other}>")),
    };
    for child in &e.children {
        load(ui, id, child, ctx, out)?;
    }
    finish(ui, id, e);
    Ok(Some(id))
}

/// Attributes handled after the children (§11.5–11.6).
fn finish(ui: &mut Ui, id: NodeId, e: &Element) {
    if let Some(tip) = e.attr("tooltip") {
        ui.set_tooltip(id, Some(tip.to_owned()));
    }
    let h = bool_attr(e, "autoscalehorizontal", false);
    let v = bool_attr(e, "autoscalevertical", false);
    if h || v {
        ui.set_auto_scale(id, h, v);
    }
}

fn text_block(ui: &mut Ui, parent: NodeId, e: &Element, layout: Layout) -> NodeId {
    let text = element_text(e);
    let align = e.attr("alignment").map_or(
        if text.contains('\n') {
            Alignment::LEFT
        } else {
            Alignment::CENTER
        },
        |a| Alignment::parse(a, false).unwrap_or(Alignment::NONE),
    );
    let style = style_ref(e, StyleRef::Default);
    let id = ui.text(Some(parent), layout, &text, align, style);
    let font = e.attr("font").map(font_slot);
    ui.set_text_options(id, font, bool_attr(e, "wrap", true), None);
    if let Some(c) = exact(e, "color").and_then(|v| ui.resources().styles.parse_color(v).ok()) {
        ui.set_text_color(id, c);
    }
    if let Some(scale) = e.attr("scale").and_then(|v| values::parse_f32(v).ok()) {
        ui.set_text_scale(id, scale);
    }
    if ui.rect(id).h == 0 {
        ui.fit_text_height(id);
    }
    ui.set_fixed_size(id, true);
    id
}

/// Rows of three cells from a comma-separated text (§11.8).
fn grid_text(ui: &mut Ui, parent: NodeId, e: &Element) {
    let text = element_text(e);
    let cells: Vec<&str> = text.split(',').map(str::trim).collect();
    let width = (ui.rect(parent).w as f32 * 0.7) as i32;
    for row in cells.chunks(3) {
        let first = ui.text(
            Some(parent),
            Layout::abs(width, 0).anchor(Anchor::TopCenter),
            row[0],
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.fit_text_height(first);
        for (cell, (anchor, align)) in row.iter().skip(1).zip([
            (Anchor::Center, Alignment::CENTER),
            (Anchor::CenterRight, Alignment::CENTER_RIGHT),
        ]) {
            ui.text(
                Some(first),
                Layout::rel(1.0, 1.0).anchor(anchor),
                cell,
                align,
                StyleRef::Default,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn ctx<'a>(resolve: &'a dyn Fn(&str) -> Option<PathBuf>) -> XmlContext<'a> {
        XmlContext {
            language: "English",
            game_version: [1, 15, 40, 0],
            dismissed: &[],
            resolve,
        }
    }

    #[test]
    fn conditionals() {
        let resolve = |_: &str| None;
        let c = ctx(&resolve);
        let check = |xml: &str| {
            let doc = Document::parse(xml).unwrap();
            conditions_pass(&doc.root, &c)
        };
        assert_eq!(
            check(r#"<T><Conditional language="English,German"/></T>"#),
            Ok(true)
        );
        assert_eq!(
            check(r#"<T><Conditional language="Russian"/></T>"#),
            Ok(false)
        );
        assert_eq!(
            check(r#"<T><Conditional mingameversion="1.15.0.0"/></T>"#),
            Ok(true)
        );
        assert_eq!(
            check(r#"<T><Conditional maxgameversion="1.14"/></T>"#),
            Ok(false)
        );
        assert!(check(r#"<T><Conditional gameversion="x.y"/></T>"#).is_err());
        // Decides at once: later attributes are not checked.
        assert_eq!(
            check(r#"<T><Conditional buildconfiguration="release" language="Russian"/></T>"#),
            Ok(true)
        );
        assert_eq!(
            check(r#"<T><Conditional mingamelaunches="20" buildconfiguration="release"/></T>"#),
            Ok(false)
        );
    }

    #[test]
    fn exact_attribute_names_and_fonts() {
        let doc = Document::parse(r#"<Text AbsoluteSize="5,5" absolutesize="7,8"/>"#).unwrap();
        assert_eq!(point(&doc.root, "absolutesize"), Some([7, 8]));
        assert_eq!(font_slot("smallfont"), "SmallFont");
        assert_eq!(font_slot("small"), "Font");
        assert_eq!(font_slot("VideoTitleFont"), "Font");
        assert_eq!(
            element_text(&Document::parse(r#"<T text="a\nb">x</T>"#).unwrap().root),
            "a\nb"
        );
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Shared machinery of the session records: source forms, value reading
//! with reports, and writing that keeps unchanged value text.
//! Rules: `docs/specs/save-format.md` §12.2–§12.4.

use abyssal_xml::format::{bool_x, double_x, float_s, float_x, parse_double_any, parse_float_any};
use abyssal_xml::lossless::strip_invalid_chars;
use abyssal_xml::{RawElement, values};

/// How serious a reported problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Data kept or defaulted; the original would also go on.
    Warning,
    /// The original logs a console error here.
    Error,
}

/// A problem found while reading or writing a session document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// Severity.
    pub level: Level,
    /// Where: element path like `SinglePlayerCampaign/crew/Character[2]`.
    pub path: String,
    /// What.
    pub message: String,
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

/// Collects issues with the current element path.
#[derive(Debug, Default)]
pub(crate) struct Ctx {
    pub issues: Vec<Issue>,
    path: Vec<String>,
}

impl Ctx {
    pub fn enter(&mut self, name: String) {
        self.path.push(name);
    }

    pub fn leave(&mut self) {
        self.path.pop();
    }

    fn push(&mut self, level: Level, message: String) {
        let path = self.path.join("/");
        match level {
            Level::Warning => tracing::warn!("save: {path}: {message}"),
            Level::Error => tracing::error!("save: {path}: {message}"),
        }
        self.issues.push(Issue {
            level,
            path,
            message,
        });
    }

    pub fn warn(&mut self, message: impl Into<String>) {
        self.push(Level::Warning, message.into());
    }

    pub fn error(&mut self, message: impl Into<String>) {
        self.push(Level::Error, message.into());
    }
}

/// The source form of a record: its element with unknown attributes and
/// unknown children in place, and holes where the known children were
/// (`save-format.md` §12.2). The default is "no source": a record created
/// by Abyssal, written in the original's layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Source {
    el: Option<RawElement>,
    /// Holes left by known children: (child index, kind rank).
    known: Vec<(usize, u8)>,
}

impl Source {
    /// The source element (known children cut out), if any.
    pub fn element(&self) -> Option<&RawElement> {
        self.el.as_ref()
    }

    /// Sets an attribute this crate does not know (a plugin's).
    pub fn set_attr(&mut self, name: &str, value: &str) {
        self.made().set_attr(name, value);
    }

    /// Puts a child this crate does not know in the place of the one with
    /// its name, or at the end.
    pub fn set_child(&mut self, child: RawElement) {
        let el = self.made();
        let old = el.elements().find(|(_, c)| c.is(child.name()));
        match old.map(|(i, _)| i) {
            Some(i) => {
                el.fill(i, child);
            }
            None => el.push(child),
        }
    }

    fn made(&mut self) -> &mut RawElement {
        // Its record gives it its name.
        self.el.get_or_insert_with(|| RawElement::new("record"))
    }

    /// Unknown child elements kept from the source.
    pub fn extra_children(&self) -> impl Iterator<Item = &RawElement> {
        self.el.iter().flat_map(|e| e.elements().map(|(_, c)| c))
    }
}

/// A known child cut out of its parent: slot index, kind rank, element.
pub(crate) struct Cut {
    pub slot: usize,
    pub rank: u8,
    pub el: RawElement,
}

/// Cuts the known children (those `rank` classifies) out of `el`.
pub(crate) fn split(
    mut el: RawElement,
    rank: impl Fn(&RawElement) -> Option<u8>,
) -> (Source, Vec<Cut>) {
    let mut cuts = Vec::new();
    let mut known = Vec::new();
    let indices: Vec<(usize, u8)> = el
        .elements()
        .filter_map(|(i, c)| rank(c).map(|r| (i, r)))
        .collect();
    for (slot, r) in indices {
        if let Some(child) = el.take_element(slot) {
            known.push((slot, r));
            cuts.push(Cut {
                slot,
                rank: r,
                el: child,
            });
        }
    }
    (
        Source {
            el: Some(el),
            known,
        },
        cuts,
    )
}

/// A source with no known children (leaf records).
pub(crate) fn leaf(el: RawElement) -> Source {
    Source {
        el: Some(el),
        known: Vec::new(),
    }
}

/// Builds a record's element from its source.
pub(crate) struct Out {
    pub el: RawElement,
    ranks: Vec<Option<u8>>,
    fresh: Vec<(u8, RawElement)>,
}

impl Out {
    /// Starts from the source (renamed to `name`) or a new element.
    pub fn new(src: &Source, name: &str) -> Self {
        let mut el = src.el.clone().unwrap_or_else(|| RawElement::new(name));
        el.set_name(name);
        let mut ranks = vec![None; el.children().len()];
        for (i, r) in &src.known {
            if let Some(slot) = ranks.get_mut(*i) {
                *slot = Some(*r);
            }
        }
        Self {
            el,
            ranks,
            fresh: Vec::new(),
        }
    }

    fn put(&mut self, name: &str, text: String, same: impl Fn(&str) -> bool) {
        if self.el.attr(name).is_some_and(same) {
            return;
        }
        self.el.set_attr(name, text);
    }

    /// A string attribute (§12.4: invalid XML characters stripped).
    pub fn string(&mut self, name: &str, v: &str) {
        let v = match strip_invalid_chars(v) {
            Some(clean) => {
                tracing::error!("save: removed invalid XML characters from attribute {name}");
                clean
            }
            None => v.to_owned(),
        };
        self.put(name, v.clone(), |cur| cur == v);
    }

    /// An int attribute (both paths write the same text).
    pub fn int(&mut self, name: &str, v: i64) {
        self.put(name, v.to_string(), |cur| {
            values::parse_i32(cur).is_ok_and(|c| i64::from(c) == v)
                || cur.trim().parse::<i64>() == Ok(v)
        });
    }

    /// A boolean attribute, path X.
    pub fn bool_x(&mut self, name: &str, v: bool) {
        self.put(name, bool_x(v).to_owned(), |cur| {
            values::parse_bool(cur) == Ok(v)
        });
    }

    /// A float attribute, path X.
    pub fn float_x(&mut self, name: &str, v: f32) {
        self.put(name, float_x(v), |cur| same_f32(parse_float_any(cur), v));
    }

    /// A float attribute, path S.
    pub fn float_s(&mut self, name: &str, v: f32) {
        self.put(name, float_s(v), |cur| same_f32(parse_float_any(cur), v));
    }

    /// A double attribute, path X.
    pub fn double_x(&mut self, name: &str, v: f64) {
        self.put(name, double_x(v), |cur| {
            parse_double_any(cur)
                .is_some_and(|c| c.to_bits() == v.to_bits() || (c.is_nan() && v.is_nan()))
        });
    }

    /// Writes `v` when `Some`, removes the attribute otherwise.
    pub fn opt<T>(&mut self, name: &str, v: Option<T>, write: impl FnOnce(&mut Self, &str, T)) {
        match v {
            Some(v) => write(self, name, v),
            None => {
                self.el.remove_attr(name);
            }
        }
    }

    /// Removes an attribute (legacy forms, states the original does not write).
    pub fn remove(&mut self, name: &str) {
        self.el.remove_attr(name);
    }

    /// Places a known child: back into its source slot, or (new records)
    /// after the last child of the same or an earlier kind (§12.3).
    pub fn child(&mut self, rank: u8, slot: Option<usize>, el: RawElement) {
        if let Some(i) = slot
            && self.ranks.get(i).copied().flatten() == Some(rank)
            && self.el.children().get(i).is_some_and(
                |c| matches!(&c.node, abyssal_xml::lossless::RawNode::Element(e) if e.is_hole()),
            )
        {
            self.el.fill(i, el);
            return;
        }
        self.fresh.push((rank, el));
    }

    fn filled(&self, i: usize) -> bool {
        self.el.children().get(i).is_some_and(
            |c| matches!(&c.node, abyssal_xml::lossless::RawNode::Element(e) if !e.is_hole()),
        )
    }

    /// The finished element.
    pub fn finish(mut self) -> RawElement {
        for (rank, el) in std::mem::take(&mut self.fresh) {
            let after = (0..self.ranks.len())
                .rev()
                .find(|&i| self.ranks[i].is_some_and(|r| r <= rank) && self.filled(i))
                .map(|i| i + 1);
            let before = || {
                (0..self.ranks.len())
                    .find(|&i| self.ranks[i].is_some_and(|r| r > rank) && self.filled(i))
            };
            let at = after.or_else(before).unwrap_or(self.ranks.len());
            self.el.insert(at, el);
            self.ranks.insert(at, Some(rank));
        }
        self.el.drop_holes();
        self.el
    }
}

fn same_f32(cur: Option<f32>, v: f32) -> bool {
    cur.is_some_and(|c| c.to_bits() == v.to_bits() || (c.is_nan() && v.is_nan()))
}

// ---- reading -------------------------------------------------------------------

/// A string attribute; missing or empty gives `None` (`xml-reading.md` §4).
pub(crate) fn text<'a>(el: &'a RawElement, name: &str) -> Option<&'a str> {
    el.attr(name).filter(|v| !v.is_empty())
}

/// A string attribute or the empty string.
pub(crate) fn string(el: &RawElement, name: &str) -> String {
    text(el, name).unwrap_or_default().to_owned()
}

/// Int by the attribute helper: missing → default; malformed → error, default.
pub(crate) fn int(ctx: &mut Ctx, el: &RawElement, name: &str, default: i32) -> i32 {
    match el.attr(name) {
        None => default,
        Some(v) => values::parse_i32(v).unwrap_or_else(|e| {
            ctx.error(format!("{name}: {e}"));
            default
        }),
    }
}

/// Boolean by the attribute helper: missing → default; malformed → error and
/// false (`xml-reading.md` §4.1).
pub(crate) fn boolean(ctx: &mut Ctx, el: &RawElement, name: &str, default: bool) -> bool {
    match el.attr(name) {
        None => default,
        Some(v) => values::parse_bool(v).unwrap_or_else(|e| {
            ctx.error(format!("{name}: {e}"));
            false
        }),
    }
}

/// Float by the attribute helper (special values of both paths accepted).
pub(crate) fn float(ctx: &mut Ctx, el: &RawElement, name: &str, default: f32) -> f32 {
    match el.attr(name) {
        None => default,
        Some(v) => parse_float_any(v).unwrap_or_else(|| {
            ctx.error(format!("{name}: invalid float {v:?}"));
            default
        }),
    }
}

/// Double by the attribute helper.
pub(crate) fn double(ctx: &mut Ctx, el: &RawElement, name: &str, default: f64) -> f64 {
    match el.attr(name) {
        None => default,
        Some(v) => parse_double_any(v).unwrap_or_else(|| {
            ctx.error(format!("{name}: invalid double {v:?}"));
            default
        }),
    }
}

/// A vector2 (`x,y`, float text).
pub(crate) fn vec2(ctx: &mut Ctx, el: &RawElement, name: &str) -> Option<[f32; 2]> {
    el.attr(name).map(|v| {
        values::parse_vec2(v).unwrap_or_else(|e| {
            ctx.error(format!("{name}: {e}"));
            [0.0; 2]
        })
    })
}

/// Vector text, path S.
pub(crate) fn vec2_text(v: [f32; 2]) -> String {
    format!("{},{}", float_s(v[0]), float_s(v[1]))
}

/// Writes a vector attribute, keeping equal source text.
pub(crate) fn put_vec2(out: &mut Out, name: &str, v: [f32; 2]) {
    let same = out
        .el
        .attr(name)
        .and_then(|cur| values::parse_vec2(cur).ok())
        .is_some_and(|c| same_f32(Some(c[0]), v[0]) && same_f32(Some(c[1]), v[1]));
    if !same {
        out.el.set_attr(name, vec2_text(v));
    }
}

/// An int list (`a,b,c`); bad items are reported and skipped.
pub(crate) fn int_list(ctx: &mut Ctx, el: &RawElement, name: &str) -> Vec<i32> {
    let Some(v) = el.attr(name) else {
        return Vec::new();
    };
    v.split(',')
        .filter(|s| !s.trim().is_empty())
        .filter_map(|s| match s.trim().parse::<i32>() {
            Ok(n) => Some(n),
            Err(_) => {
                ctx.error(format!("{name}: invalid integer {s:?}"));
                None
            }
        })
        .collect()
}

/// Writes an int list, keeping equal source text.
pub(crate) fn put_int_list(out: &mut Out, name: &str, v: &[i32]) {
    let text = v.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
    let same = out.el.attr(name).is_some_and(|cur| {
        let parsed: Vec<Option<i32>> = cur
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().parse().ok())
            .collect();
        parsed.len() == v.len() && parsed.iter().zip(v).all(|(a, b)| *a == Some(*b))
    });
    if !same {
        out.el.set_attr(name, text);
    }
}

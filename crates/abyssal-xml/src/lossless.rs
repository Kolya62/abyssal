// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Lossless XML documents: parsing and writing back an unchanged document
//! reproduces its bytes exactly (BOM, declaration, line breaks, indentation,
//! attribute order, quotes and value text). Edited parts are written in the
//! original's indented form.
//! Rules: `docs/specs/save-format.md` §4.1, §12.3, §12.4.
//!
//! Layout model: every child node carries the whitespace before it (its
//! *lead*); an element keeps the whitespace before its end tag (*trailing*).
//! `None` in either place means "generated": a line break plus the
//! indentation of the node's depth, as the original's writer does. An element
//! with an empty name is a *hole*: it is written as nothing, together with its
//! lead. Holes let a caller cut known children out of an element, keep the
//! rest, and later put records back at the same positions.

use crate::tree::{Document, Element, XmlError};

/// A lossless XML document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawDocument {
    /// Raw text before the root element: BOM (as `U+FEFF`), declaration,
    /// comments and whitespace.
    pub prolog: String,
    /// The root element.
    pub root: RawElement,
    /// Raw text after the root's end tag.
    pub epilog: String,
    /// Line break used for generated layout (detected from the source).
    pub newline: String,
    /// One level of indentation for generated layout (detected from the source).
    pub indent: String,
}

/// One attribute with the raw pieces of its source form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawAttr {
    /// Name as written.
    pub name: String,
    /// Decoded value.
    value: String,
    /// The source text between the quotes; `None` once the value changed
    /// (the value is then escaped when written).
    raw: Option<String>,
    /// Whitespace before the name.
    lead: String,
    /// The text between name and opening quote (`=`, maybe with spaces).
    eq: String,
    /// Quote character.
    quote: char,
}

impl RawAttr {
    fn new(name: &str, value: String) -> Self {
        Self {
            name: name.to_owned(),
            value,
            raw: None,
            lead: " ".to_owned(),
            eq: "=".to_owned(),
            quote: '"',
        }
    }

    /// The decoded value.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// The value text as it appears between the quotes in the source, if
    /// unchanged since parsing.
    pub fn source_text(&self) -> Option<&str> {
        self.raw.as_deref()
    }
}

/// A child node with the whitespace before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawChild {
    /// Whitespace before the node; `None` = generated layout.
    pub lead: Option<String>,
    /// The node.
    pub node: RawNode,
}

/// A node inside an element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawNode {
    /// A child element.
    Element(RawElement),
    /// Text that is not whitespace only, raw (entities not decoded).
    Text(String),
    /// A comment, processing instruction or CDATA section, raw.
    Markup(String),
}

/// An element that remembers its source form.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawElement {
    name: String,
    attrs: Vec<RawAttr>,
    /// Whitespace before `>` or `/>`; `None` = generated (` ` before `/>`).
    tag_end: Option<String>,
    children: Vec<RawChild>,
    /// Whitespace before the end tag; `None` = generated.
    trailing: Option<String>,
    /// Raw end tag (`</name>`); `None` = self-closing while childless.
    end_tag: Option<String>,
}

/// Output layout for generated parts.
#[derive(Debug, Clone, Copy)]
pub struct Layout<'a> {
    /// Line break.
    pub newline: &'a str,
    /// One indentation level.
    pub indent: &'a str,
}

/// The platform line break the original's writer uses (`save-format.md` §4.1).
pub fn platform_newline() -> &'static str {
    if cfg!(windows) { "\r\n" } else { "\n" }
}

/// The declaration the original writes before a session document.
pub const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>";

impl RawDocument {
    /// A new document with BOM and declaration (the session document form of
    /// `save-format.md` §4.1), platform line breaks and two-space indentation.
    pub fn with_declaration(root: RawElement) -> Self {
        let newline = platform_newline();
        Self {
            prolog: format!("\u{feff}{DECLARATION}{newline}"),
            root,
            epilog: String::new(),
            newline: newline.to_owned(),
            indent: "  ".to_owned(),
        }
    }

    /// A new document without declaration or BOM (the embedded submarine
    /// form of `save-format.md` §4.2).
    pub fn bare(root: RawElement) -> Self {
        Self {
            prolog: String::new(),
            root,
            epilog: String::new(),
            newline: platform_newline().to_owned(),
            indent: "  ".to_owned(),
        }
    }

    /// Parses raw bytes (UTF-8, with or without BOM).
    pub fn parse_bytes(bytes: &[u8]) -> Result<Self, XmlError> {
        let text = std::str::from_utf8(bytes).map_err(|e| XmlError {
            message: format!("file is not valid UTF-8: {e}"),
            line: 0,
            column: 0,
        })?;
        Self::parse(text)
    }

    /// Parses text. The document is validated by the same parser as
    /// [`Document::parse`], so both accept exactly the same input.
    pub fn parse(text: &str) -> Result<Self, XmlError> {
        Document::parse(text)?;
        let mut lexer = Lexer { s: text, pos: 0 };
        let prolog_end = lexer.prolog_end()?;
        let prolog = text[..prolog_end].to_owned();
        lexer.pos = prolog_end;
        let root = lexer.element()?;
        let epilog = text[lexer.pos..].to_owned();
        let (newline, indent) = detect_layout(&root);
        Ok(Self {
            prolog,
            root,
            epilog,
            newline,
            indent,
        })
    }

    /// The layout for generated parts.
    pub fn layout(&self) -> Layout<'_> {
        Layout {
            newline: &self.newline,
            indent: &self.indent,
        }
    }

    /// Writes the document as text.
    pub fn write(&self) -> String {
        let mut out = String::with_capacity(4096);
        out.push_str(&self.prolog);
        self.root.write_to(&mut out, 0, self.layout());
        out.push_str(&self.epilog);
        out
    }

    /// Writes the document as UTF-8 bytes (a BOM in the prolog is kept).
    pub fn to_bytes(&self) -> Vec<u8> {
        self.write().into_bytes()
    }
}

/// Line break and indentation unit from the root's first indented child.
fn detect_layout(root: &RawElement) -> (String, String) {
    let lead = root.children.iter().find_map(|c| {
        c.lead
            .as_deref()
            .filter(|l| l.contains('\n'))
            .map(str::to_owned)
    });
    match lead {
        Some(lead) => {
            let nl_at = lead.rfind('\n').unwrap_or(0);
            let newline = if lead[..nl_at].ends_with('\r') {
                "\r\n"
            } else {
                "\n"
            };
            let indent = lead[nl_at + 1..].to_owned();
            let indent = if indent.is_empty() {
                "  ".to_owned()
            } else {
                indent
            };
            (newline.to_owned(), indent)
        }
        None => (platform_newline().to_owned(), "  ".to_owned()),
    }
}

impl RawElement {
    /// A new childless element (written self-closing).
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    /// Element name as written.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Renames the element (the end tag follows).
    pub fn set_name(&mut self, name: &str) {
        if self.name != name {
            self.name = name.to_owned();
            if self.end_tag.is_some() {
                self.end_tag = Some(format!("</{name}>"));
            }
        }
    }

    /// True if the name equals `name`, ignoring ASCII case.
    pub fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    /// True for a hole (see the module docs).
    pub fn is_hole(&self) -> bool {
        self.name.is_empty()
    }

    /// Attributes in order.
    pub fn attrs(&self) -> &[RawAttr] {
        &self.attrs
    }

    /// An attribute value by name, ignoring ASCII case (first match).
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .map(|a| a.value.as_str())
    }

    /// An attribute value by exact name.
    pub fn attr_exact(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.value.as_str())
    }

    /// Sets an attribute (name matched ignoring ASCII case). An existing
    /// attribute keeps its position, name spelling and, if the value is
    /// unchanged, its source text; a new one is appended.
    pub fn set_attr(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        match self
            .attrs
            .iter_mut()
            .find(|a| a.name.eq_ignore_ascii_case(name))
        {
            Some(a) => {
                if a.value != value {
                    a.value = value;
                    a.raw = None;
                }
            }
            None => self.attrs.push(RawAttr::new(name, value)),
        }
    }

    /// Removes every attribute named `name` (ASCII case ignored); true if any.
    pub fn remove_attr(&mut self, name: &str) -> bool {
        let before = self.attrs.len();
        self.attrs.retain(|a| !a.name.eq_ignore_ascii_case(name));
        self.attrs.len() != before
    }

    /// Keeps only the attributes for which `keep` returns true.
    pub fn retain_attrs(&mut self, mut keep: impl FnMut(&RawAttr) -> bool) {
        self.attrs.retain(|a| keep(a));
    }

    /// Child nodes.
    pub fn children(&self) -> &[RawChild] {
        &self.children
    }

    /// Child nodes, mutable.
    pub fn children_mut(&mut self) -> &mut Vec<RawChild> {
        &mut self.children
    }

    /// Child elements (holes excluded) with their index in [`Self::children`].
    pub fn elements(&self) -> impl Iterator<Item = (usize, &RawElement)> {
        self.children
            .iter()
            .enumerate()
            .filter_map(|(i, c)| match &c.node {
                RawNode::Element(e) if !e.is_hole() => Some((i, e)),
                _ => None,
            })
    }

    /// The first child element named `name` (ASCII case ignored).
    pub fn child(&self, name: &str) -> Option<&RawElement> {
        self.elements().map(|(_, e)| e).find(|e| e.is(name))
    }

    /// Appends a child element with generated layout.
    pub fn push(&mut self, element: RawElement) {
        self.insert(self.children.len(), element);
    }

    /// Inserts a child element at `index` of [`Self::children`] with
    /// generated layout.
    pub fn insert(&mut self, index: usize, element: RawElement) {
        let index = index.min(self.children.len());
        self.children.insert(
            index,
            RawChild {
                lead: None,
                node: RawNode::Element(element),
            },
        );
    }

    /// Takes the child element at `index` out, leaving a hole. `None` if
    /// that child is not an element.
    pub fn take_element(&mut self, index: usize) -> Option<RawElement> {
        match self.children.get_mut(index).map(|c| &mut c.node) {
            Some(RawNode::Element(e)) => Some(std::mem::take(e)),
            _ => None,
        }
    }

    /// Puts an element into the child slot `index` (a hole or any element),
    /// keeping the slot's lead. False if `index` is out of range.
    pub fn fill(&mut self, index: usize, element: RawElement) -> bool {
        match self.children.get_mut(index) {
            Some(child) => {
                child.node = RawNode::Element(element);
                true
            }
            None => false,
        }
    }

    /// Removes holes and, when no child is left, returns to the self-closing
    /// form, as the original writes childless elements.
    pub fn drop_holes(&mut self) {
        self.children
            .retain(|c| !matches!(&c.node, RawNode::Element(e) if e.is_hole()));
        if self.children.is_empty() && self.end_tag.is_some() {
            self.end_tag = None;
            self.trailing = None;
            self.tag_end = None;
        }
    }

    /// Forgets the source layout of this element and its descendants (for an
    /// element moved to another depth).
    pub fn reset_layout(&mut self) {
        self.trailing = None;
        for child in &mut self.children {
            child.lead = None;
            if let RawNode::Element(e) = &mut child.node {
                e.reset_layout();
            }
        }
    }

    /// Converts into the plain [`Element`] tree (comments dropped, text
    /// decoded).
    pub fn to_element(&self) -> Element {
        let mut out = Element {
            name: self.name.clone(),
            attributes: self
                .attrs
                .iter()
                .map(|a| (a.name.clone(), a.value.clone()))
                .collect(),
            ..Element::default()
        };
        for child in &self.children {
            match &child.node {
                RawNode::Element(e) if !e.is_hole() => out.children.push(e.to_element()),
                RawNode::Text(t) => {
                    let slot = match out.children.last_mut() {
                        Some(previous) => &mut previous.tail,
                        None => &mut out.text,
                    };
                    slot.get_or_insert_with(String::new)
                        .push_str(&decode(t, false));
                }
                RawNode::Markup(m) => {
                    if let Some(cdata) = m
                        .strip_prefix("<![CDATA[")
                        .and_then(|m| m.strip_suffix("]]>"))
                    {
                        let slot = match out.children.last_mut() {
                            Some(previous) => &mut previous.tail,
                            None => &mut out.text,
                        };
                        slot.get_or_insert_with(String::new).push_str(cdata);
                    }
                }
                RawNode::Element(_) => {}
            }
        }
        out
    }

    /// Writes this element alone at depth 0 with the given layout.
    pub fn write(&self, layout: Layout<'_>) -> String {
        let mut out = String::new();
        self.write_to(&mut out, 0, layout);
        out
    }

    fn has_content(&self) -> bool {
        self.children
            .iter()
            .any(|c| !matches!(&c.node, RawNode::Element(e) if e.is_hole()))
    }

    fn write_to(&self, out: &mut String, depth: usize, layout: Layout<'_>) {
        out.push('<');
        out.push_str(&self.name);
        for a in &self.attrs {
            out.push_str(&a.lead);
            out.push_str(&a.name);
            out.push_str(&a.eq);
            out.push(a.quote);
            match &a.raw {
                Some(raw) => out.push_str(raw),
                None => escape_attr_into(out, &a.value, a.quote),
            }
            out.push(a.quote);
        }
        let content = self.has_content();
        if !content && self.end_tag.is_none() {
            out.push_str(self.tag_end.as_deref().unwrap_or(" "));
            out.push_str("/>");
            return;
        }
        if self.end_tag.is_some() {
            out.push_str(self.tag_end.as_deref().unwrap_or(""));
        }
        out.push('>');
        for child in &self.children {
            if let RawNode::Element(e) = &child.node
                && e.is_hole()
            {
                continue;
            }
            match &child.lead {
                Some(lead) => out.push_str(lead),
                None => push_indent(out, depth + 1, layout),
            }
            match &child.node {
                RawNode::Element(e) => e.write_to(out, depth + 1, layout),
                RawNode::Text(t) | RawNode::Markup(t) => out.push_str(t),
            }
        }
        match &self.trailing {
            Some(t) => out.push_str(t),
            None if content => push_indent(out, depth, layout),
            None => {}
        }
        match &self.end_tag {
            Some(end) => out.push_str(end),
            None => {
                out.push_str("</");
                out.push_str(&self.name);
                out.push('>');
            }
        }
    }
}

fn push_indent(out: &mut String, depth: usize, layout: Layout<'_>) {
    out.push_str(layout.newline);
    for _ in 0..depth {
        out.push_str(layout.indent);
    }
}

/// Escapes an attribute value like the original's XML writer
/// (`save-format.md` §4.1): `& < > "` as entities, tab and line breaks as
/// character references; `'` is escaped only inside single quotes.
pub fn escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    escape_attr_into(&mut out, value, '"');
    out
}

fn escape_attr_into(out: &mut String, value: &str, quote: char) {
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' if quote == '\'' => out.push_str("&apos;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
}

/// True for characters XML 1.0 allows in a document.
pub fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// `value` without the characters XML 1.0 forbids (`save-format.md` §4.1);
/// `None` when nothing had to be removed.
pub fn strip_invalid_chars(value: &str) -> Option<String> {
    value
        .chars()
        .any(|c| !is_xml_char(c))
        .then(|| value.chars().filter(|c| is_xml_char(*c)).collect())
}

/// Decodes entity and character references; in attribute values literal
/// tabs and line breaks become spaces (XML attribute-value normalisation).
fn decode(raw: &str, attribute: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        if c == '&'
            && let Some(end) = rest.find(';')
        {
            let entity = &rest[1..end];
            let decoded = match entity {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => entity
                    .strip_prefix("#x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            };
            if let Some(d) = decoded {
                out.push(d);
                rest = &rest[end + 1..];
                continue;
            }
        }
        if c == '\r' {
            // Line-end normalisation: CR LF and lone CR become LF.
            rest = rest.strip_prefix("\r\n").unwrap_or(&rest[1..]);
            out.push(if attribute { ' ' } else { '\n' });
            continue;
        }
        out.push(if attribute && matches!(c, '\t' | '\n') {
            ' '
        } else {
            c
        });
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n')
}

/// Scanner over a document already validated by the tree parser; it still
/// reports instead of panicking on anything unexpected.
struct Lexer<'a> {
    s: &'a str,
    pos: usize,
}

impl Lexer<'_> {
    fn error(&self, message: &str) -> XmlError {
        let line = self.s[..self.pos.min(self.s.len())].matches('\n').count() + 1;
        XmlError {
            message: message.to_owned(),
            line: u32::try_from(line).unwrap_or(u32::MAX),
            column: 0,
        }
    }

    fn rest(&self) -> &str {
        &self.s[self.pos..]
    }

    /// Byte offset of the root start tag.
    fn prolog_end(&mut self) -> Result<usize, XmlError> {
        loop {
            let Some(off) = self.rest().find('<') else {
                return Err(self.error("no root element"));
            };
            self.pos += off;
            let r = self.rest();
            let close = if r.starts_with("<?") {
                "?>"
            } else if r.starts_with("<!--") {
                "-->"
            } else if r.starts_with("<!") {
                return Err(self.error("document type declarations are not supported"));
            } else {
                return Ok(self.pos);
            };
            self.skip_past(close)?;
        }
    }

    fn skip_past(&mut self, close: &str) -> Result<(), XmlError> {
        match self.rest().find(close) {
            Some(off) => {
                self.pos += off + close.len();
                Ok(())
            }
            None => Err(self.error("unterminated markup")),
        }
    }

    fn take_while(&mut self, f: impl Fn(u8) -> bool) -> &str {
        let start = self.pos;
        let bytes = self.s.as_bytes();
        while self.pos < bytes.len() && f(bytes[self.pos]) {
            self.pos += 1;
        }
        &self.s[start..self.pos]
    }

    /// Parses a start tag at `pos`; returns the element and whether it is
    /// self-closing.
    fn start_tag(&mut self) -> Result<(RawElement, bool), XmlError> {
        self.pos += 1;
        let name = self
            .take_while(|b| !is_ws(b) && b != b'/' && b != b'>')
            .to_owned();
        let mut element = RawElement::new(&name);
        loop {
            let ws = self.take_while(is_ws).to_owned();
            let r = self.rest();
            if r.starts_with("/>") {
                self.pos += 2;
                element.tag_end = Some(ws);
                return Ok((element, true));
            }
            if r.starts_with('>') {
                self.pos += 1;
                element.tag_end = Some(ws);
                return Ok((element, false));
            }
            if r.is_empty() || ws.is_empty() {
                return Err(self.error("malformed start tag"));
            }
            let attr_name = self.take_while(|b| !is_ws(b) && b != b'=').to_owned();
            let eq = self.take_while(|b| is_ws(b) || b == b'=').to_owned();
            let quote = match self.rest().chars().next() {
                Some(q @ ('"' | '\'')) => q,
                _ => return Err(self.error("attribute value without quotes")),
            };
            self.pos += 1;
            let Some(len) = self.rest().find(quote) else {
                return Err(self.error("unterminated attribute value"));
            };
            let raw = self.rest()[..len].to_owned();
            self.pos += len + 1;
            element.attrs.push(RawAttr {
                name: attr_name,
                value: decode(&raw, true),
                raw: Some(raw),
                lead: ws,
                eq,
                quote,
            });
        }
    }

    /// Parses the element starting at `pos` with all its content.
    fn element(&mut self) -> Result<RawElement, XmlError> {
        let (root, closed) = self.start_tag()?;
        if closed {
            return Ok(root);
        }
        // Each open element with its lead inside its parent.
        let mut stack: Vec<(RawElement, Option<String>)> = vec![(root, None)];
        loop {
            let text_start = self.pos;
            let Some(off) = self.rest().find('<') else {
                return Err(self.error("unexpected end of document"));
            };
            self.pos += off;
            let text = &self.s[text_start..self.pos];
            let whitespace = text.bytes().all(is_ws);
            let Some((top, _)) = stack.last_mut() else {
                return Err(self.error("unbalanced tags"));
            };
            let lead = if whitespace {
                Some(text.to_owned())
            } else {
                top.children.push(RawChild {
                    lead: Some(String::new()),
                    node: RawNode::Text(text.to_owned()),
                });
                Some(String::new())
            };
            let r = self.rest();
            if r.starts_with("</") {
                let start = self.pos;
                self.skip_past(">")?;
                let (mut done, done_lead) =
                    stack.pop().ok_or_else(|| self.error("unbalanced tags"))?;
                done.trailing = lead;
                done.end_tag = Some(self.s[start..self.pos].to_owned());
                match stack.last_mut() {
                    Some((parent, _)) => {
                        parent.children.push(RawChild {
                            lead: done_lead,
                            node: RawNode::Element(done),
                        });
                    }
                    None => return Ok(done),
                }
                continue;
            }
            let markup_close = if r.starts_with("<!--") {
                Some("-->")
            } else if r.starts_with("<![CDATA[") {
                Some("]]>")
            } else if r.starts_with("<?") {
                Some("?>")
            } else {
                None
            };
            if let Some(close) = markup_close {
                let start = self.pos;
                self.skip_past(close)?;
                let markup = self.s[start..self.pos].to_owned();
                if let Some((top, _)) = stack.last_mut() {
                    top.children.push(RawChild {
                        lead,
                        node: RawNode::Markup(markup),
                    });
                }
                continue;
            }
            let (child, closed) = self.start_tag()?;
            if closed {
                if let Some((top, _)) = stack.last_mut() {
                    top.children.push(RawChild {
                        lead,
                        node: RawNode::Element(child),
                    });
                }
            } else {
                stack.push((child, lead));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<Root a=\"1\" b = 'x &amp; &quot;y&quot;'>\n  <!-- note -->\n  <Empty />\n  <Open></Open>\n  <T>text &lt;here&gt;<b/>tail</T>\n  <Deep k=\"v\">\n    <Leaf n=\"&#xA;\"/>\n  </Deep>\n</Root>";

    #[test]
    fn unchanged_documents_write_back_byte_for_byte() {
        for text in [
            SAMPLE,
            &SAMPLE.replace('\n', "\r\n"),
            "<a/>",
            "<a\n  x=\"1\"\n/>\n\n",
            "<?xml version=\"1.0\"?><a><![CDATA[<x>]]><?pi d?></a>",
        ] {
            let doc = RawDocument::parse(text).expect("valid");
            assert_eq!(doc.write(), text);
        }
    }

    #[test]
    fn detects_layout() {
        let doc = RawDocument::parse(&SAMPLE.replace('\n', "\r\n")).expect("valid");
        assert_eq!(doc.newline, "\r\n");
        assert_eq!(doc.indent, "  ");
    }

    #[test]
    fn decoded_values_match_the_tree_parser() {
        let raw = RawDocument::parse(SAMPLE).expect("valid");
        let tree = Document::parse(SAMPLE).expect("valid");
        assert_eq!(raw.root.to_element().attributes, tree.root.attributes);
        assert_eq!(raw.root.attr("B"), Some("x & \"y\""));
        let leaf = raw
            .root
            .child("deep")
            .and_then(|d| d.child("leaf"))
            .expect("leaf");
        assert_eq!(leaf.attr("n"), Some("\n"));
        let t = raw.root.child("t").expect("t").to_element();
        let expected = tree.root.child("t").expect("t");
        assert_eq!(t.inner_text(), expected.inner_text());
        assert_eq!(t.children[0].tail, expected.children[0].tail);
    }

    #[test]
    fn edits_touch_only_what_changed() {
        let mut doc = RawDocument::parse(SAMPLE).expect("valid");
        doc.root.set_attr("A", "1");
        assert_eq!(doc.write(), SAMPLE, "same value keeps the source text");
        doc.root.set_attr("a", "x<\"\t");
        doc.root.set_attr("new", "n");
        let out = doc.write();
        assert!(
            out.contains("<Root a=\"x&lt;&quot;&#x9;\" b = 'x &amp; &quot;y&quot;' new=\"n\">")
        );
        let mut doc = RawDocument::parse(SAMPLE).expect("valid");
        let empty = doc
            .root
            .elements()
            .find(|(_, e)| e.is("empty"))
            .map(|(i, _)| i)
            .expect("empty");
        let mut child = RawElement::new("C");
        child.set_attr("v", "1");
        if let Some(RawNode::Element(e)) =
            doc.root.children_mut().get_mut(empty).map(|c| &mut c.node)
        {
            e.push(child.clone());
            e.push(child);
        }
        assert!(
            doc.write()
                .contains("  <Empty>\n    <C v=\"1\" />\n    <C v=\"1\" />\n  </Empty>\n"),
            "{}",
            doc.write()
        );
    }

    #[test]
    fn holes_are_skipped_and_refilled() {
        let mut doc = RawDocument::parse(SAMPLE).expect("valid");
        let (deep, _) = doc
            .root
            .elements()
            .find(|(_, e)| e.is("deep"))
            .expect("deep");
        let taken = doc.root.take_element(deep).expect("element");
        assert!(!doc.write().contains("Deep"));
        assert!(doc.write().contains("</T>\n</Root>"));
        doc.root.fill(deep, taken);
        assert_eq!(doc.write(), SAMPLE);
        let mut leafless = RawDocument::parse("<a>\n  <b />\n</a>").expect("valid");
        leafless.root.take_element(0);
        leafless.root.drop_holes();
        assert_eq!(leafless.write(), "<a />");
    }

    #[test]
    fn fresh_documents() {
        let mut root = RawElement::new("Gamesession");
        root.set_attr("x", "1");
        let mut child = RawElement::new("sub");
        child.set_attr("name", "Orca");
        let mut owned = RawElement::new("ownedsubmarines");
        owned.push(child);
        root.push(owned);
        root.push(RawElement::new("permadeaths"));
        let mut doc = RawDocument::with_declaration(root);
        doc.newline = "\n".to_owned();
        assert_eq!(
            // The line of the declaration ends as the system's lines do.
            doc.write().replace("\r\n", "\n"),
            "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<Gamesession x=\"1\">\n  <ownedsubmarines>\n    <sub name=\"Orca\" />\n  </ownedsubmarines>\n  <permadeaths />\n</Gamesession>"
        );
    }

    #[test]
    fn invalid_characters() {
        assert_eq!(strip_invalid_chars("ok\tÿ😀"), None);
        assert_eq!(
            strip_invalid_chars("a\u{1}b\u{FFFF}").as_deref(),
            Some("ab")
        );
    }

    #[test]
    fn rejects_what_the_tree_parser_rejects() {
        assert!(RawDocument::parse("<a><b></a>").is_err());
        assert!(RawDocument::parse("<!DOCTYPE a><a/>").is_err());
    }
}

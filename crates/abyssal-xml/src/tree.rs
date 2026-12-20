// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Owned XML tree built from `roxmltree`.

use std::fmt;

/// Error while parsing an XML document.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub struct XmlError {
    /// What went wrong.
    pub message: String,
    /// 1-based line, if known.
    pub line: u32,
    /// 1-based column, if known.
    pub column: u32,
}

impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} (line {}, column {})",
            self.message, self.line, self.column
        )
    }
}

/// A parsed XML document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    /// The root element.
    pub root: Element,
}

/// An XML element with its attributes, child elements and text.
///
/// Text follows the "text + tail" model: `text` is the text before the first
/// child, and each child's `tail` is the text right after it. Comments,
/// processing instructions and whitespace-only text are dropped, as the
/// original's reader does. Attribute order is kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Element {
    /// Element name as written in the file.
    pub name: String,
    /// Attributes in document order, names as written.
    pub attributes: Vec<(String, String)>,
    /// Child elements in document order.
    pub children: Vec<Element>,
    /// Text before the first child element (or all text if there are no children).
    pub text: Option<String>,
    /// Text after this element's end tag, up to the next sibling element.
    pub tail: Option<String>,
    /// 1-based line of the start tag.
    pub line: u32,
}

impl Document {
    /// Parses a document from raw bytes. A UTF-8 byte order mark is skipped.
    pub fn parse_bytes(bytes: &[u8]) -> Result<Self, XmlError> {
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let text = std::str::from_utf8(bytes).map_err(|e| XmlError {
            message: format!("file is not valid UTF-8: {e}"),
            line: 0,
            column: 0,
        })?;
        Self::parse(text)
    }

    /// Parses a document from text. A leading byte order mark is skipped.
    pub fn parse(text: &str) -> Result<Self, XmlError> {
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        // DTDs are rejected, like the original's content reader does.
        let doc = roxmltree::Document::parse(text).map_err(|e| {
            let pos = e.pos();
            XmlError {
                message: e.to_string(),
                line: pos.row,
                column: pos.col,
            }
        })?;
        let lines = LineIndex::new(text);
        Ok(Self {
            root: Element::from_node(&lines, doc.root_element()),
        })
    }
}

/// Byte offsets of line starts, for turning node offsets into line numbers in
/// O(log n). (`roxmltree::Document::text_pos_at` rescans from the start of the
/// text on every call, which is quadratic on large submarine files.)
struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    fn new(text: &str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self { starts }
    }

    /// 1-based line containing byte `offset`.
    fn line_of(&self, offset: usize) -> u32 {
        let line = self.starts.partition_point(|&start| start <= offset);
        u32::try_from(line).unwrap_or(u32::MAX)
    }
}

impl Element {
    fn from_node(lines: &LineIndex, node: roxmltree::Node<'_, '_>) -> Self {
        let mut element = Element {
            name: node.tag_name().name().to_owned(),
            attributes: node
                .attributes()
                .map(|a| (a.name().to_owned(), a.value().to_owned()))
                .collect(),
            children: Vec::new(),
            text: None,
            tail: None,
            line: lines.line_of(node.range().start),
        };
        for child in node.children() {
            if child.is_element() {
                element.children.push(Element::from_node(lines, child));
            } else if child.is_text()
                && let Some(text) = child.text()
                && !text.chars().all(char::is_whitespace)
            {
                let slot = match element.children.last_mut() {
                    Some(previous) => &mut previous.tail,
                    None => &mut element.text,
                };
                slot.get_or_insert_with(String::new).push_str(text);
            }
        }
        element
    }

    /// Returns true if the element name equals `name`, ignoring ASCII case.
    pub fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    /// Looks up an attribute by name, ignoring ASCII case.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Returns the first child element with the given name (ASCII case-insensitive).
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.is(name))
    }

    /// Iterates over child elements with the given name (ASCII case-insensitive).
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.is(name))
    }

    /// Text directly inside this element (not inside children), concatenated.
    pub fn direct_text(&self) -> String {
        let mut out = self.text.clone().unwrap_or_default();
        for child in &self.children {
            out.push_str(child.tail.as_deref().unwrap_or(""));
        }
        out
    }

    /// All text under this element, including nested elements, in document
    /// order (the original's element text).
    pub fn inner_text(&self) -> String {
        let mut out = String::new();
        self.push_inner_text(&mut out);
        out
    }

    fn push_inner_text(&self, out: &mut String) {
        out.push_str(self.text.as_deref().unwrap_or(""));
        for child in &self.children {
            child.push_inner_text(out);
            out.push_str(child.tail.as_deref().unwrap_or(""));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\u{FEFF}<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
        <ContentPackage Name=\"Test\" corepackage=\"False\">\n\
          <!-- comment -->\n\
          <Item file=\"a.xml\" />\n\
          <item file=\"b.xml\" />\n\
          <Text>hello <b>bold</b> world</Text>\n\
        </ContentPackage>";

    #[test]
    fn parses_with_bom_and_finds_names_case_insensitively() {
        let doc = Document::parse(SAMPLE).unwrap();
        let root = &doc.root;
        assert!(root.is("contentpackage"));
        assert_eq!(root.attr("name"), Some("Test"));
        assert_eq!(root.attr("CorePackage"), Some("False"));
        assert_eq!(root.children_named("ITEM").count(), 2);
        assert_eq!(root.child("item").unwrap().line, 4);
    }

    #[test]
    fn text_in_document_order() {
        let doc = Document::parse(SAMPLE).unwrap();
        let text = doc.root.child("text").unwrap();
        assert_eq!(text.direct_text(), "hello  world");
        assert_eq!(text.inner_text(), "hello bold world");
        // Whitespace-only text between elements is dropped.
        assert!(doc.root.text.is_none());
        assert!(doc.root.children.iter().all(|c| c.tail.is_none()));
    }

    #[test]
    fn rejects_dtd() {
        assert!(Document::parse("<!DOCTYPE a [<!ENTITY x \"y\">]><a>&x;</a>").is_err());
    }

    #[test]
    fn bom_in_bytes_is_skipped() {
        let doc = Document::parse_bytes(SAMPLE.as_bytes()).unwrap();
        assert!(doc.root.is("ContentPackage"));
    }

    #[test]
    fn reports_position_of_errors() {
        let err = Document::parse("<a>\n<b></a>").unwrap_err();
        assert_eq!(err.line, 2);
    }
}

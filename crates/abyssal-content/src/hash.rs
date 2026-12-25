// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Content package hashes, bit-exact with the original.
//! Rules: `docs/specs/content-hash.md`.

use std::fmt;

use md5::{Digest, Md5};

use crate::{ContentFileEntry, ContentPackage};

/// A 16-byte MD5 digest with the original's string form (uppercase hex).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Md5Hash(pub [u8; 16]);

/// Length of the short form shown in UIs and logs.
pub const SHORT_LEN: usize = 7;

impl Md5Hash {
    /// The blank hash (16 zero bytes), used for files whose content is ignored.
    pub const BLANK: Self = Self([0; 16]);

    /// MD5 of `bytes`.
    pub fn of(bytes: &[u8]) -> Self {
        Self(Md5::digest(bytes).into())
    }

    /// 32 uppercase hex characters.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02X}")).collect()
    }

    /// First 7 characters of [`Self::to_hex`].
    pub fn short(&self) -> String {
        let mut hex = self.to_hex();
        hex.truncate(SHORT_LEN);
        hex
    }

    /// Compares with a hash string the way the original does: ignoring case,
    /// after cutting the longer string to the length of the shorter one.
    /// Strings that are not 7–32 hex characters never match.
    pub fn matches_str(&self, other: &str) -> bool {
        let other = other.trim();
        if !(SHORT_LEN..=32).contains(&other.len()) || !other.chars().all(|c| c.is_ascii_hexdigit())
        {
            return false;
        }
        let ours = self.to_hex();
        ours[..other.len()].eq_ignore_ascii_case(other)
    }
}

impl fmt::Debug for Md5Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Md5Hash({})", self.to_hex())
    }
}

impl fmt::Display for Md5Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// How a content type's files contribute to the package hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileHashRule {
    /// Content ignored; the digest is [`Md5Hash::BLANK`].
    Blank,
    /// MD5 of the raw file bytes (submarine files).
    RawBytes,
    /// MD5 of the decoded text with all whitespace removed.
    TextWithoutWhitespace,
}

const BLANK_TYPES: &[&str] = &[
    "Other",
    "None",
    "UIStyle",
    "ServerExecutable",
    "Particles",
    "Sounds",
    "BackgroundCreaturePrefabs",
];

const SUBMARINE_TYPES: &[&str] = &[
    "Submarine",
    "BeaconStation",
    "NonPlayerSubmarine",
    "EnemySubmarine",
    "Outpost",
    "OutpostModule",
    "Wreck",
];

/// The hash rule for a content type (element name, any case).
pub fn rule_for(kind: &str) -> FileHashRule {
    if BLANK_TYPES.iter().any(|t| t.eq_ignore_ascii_case(kind)) {
        FileHashRule::Blank
    } else if SUBMARINE_TYPES.iter().any(|t| t.eq_ignore_ascii_case(kind)) {
        FileHashRule::RawBytes
    } else {
        FileHashRule::TextWithoutWhitespace
    }
}

/// Digest of one file's content under `rule`.
pub fn file_digest(rule: FileHashRule, bytes: &[u8]) -> Md5Hash {
    match rule {
        FileHashRule::Blank => Md5Hash::BLANK,
        FileHashRule::RawBytes => Md5Hash::of(bytes),
        FileHashRule::TextWithoutWhitespace => {
            let text: String = decode_text(bytes)
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            Md5Hash::of(text.as_bytes())
        }
    }
}

/// Decodes file bytes like .NET's `File.ReadAllText` with UTF-8 as the
/// default: a byte order mark selects UTF-8/16/32 and is dropped; otherwise
/// UTF-8. Invalid sequences become U+FFFD.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE, 0x00, 0x00]) {
        decode_utf32(rest, u32::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0x00, 0x00, 0xFE, 0xFF]) {
        decode_utf32(rest, u32::from_be_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        decode_utf16(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        decode_utf16(rest, u16::from_be_bytes)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn decode_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let (units, rest) = bytes.as_chunks::<2>();
    let mut text: String = char::decode_utf16(units.iter().map(|c| unit(*c)))
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    if !rest.is_empty() {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text
}

fn decode_utf32(bytes: &[u8], unit: fn([u8; 4]) -> u32) -> String {
    let (units, rest) = bytes.as_chunks::<4>();
    let mut text: String = units
        .iter()
        .map(|c| char::from_u32(unit(*c)).unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    if !rest.is_empty() {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text
}

/// The package hash: MD5 over the file digests (in [`ContentPackage::files`]
/// order, only files that loaded), then the name (if not empty), then the mod
/// version, with no separators.
pub fn package_hash<'a>(
    package: &ContentPackage,
    file_digests: impl IntoIterator<Item = (&'a ContentFileEntry, Md5Hash)>,
) -> Md5Hash {
    let mut md5 = Md5::new();
    for (_, digest) in file_digests {
        md5.update(digest.0);
    }
    if !package.name.is_empty() {
        md5.update(package.name.as_bytes());
    }
    md5.update(package.mod_version.as_bytes());
    Md5Hash(md5.finalize().into())
}

/// Hash of the enabled set: MD5 over each package hash (core first, then
/// regular packages in list order).
pub fn merged_hash<'a>(package_hashes: impl IntoIterator<Item = &'a Md5Hash>) -> Md5Hash {
    let mut md5 = Md5::new();
    for hash in package_hashes {
        md5.update(hash.0);
    }
    Md5Hash(md5.finalize().into())
}

/// Whether the original checks `expectedhash` for this package: only for
/// packages made for game version 1.1.0.0 or later (a missing version counts
/// as the running version).
pub fn expected_hash_applies(package: &ContentPackage) -> bool {
    package.expected_hash.is_some()
        && package
            .game_version
            .is_none_or(|v| v >= abyssal_core::GameVersion::new(1, 1, 0, 0))
}

/// The hash of a submarine, by which two machines tell that they have the same one: MD5 over the
/// file's XML as the original's XML writer prints it, without any whitespace
/// (`content-hash.md` §7).
pub fn submarine_hash(root: &abyssal_xml::Element) -> Md5Hash {
    let mut md5 = Md5::new();
    hash_element(root, &mut md5);
    Md5Hash(md5.finalize().into())
}

fn hash_element(e: &abyssal_xml::Element, md5: &mut Md5) {
    md5.update("<");
    hash_text(&e.name, false, md5);
    for (name, value) in &e.attributes {
        hash_text(name, false, md5);
        md5.update("=\"");
        hash_text(value, true, md5);
        md5.update("\"");
    }
    let text = e.text.as_deref().unwrap_or_default();
    if e.children.is_empty() && text.is_empty() {
        md5.update("/>");
        return;
    }
    md5.update(">");
    hash_text(text, false, md5);
    for child in &e.children {
        hash_element(child, md5);
        hash_text(child.tail.as_deref().unwrap_or_default(), false, md5);
    }
    md5.update("</");
    hash_text(&e.name, false, md5);
    md5.update(">");
}

fn hash_text(text: &str, attribute: bool, md5: &mut Md5) {
    let mut plain = 0;
    for (i, c) in text.char_indices() {
        let entity = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' if attribute => "&quot;",
            '\t' if attribute => "&#x9;",
            '\n' if attribute => "&#xA;",
            '\r' => "&#xD;",
            c if c.is_whitespace() => "",
            _ => continue,
        };
        md5.update(&text[plain..i]);
        md5.update(entity);
        plain = i + c.len_utf8();
    }
    md5.update(&text[plain..]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PackageOrigin;
    use abyssal_xml::Document;
    use std::path::Path;

    #[test]
    fn hex_forms() {
        let h = Md5Hash::of(b"");
        assert_eq!(h.to_hex(), "D41D8CD98F00B204E9800998ECF8427E");
        assert_eq!(h.short(), "D41D8CD");
        assert!(h.matches_str("d41d8cd"));
        assert!(h.matches_str("D41D8CD98F00B204E9800998ECF8427E"));
        assert!(!h.matches_str("D41D8C"), "shorter than 7 never matches");
        assert!(!h.matches_str("D41D8CE"));
        assert_eq!(Md5Hash::BLANK.to_hex(), "0".repeat(32));
    }

    #[test]
    fn rules_by_type() {
        assert_eq!(rule_for("uistyle"), FileHashRule::Blank);
        assert_eq!(rule_for("OutpostModule"), FileHashRule::RawBytes);
        assert_eq!(rule_for("Item"), FileHashRule::TextWithoutWhitespace);
        assert_eq!(
            rule_for("EconomySettings"),
            FileHashRule::TextWithoutWhitespace
        );
    }

    #[test]
    fn text_digest_ignores_whitespace_bom_and_line_endings() {
        let rule = FileHashRule::TextWithoutWhitespace;
        let compact = file_digest(rule, b"<a><b x=\"1\"/></a>");
        assert_eq!(compact, Md5Hash::of(b"<a><bx=\"1\"/></a>"));
        let spaced = file_digest(rule, b"\xEF\xBB\xBF<a>\r\n  <b x=\"1\" />\r\n</a>\n");
        assert_eq!(compact, spaced);
        // NBSP (U+00A0) and ideographic space (U+3000) are whitespace too.
        assert_eq!(
            file_digest(rule, "<a>\u{a0}\u{3000}</a>".as_bytes()),
            Md5Hash::of(b"<a></a>")
        );
        // Zero-width space is not whitespace.
        assert_ne!(
            file_digest(rule, "<a>\u{200b}</a>".as_bytes()),
            Md5Hash::of(b"<a></a>")
        );
    }

    #[test]
    fn decodes_utf16_and_utf32() {
        let utf16le: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("Да".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode_text(&utf16le), "Да");
        let utf32be: Vec<u8> = [0, 0, 0xFE, 0xFF]
            .into_iter()
            .chain(('Ж' as u32).to_be_bytes())
            .collect();
        assert_eq!(decode_text(&utf32be), "Ж");
        assert_eq!(decode_text(b"a\xFFb"), "a\u{FFFD}b");
    }

    #[test]
    fn package_hash_concatenates_digests_name_and_version() {
        let doc = Document::parse(
            r#"<contentpackage name="Mod" modversion=""><Item file="a.xml"/></contentpackage>"#,
        )
        .unwrap();
        let pkg = ContentPackage::from_element(
            &doc.root,
            Path::new("/m/filelist.xml"),
            PackageOrigin::Local,
        );
        let digest = Md5Hash::of(b"x");
        let mut expected = Vec::new();
        expected.extend_from_slice(&digest.0);
        expected.extend_from_slice(b"Mod1.0.0");
        assert_eq!(
            package_hash(&pkg, [(&pkg.files[0], digest)]),
            Md5Hash::of(&expected)
        );
    }
}

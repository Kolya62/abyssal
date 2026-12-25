// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Opening a submarine file by its extension.
//! Rules: `docs/specs/submarine-format.md` §1.1.

use std::path::{Path, PathBuf};

use abyssal_xml::{Document, RawDocument, XmlError};

use crate::save::{SaveError, inflate};

/// Why a submarine file could not be opened.
#[derive(Debug, thiserror::Error)]
pub enum SubFileError {
    /// The file cannot be read.
    #[error("cannot read {0}: {1}")]
    Io(PathBuf, std::io::Error),
    /// A `.sub` file that is not a valid gzip stream, or too large.
    #[error("loading submarine {0} failed: {1}")]
    Decompress(PathBuf, String),
    /// The XML is broken.
    #[error("loading submarine {0} failed: {1}")]
    Xml(PathBuf, XmlError),
    /// Neither `.sub`, `.xml` nor extension-less.
    #[error("unrecognized file extension: {0}")]
    Extension(PathBuf),
}

/// The path that is actually read: a path without an extension gets `.sub`
/// appended. `None` for an unsupported extension.
pub fn effective_path(path: &Path) -> Option<(PathBuf, bool)> {
    match path.extension().and_then(|e| e.to_str()) {
        // Matches original behaviour: the extension is compared
        // case-sensitively, so `.SUB` is "anything else".
        Some("sub") => Some((path.to_path_buf(), true)),
        Some("xml") => Some((path.to_path_buf(), false)),
        None => {
            let mut p = path.as_os_str().to_owned();
            p.push(".sub");
            Some((PathBuf::from(p), true))
        }
        Some(_) => None,
    }
}

/// Parses the bytes of a submarine file: gzip when `compressed`, else
/// plain XML.
pub fn parse_submarine_bytes(
    path: &Path,
    bytes: &[u8],
    compressed: bool,
) -> Result<Document, SubFileError> {
    let xml = text_of(path, bytes, compressed)?;
    Document::parse_bytes(&xml).map_err(|e| SubFileError::Xml(path.to_path_buf(), e))
}

fn text_of(path: &Path, bytes: &[u8], compressed: bool) -> Result<Vec<u8>, SubFileError> {
    if compressed {
        inflate(bytes).map_err(|e| match e {
            SaveError::Inflate(m) | SaveError::Corrupt(m) | SaveError::NameTooLong(m) => {
                SubFileError::Decompress(path.to_path_buf(), m)
            }
            SaveError::Io(p, e) => SubFileError::Io(p, e),
        })
    } else {
        Ok(bytes.to_vec())
    }
}

fn bytes_of(path: &Path) -> Result<(PathBuf, Vec<u8>, bool), SubFileError> {
    let (path, compressed) =
        effective_path(path).ok_or_else(|| SubFileError::Extension(path.to_path_buf()))?;
    let bytes = std::fs::read(&path).map_err(|e| SubFileError::Io(path.clone(), e))?;
    Ok((path, bytes, compressed))
}

/// Reads a submarine file from disk (the caller resolves letter case).
pub fn read_submarine_file(path: &Path) -> Result<Document, SubFileError> {
    let (path, bytes, compressed) = bytes_of(path)?;
    parse_submarine_bytes(&path, &bytes, compressed)
}

/// [`read_submarine_file`] for somebody who wants to change the document.
pub fn read_submarine_raw(path: &Path) -> Result<RawDocument, SubFileError> {
    let (path, bytes, compressed) = bytes_of(path)?;
    let xml = text_of(&path, &bytes, compressed)?;
    RawDocument::parse_bytes(&xml).map_err(|e| SubFileError::Xml(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extensions_choose_the_reader() {
        assert_eq!(
            effective_path(Path::new("a/b.sub")),
            Some((PathBuf::from("a/b.sub"), true))
        );
        assert_eq!(
            effective_path(Path::new("a/b.xml")),
            Some((PathBuf::from("a/b.xml"), false))
        );
        assert_eq!(
            effective_path(Path::new("a/b")),
            Some((PathBuf::from("a/b.sub"), true))
        );
        assert_eq!(effective_path(Path::new("a/b.SUB")), None);
    }

    #[test]
    fn plain_xml_named_sub_fails() {
        let xml = b"<Submarine/>";
        assert!(parse_submarine_bytes(Path::new("x.sub"), xml, true).is_err());
        assert!(parse_submarine_bytes(Path::new("x.xml"), xml, false).is_ok());
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(xml).unwrap();
        let bytes = gz.finish().unwrap();
        assert!(parse_submarine_bytes(Path::new("x.sub"), &bytes, true).is_ok());
    }
}

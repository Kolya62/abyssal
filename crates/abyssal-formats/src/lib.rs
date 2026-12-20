// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Original file formats that are more than plain XML.
//!
//! Submarine files (`.sub`): gzip-compressed XML. Save archives (`.save`):
//! [`save`].

pub mod dotnet_strings;
pub mod save;
pub mod sub_file;
pub mod sub_info;

use std::io::Read;

use abyssal_xml::{Document, XmlError};

/// Error while reading a compressed content file.
#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    /// The gzip stream is broken.
    #[error("cannot decompress: {0}")]
    Decompress(#[from] std::io::Error),
    /// The decompressed data is not valid XML.
    #[error("invalid XML: {0}")]
    Xml(#[from] XmlError),
}

/// gzip magic bytes.
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

/// Returns the bytes decompressed if they are gzip data, or unchanged otherwise.
///
/// Submarine files are normally gzip-compressed, but plain XML is accepted too
/// (some tools and mods write uncompressed files).
pub fn maybe_decompress(bytes: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>, FormatError> {
    if bytes.starts_with(&GZIP_MAGIC) {
        let mut out = Vec::with_capacity(bytes.len() * 8);
        flate2::read::GzDecoder::new(bytes).read_to_end(&mut out)?;
        Ok(out.into())
    } else {
        Ok(bytes.into())
    }
}

/// Parses a submarine file (`.sub`, compressed or not) into an XML document.
pub fn parse_sub(bytes: &[u8]) -> Result<Document, FormatError> {
    let xml = maybe_decompress(bytes)?;
    Ok(Document::parse_bytes(&xml)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const SUB: &str = "<Submarine name=\"Test\"><Hull ID=\"1\"/></Submarine>";

    #[test]
    fn reads_compressed_and_plain_subs() {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(SUB.as_bytes()).unwrap();
        let compressed = gz.finish().unwrap();

        for bytes in [compressed.as_slice(), SUB.as_bytes()] {
            let doc = parse_sub(bytes).unwrap();
            assert!(doc.root.is("submarine"));
            assert_eq!(doc.root.children_named("hull").count(), 1);
        }
    }

    #[test]
    fn broken_gzip_is_an_error() {
        assert!(matches!(
            parse_sub(&[0x1f, 0x8b, 0, 1, 2]),
            Err(FormatError::Decompress(_))
        ));
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A minimal, read-only reader of the user-string heap (`#US`) of a .NET
//! assembly: PE/COFF headers → CLI header → metadata root → stream
//! headers → the heap's length-prefixed UTF-16LE entries (ECMA-335
//! §II.24, PE/COFF specification). Nothing is executed; only the bytes the
//! caller passed are read.
//!
//! Used for the loading screen's readout strings, which are selected by
//! hash and never stored (ADR 0018, `docs/specs/loading-screen.md` §5.4).

/// Why a file is not a readable .NET assembly.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssemblyError {
    /// A header or table points outside the file.
    #[error("truncated or broken {0}")]
    Truncated(&'static str),
    /// A signature does not match.
    #[error("bad {0} signature")]
    Signature(&'static str),
    /// The file has no CLI header (not a managed assembly).
    #[error("no CLI header")]
    NotManaged,
    /// An RVA lies in no section.
    #[error("RVA {0:#x} is not in any section")]
    Rva(u32),
    /// The metadata has no `#US` stream.
    #[error("no #US stream")]
    NoUserStrings,
}

fn u16_at(b: &[u8], at: usize, what: &'static str) -> Result<u16, AssemblyError> {
    b.get(at..at + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or(AssemblyError::Truncated(what))
}

fn u32_at(b: &[u8], at: usize, what: &'static str) -> Result<u32, AssemblyError> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or(AssemblyError::Truncated(what))
}

/// A section's mapping of RVAs to file offsets.
#[derive(Debug, Clone, Copy)]
struct Section {
    rva: u32,
    size: u32,
    raw: u32,
    raw_size: u32,
}

fn to_offset(sections: &[Section], rva: u32) -> Result<usize, AssemblyError> {
    sections
        .iter()
        .find(|s| rva >= s.rva && rva - s.rva < s.size.max(s.raw_size))
        .and_then(|s| {
            let within = rva - s.rva;
            (within < s.raw_size).then(|| s.raw as usize + within as usize)
        })
        .ok_or(AssemblyError::Rva(rva))
}

/// The bytes of the `#US` heap of an assembly image.
pub fn user_string_heap(image: &[u8]) -> Result<&[u8], AssemblyError> {
    if image.get(..2) != Some(b"MZ") {
        return Err(AssemblyError::Signature("DOS"));
    }
    let pe = u32_at(image, 0x3c, "DOS header")? as usize;
    if image.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err(AssemblyError::Signature("PE"));
    }
    let coff = pe + 4;
    let section_count = usize::from(u16_at(image, coff + 2, "COFF header")?);
    let optional_size = usize::from(u16_at(image, coff + 16, "COFF header")?);
    let optional = coff + 20;
    let magic = u16_at(image, optional, "optional header")?;
    // Data directories: count and the first entry depend on PE32 / PE32+.
    let (count_at, dirs_at) = match magic {
        0x10b => (optional + 92, optional + 96),
        0x20b => (optional + 108, optional + 112),
        _ => return Err(AssemblyError::Signature("optional header")),
    };
    let dir_count = u32_at(image, count_at, "optional header")?;
    // The CLI header is data directory 14.
    if dir_count <= 14 {
        return Err(AssemblyError::NotManaged);
    }
    let cli_rva = u32_at(image, dirs_at + 14 * 8, "data directories")?;
    if cli_rva == 0 {
        return Err(AssemblyError::NotManaged);
    }
    let table = optional + optional_size;
    let mut sections = Vec::with_capacity(section_count);
    for i in 0..section_count {
        let at = table + i * 40;
        sections.push(Section {
            size: u32_at(image, at + 8, "section table")?,
            rva: u32_at(image, at + 12, "section table")?,
            raw_size: u32_at(image, at + 16, "section table")?,
            raw: u32_at(image, at + 20, "section table")?,
        });
    }
    let cli = to_offset(&sections, cli_rva)?;
    let meta_rva = u32_at(image, cli + 8, "CLI header")?;
    let meta = to_offset(&sections, meta_rva)?;
    if u32_at(image, meta, "metadata root")? != 0x424a_5342 {
        return Err(AssemblyError::Signature("metadata"));
    }
    let version_len = u32_at(image, meta + 12, "metadata root")? as usize;
    let flags_at = meta + 16 + version_len;
    let streams = usize::from(u16_at(image, flags_at + 2, "metadata root")?);
    let mut at = flags_at + 4;
    for _ in 0..streams {
        let offset = u32_at(image, at, "stream header")? as usize;
        let size = u32_at(image, at + 4, "stream header")? as usize;
        let name_start = at + 8;
        let name_len = image
            .get(name_start..)
            .and_then(|rest| rest.iter().take(32).position(|&c| c == 0))
            .ok_or(AssemblyError::Truncated("stream header"))?;
        let name = &image[name_start..name_start + name_len];
        // The name and its terminator are padded to four bytes.
        at = name_start + (name_len + 1).div_ceil(4) * 4;
        if name == b"#US" {
            return image
                .get(meta + offset..meta + offset + size)
                .ok_or(AssemblyError::Truncated("#US heap"));
        }
    }
    Err(AssemblyError::NoUserStrings)
}

/// Reads a compressed unsigned length (ECMA-335 §II.23.2): its value and
/// how many bytes it took.
fn compressed_len(b: &[u8]) -> Option<(usize, usize)> {
    let first = *b.first()?;
    if first & 0x80 == 0 {
        Some((usize::from(first), 1))
    } else if first & 0xc0 == 0x80 {
        let second = *b.get(1)?;
        Some(((usize::from(first & 0x3f) << 8) | usize::from(second), 2))
    } else if first & 0xe0 == 0xc0 {
        let rest = b.get(1..4)?;
        Some((
            (usize::from(first & 0x1f) << 24)
                | (usize::from(rest[0]) << 16)
                | (usize::from(rest[1]) << 8)
                | usize::from(rest[2]),
            4,
        ))
    } else {
        None
    }
}

/// The UTF-16LE bytes of every entry of a `#US` heap, in heap order; each
/// entry's final flag byte is left out. Stops at the first malformed entry.
pub fn user_strings(heap: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    // Entry 0 is the empty blob.
    let mut at = 1;
    while at < heap.len() {
        let Some((len, header)) = compressed_len(&heap[at..]) else {
            break;
        };
        let start = at + header;
        let Some(entry) = heap.get(start..start + len) else {
            break;
        };
        // Padding zeros at the end of the heap read as empty entries.
        if len > 0 {
            out.push(&entry[..len - 1]);
        }
        at = start + len;
    }
    out
}

/// Decodes UTF-16LE bytes (lossy).
pub fn decode_utf16le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// A `#US` heap with the given strings (flag byte 0).
    pub fn heap(strings: &[&str]) -> Vec<u8> {
        let mut h = vec![0u8];
        for s in strings {
            let bytes = utf16(s);
            let len = bytes.len() + 1;
            if len < 0x80 {
                h.push(len as u8);
            } else {
                h.push(0x80 | (len >> 8) as u8);
                h.push((len & 0xff) as u8);
            }
            h.extend(bytes);
            h.push(0);
        }
        while h.len() % 4 != 0 {
            h.push(0);
        }
        h
    }

    /// A hand-built PE32+ image with one section holding a CLI header and
    /// metadata with a `#Strings` stream and the given `#US` heap.
    pub fn image(us: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; 0x400];
        f[0..2].copy_from_slice(b"MZ");
        let pe = 0x80usize;
        f[0x3c..0x40].copy_from_slice(&(pe as u32).to_le_bytes());
        f[pe..pe + 4].copy_from_slice(b"PE\0\0");
        let coff = pe + 4;
        f[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        let opt_size = 112 + 16 * 8;
        f[coff + 16..coff + 18].copy_from_slice(&(opt_size as u16).to_le_bytes());
        let opt = coff + 20;
        f[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        f[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        // Section: RVA 0x2000 → file 0x200.
        let (sec_rva, sec_raw) = (0x2000u32, 0x200u32);
        let cli_rva = sec_rva;
        f[opt + 112 + 14 * 8..opt + 112 + 14 * 8 + 4].copy_from_slice(&cli_rva.to_le_bytes());
        let table = opt + opt_size;
        f[table..table + 8].copy_from_slice(b".text\0\0\0");
        let mut body = vec![0u8; 0x48];
        // CLI header: metadata at RVA sec + 0x48.
        body[0..4].copy_from_slice(&0x48u32.to_le_bytes());
        body[8..12].copy_from_slice(&(sec_rva + 0x48).to_le_bytes());
        let mut meta = Vec::new();
        meta.extend(0x424a_5342u32.to_le_bytes());
        meta.extend(1u16.to_le_bytes());
        meta.extend(1u16.to_le_bytes());
        meta.extend(0u32.to_le_bytes());
        let version = b"v4.0.30319\0\0";
        meta.extend((version.len() as u32).to_le_bytes());
        meta.extend(version);
        meta.extend(0u16.to_le_bytes());
        meta.extend(2u16.to_le_bytes());
        let strings_heap = b"\0abc\0\0\0\0";
        // Stream headers: #Strings (12 bytes of name), #US (4 bytes).
        let headers_len = 8 + 12 + 8 + 4;
        let data_start = meta.len() + headers_len;
        meta.extend((data_start as u32).to_le_bytes());
        meta.extend((strings_heap.len() as u32).to_le_bytes());
        meta.extend(b"#Strings\0\0\0\0");
        meta.extend(((data_start + strings_heap.len()) as u32).to_le_bytes());
        meta.extend((us.len() as u32).to_le_bytes());
        meta.extend(b"#US\0");
        meta.extend(strings_heap);
        meta.extend(us);
        body.extend(meta);
        let raw_size = body.len() as u32;
        f[table + 8..table + 12].copy_from_slice(&raw_size.to_le_bytes());
        f[table + 12..table + 16].copy_from_slice(&sec_rva.to_le_bytes());
        f[table + 16..table + 20].copy_from_slice(&raw_size.to_le_bytes());
        f[table + 20..table + 24].copy_from_slice(&sec_raw.to_le_bytes());
        f.truncate(sec_raw as usize);
        f.extend(body);
        f
    }

    #[test]
    fn reads_user_strings_of_a_hand_built_image() {
        let long = "x".repeat(100);
        let us = heap(&["Hello", "Привет", &long]);
        let img = image(&us);
        let found = user_string_heap(&img).unwrap();
        assert_eq!(found, us.as_slice());
        let strings: Vec<String> = user_strings(found)
            .into_iter()
            .map(decode_utf16le)
            .collect();
        assert_eq!(strings, ["Hello", "Привет", long.as_str()]);
    }

    #[test]
    fn broken_images_are_errors_not_panics() {
        assert_eq!(
            user_string_heap(b"XX"),
            Err(AssemblyError::Signature("DOS"))
        );
        let img = image(&heap(&["a"]));
        for cut in [0x40usize, 0x90, 0x150, 0x210, 0x260] {
            assert!(user_string_heap(&img[..cut]).is_err(), "cut at {cut}");
        }
        // Not managed: no CLI directory.
        let mut img = image(&heap(&["a"]));
        let at = 0x84 + 20 + 112 + 14 * 8;
        img[at..at + 4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(user_string_heap(&img), Err(AssemblyError::NotManaged));
        // A malformed length stops the walk.
        assert_eq!(user_strings(&[0, 0xff, 1, 2]), Vec::<&[u8]>::new());
        assert_eq!(user_strings(&[0, 9, 1]), Vec::<&[u8]>::new());
    }

    /// The installed assembly parses and has a large user-string heap
    /// (nothing is printed or stored).
    #[test]
    #[ignore = "needs ABYSSAL_GAME_DIR"]
    fn installed_assembly_has_user_strings() {
        let dir = std::env::var("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR");
        let bytes = std::fs::read(std::path::Path::new(&dir).join("Barotrauma.dll")).unwrap();
        let heap = user_string_heap(&bytes).unwrap();
        assert!(user_strings(heap).len() > 1000);
    }
}

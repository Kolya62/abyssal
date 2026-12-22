// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Submarine file headers: the root attributes of a `.sub` file that menus
//! show (name, price, class, tier, size, crew, preview image).
//! Rules: `docs/specs/campaign-setup.md` §2.1.

use std::path::{Path, PathBuf};

use abyssal_xml::{Element, values};

use crate::save::scan_root;

/// The submarine's `type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubType {
    /// A player submarine (default).
    Player,
    /// An outpost.
    Outpost,
    /// An outpost module.
    OutpostModule,
    /// A wreck.
    Wreck,
    /// A beacon station.
    BeaconStation,
    /// An AI-controlled (enemy) submarine.
    AiControlled,
    /// A ruin.
    Ruin,
}

impl SubType {
    fn parse(value: &str) -> Self {
        let v = value.trim();
        if v.eq_ignore_ascii_case("EnemySubmarine") {
            return Self::AiControlled;
        }
        // Matches original behaviour: names are case-sensitive here.
        match v {
            "Outpost" => Self::Outpost,
            "OutpostModule" => Self::OutpostModule,
            "Wreck" => Self::Wreck,
            "BeaconStation" => Self::BeaconStation,
            "AIControlled" => Self::AiControlled,
            "Ruin" => Self::Ruin,
            _ => Self::Player,
        }
    }
}

/// The submarine's `class`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubClass {
    /// No class (shuttles, non-player subs).
    Undefined,
    /// Scout.
    Scout,
    /// Attack.
    Attack,
    /// Transport.
    Transport,
    /// A numeric class without a name.
    Other(i32),
}

impl SubClass {
    fn parse(value: &str) -> Self {
        match value.trim() {
            "Scout" | "DeepDiver" => Self::Scout,
            "Attack" => Self::Attack,
            "Transport" => Self::Transport,
            "Undefined" => Self::Undefined,
            other => match other.parse::<i32>() {
                Ok(0) | Err(_) => Self::Undefined,
                Ok(n) => match n {
                    1 => Self::Scout,
                    2 => Self::Attack,
                    3 => Self::Transport,
                    n => Self::Other(n),
                },
            },
        }
    }

    /// The name used in text keys (`submarineclass.<name>`).
    pub fn key(self) -> String {
        match self {
            Self::Undefined => "Undefined".to_owned(),
            Self::Scout => "Scout".to_owned(),
            Self::Attack => "Attack".to_owned(),
            Self::Transport => "Transport".to_owned(),
            Self::Other(n) => n.to_string(),
        }
    }
}

/// Recommended crew experience.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrewExperience {
    /// `CrewExperienceLow`.
    Low,
    /// `CrewExperienceMid`.
    Mid,
    /// `CrewExperienceHigh`.
    High,
}

impl CrewExperience {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "crewexperiencelow" | "beginner" => Some(Self::Low),
            "crewexperiencemid" | "intermediate" => Some(Self::Mid),
            "crewexperiencehigh" | "experienced" => Some(Self::High),
            _ => None,
        }
    }

    /// The text key of the level.
    pub fn key(self) -> &'static str {
        match self {
            Self::Low => "CrewExperienceLow",
            Self::Mid => "CrewExperienceMid",
            Self::High => "CrewExperienceHigh",
        }
    }
}

/// The header of a submarine file (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct SubInfo {
    /// The file.
    pub path: PathBuf,
    /// Internal name (`name`, else the file name).
    pub name: String,
    /// `description`.
    pub description: String,
    /// `price`.
    pub price: i32,
    /// `tier` (from the price when absent).
    pub tier: i32,
    /// `type`.
    pub kind: SubType,
    /// `class` (only for player subs).
    pub class: SubClass,
    /// `Shuttle` tag.
    pub shuttle: bool,
    /// `HideInMenus` tag.
    pub hide_in_menus: bool,
    /// `dimensions` in display units.
    pub dimensions: [f32; 2],
    /// `cargocapacity` (negative = unknown).
    pub cargo_capacity: i32,
    /// `recommendedcrewsizemin`, `recommendedcrewsizemax`.
    pub crew_size: [i32; 2],
    /// `recommendedcrewexperience`.
    pub experience: Option<CrewExperience>,
    /// `requiredcontentpackages`.
    pub required_packages: Vec<String>,
    /// `gameversion` as written (`0.0.0.0` when absent).
    pub game_version: String,
    /// The PNG bytes of `previewimage`.
    pub preview_png: Option<Vec<u8>>,
    /// `SoldByFaction`: only these factions sell it (empty: any).
    pub sold_by: Vec<String>,
    /// `MinReputationToBuy` (0).
    pub min_reputation: f32,
    /// `ismanuallyoutfitted`.
    pub manually_outfitted: bool,
    /// `noitems`: everything was moved out of it.
    pub no_items: bool,
    /// `lowfuel`.
    pub low_fuel: bool,
}

/// Decodes standard base64 (padding optional, whitespace ignored).
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0_u32;
    let mut bits = 0;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

/// The `tags` flags: names (case-sensitive, comma-separated) or a number.
fn parse_tags(value: &str) -> (bool, bool) {
    let v = value.trim();
    if let Ok(n) = v.parse::<u32>() {
        // UNVERIFIED: flag values in declaration order (Shuttle = 1,
        // HideInMenus = 2); vanilla only writes 0.
        return (n & 1 != 0, n & 2 != 0);
    }
    let mut out = (false, false);
    for tag in v.split(',').map(str::trim) {
        match tag {
            "Shuttle" => out.0 = true,
            "HideInMenus" => out.1 = true,
            "" => {}
            _ => return (false, false),
        }
    }
    out
}

impl SubInfo {
    /// Builds the header from a submarine root element.
    pub fn from_root(path: &Path, root: &Element) -> Self {
        let attr = |n: &str| root.attr(n);
        let int = |n: &str, d: i32| attr(n).and_then(|v| values::parse_i32(v).ok()).unwrap_or(d);
        let flag = |n: &str| {
            attr(n)
                .and_then(|v| values::parse_bool(v).ok())
                .unwrap_or(false)
        };
        let price = int("price", 1000);
        let tier = attr("tier")
            .and_then(|v| values::parse_i32(v).ok())
            .unwrap_or(if price > 20_000 {
                3
            } else if price > 10_000 {
                2
            } else {
                1
            });
        let kind = attr("type").map_or(SubType::Player, SubType::parse);
        let class = match (kind, attr("class")) {
            (SubType::Player, Some(c)) => SubClass::parse(c),
            _ => SubClass::Undefined,
        };
        let (shuttle, hide_in_menus) = attr("tags").map_or((false, false), parse_tags);
        let preview_png = attr("previewimage")
            .filter(|v| !v.is_empty())
            .and_then(|v| {
                let decoded = decode_base64(v);
                if decoded.is_none() {
                    tracing::error!("{}: invalid preview image", path.display());
                }
                decoded
            });
        Self {
            path: path.to_owned(),
            name: attr("name")
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    path.file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default()
                }),
            description: attr("description").unwrap_or_default().to_owned(),
            price,
            tier,
            kind,
            class,
            shuttle,
            hide_in_menus,
            dimensions: attr("dimensions")
                .and_then(|v| values::parse_vec2(v).ok())
                .unwrap_or([0.0, 0.0]),
            cargo_capacity: int("cargocapacity", -1),
            crew_size: [
                int("recommendedcrewsizemin", 0),
                int("recommendedcrewsizemax", 0),
            ],
            experience: attr("recommendedcrewexperience").and_then(CrewExperience::parse),
            required_packages: attr("requiredcontentpackages")
                .map(|v| {
                    values::string_list(v)
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            game_version: attr("gameversion").unwrap_or("0.0.0.0").to_owned(),
            preview_png,
            sold_by: attr("soldbyfaction")
                .map(|v| values::identifier_list(v).map(str::to_owned).collect())
                .unwrap_or_default(),
            min_reputation: attr("minreputationtobuy")
                .and_then(|v| values::parse_f32(v).ok())
                .unwrap_or(0.0),
            manually_outfitted: flag("ismanuallyoutfitted"),
            no_items: flag("noitems"),
            low_fuel: flag("lowfuel"),
        }
    }

    /// Reads a submarine file's header (`.xml` files are not compressed).
    /// Only the start of the file is decompressed. Errors are logged and
    /// give `None`.
    pub fn read(path: &Path) -> Option<Self> {
        use std::io::Read;
        let file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!("cannot read {}: {e}", path.display());
                return None;
            }
        };
        let mut reader: Box<dyn Read> = {
            let mut buffered = std::io::BufReader::new(file);
            let gzip = path
                .extension()
                .is_none_or(|e| !e.eq_ignore_ascii_case("xml"))
                && std::io::BufRead::fill_buf(&mut buffered)
                    .is_ok_and(|b| b.starts_with(&[0x1f, 0x8b]));
            if gzip {
                Box::new(flate2::read::GzDecoder::new(buffered))
            } else {
                Box::new(buffered)
            }
        };
        let mut data = Vec::new();
        let mut chunk = vec![0_u8; 64 * 1024];
        loop {
            let n = match reader.read(&mut chunk) {
                Ok(n) => n,
                Err(e) => {
                    tracing::warn!("{}: {e}", path.display());
                    return None;
                }
            };
            data.extend_from_slice(&chunk[..n]);
            // The root start tag is complete once a `>` follows it.
            if n == 0 || chunk[..n].contains(&b'>') {
                if let Some(root) = scan_root(&data) {
                    return Some(Self::from_root(path, &root));
                }
                if n == 0 || data.len() > 64 * 1024 * 1024 {
                    return None;
                }
            }
        }
    }

    /// Type `Player`, not a shuttle and not hidden in menus.
    pub fn campaign_listable(&self) -> bool {
        self.kind == SubType::Player && !self.shuttle && !self.hide_in_menus
    }

    /// Listable and with a class.
    pub fn campaign_compatible(&self) -> bool {
        self.campaign_listable() && self.class != SubClass::Undefined
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn info(xml: &str) -> SubInfo {
        let root = Document::parse(xml).expect("fixture").root;
        SubInfo::from_root(Path::new("Subs/File Name.sub"), &root)
    }

    #[test]
    fn header_defaults_and_values() {
        let d = info("<Submarine/>");
        assert_eq!(d.name, "File Name");
        assert_eq!(
            (d.price, d.tier, d.kind, d.class),
            (1000, 1, SubType::Player, SubClass::Undefined)
        );
        assert_eq!(d.cargo_capacity, -1);
        assert_eq!(d.game_version, "0.0.0.0");
        assert!(d.campaign_listable() && !d.campaign_compatible());
        let s = info(
            r#"<Submarine name="Azimuth" price="12000" class="DeepDiver" tags="0" dimensions="4000,1000" cargocapacity="8" recommendedcrewsizemin="3" recommendedcrewsizemax="5" recommendedcrewexperience="Intermediate" requiredcontentpackages="Vanilla，Extra" previewimage="iVBORw0KGgo="/>"#,
        );
        assert_eq!(s.tier, 2, "tier from the price");
        assert_eq!(s.class, SubClass::Scout);
        assert_eq!(s.experience, Some(CrewExperience::Mid));
        assert_eq!(s.required_packages, ["Vanilla", "Extra"]);
        assert_eq!(s.preview_png.as_deref(), Some(&b"\x89PNG\r\n\x1a\n"[..]));
        assert!(s.campaign_compatible());
        assert!(!info(r#"<S tags="Shuttle, HideInMenus" class="Scout"/>"#).campaign_listable());
        assert_eq!(
            info(r#"<S type="enemysubmarine" class="Scout"/>"#).class,
            SubClass::Undefined
        );
        assert_eq!(
            info(r#"<S type="outpost"/>"#).kind,
            SubType::Player,
            "case-sensitive"
        );
        assert_eq!(info(r#"<S class="7"/>"#).class, SubClass::Other(7));
        assert_eq!(info(r#"<S class="scout"/>"#).class, SubClass::Undefined);
        assert_eq!(info(r#"<S price="25000"/>"#).tier, 3);
        assert!(
            info(r#"<S requiredcontentpackages=""/>"#)
                .required_packages
                .is_empty()
        );
    }

    #[test]
    fn base64() {
        assert_eq!(decode_base64("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(decode_base64("aGVsbG8").as_deref(), Some(&b"hello"[..]));
        assert_eq!(decode_base64("a*"), None);
    }
}

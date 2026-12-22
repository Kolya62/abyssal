// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `Sounds` content files: UI sounds, music clips and every world kind
//! (damage sounds, flow, splash, water ambience, generic tags) with
//! identifiers, overrides and `<Clear>`.
//! Rules: `docs/specs/audio.md` §2, `docs/specs/world-audio.md` §2,
//! `docs/specs/content-packages.md` §5.2.

use abyssal_core::collections::HashMap;

use abyssal_xml::{Element, values};

/// UI sound types (`guisoundtype`, `audio.md` §4.1), in the original's order.
pub const GUI_SOUND_TYPES: [&str; 15] = [
    "UIMessage",
    "ChatMessage",
    "RadioMessage",
    "DeadMessage",
    "Select",
    "PickItem",
    "PickItemFail",
    "DropItem",
    "PopupMenu",
    "Decrease",
    "Increase",
    "UISwitch",
    "TickBox",
    "ConfirmTransaction",
    "Cart",
];

/// A `guisound` entry (`audio.md` §2.6).
#[derive(Debug, Clone, PartialEq)]
pub struct GuiSound {
    /// Prefab identifier.
    pub identifier: String,
    /// One of [`GUI_SOUND_TYPES`], as written there.
    pub kind: &'static str,
    /// `file` as written (a content path).
    pub file: String,
    /// `volume` (default 1).
    pub volume: f32,
}

/// A `music` clip (`audio.md` §2.5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MusicClip {
    /// Prefab identifier.
    pub identifier: String,
    /// `type` (music type), lower case.
    pub kind: String,
    /// `file` as written (a content path).
    pub file: String,
    /// `volume`: fade target gain.
    pub volume: f32,
    /// `intensityrange` (inclusive).
    pub intensity: [f32; 2],
    /// `duckvolume`.
    pub duck: bool,
    /// `startfromrandomtime`.
    pub random_start: bool,
    /// `continuefromprevioustime`.
    pub continue_previous: bool,
    /// `minimumplayduration` in seconds.
    pub minimum_play: f32,
    /// `muteintensitytracks`: no intensity layers while this is the main
    /// track (`world-audio.md` §14.3).
    pub mute_intensity: bool,
    /// `forceintensitytrack`: layers are chosen at this intensity.
    pub force_intensity: Option<f32>,
}

/// Any other sound element: damage sounds, flow, splash, water ambience,
/// fire and every generic tag looked up by element name
/// (`world-audio.md` §2.1–§2.4).
#[derive(Debug, Clone, PartialEq)]
pub struct WorldSound {
    /// Prefab identifier.
    pub identifier: String,
    /// Element name, lower case (the tag).
    pub kind: String,
    /// `file` as written (a content path).
    pub file: String,
    /// `volume` (default 1).
    pub volume: f32,
    /// `range` (default 1000).
    pub range: f32,
    /// `sourcepool="Voice"` (default `Default`).
    pub voice_pool: bool,
    /// `damagesoundtype`, lower case (default `none`).
    pub damage_type: String,
    /// `damagerange` (default (0, 0) = any damage).
    pub damage_range: [f32; 2],
    /// `requiredtag`, lower case (empty = none).
    pub required_tag: String,
    /// `ignoremuffling`.
    pub ignore_muffling: bool,
}

/// One sound element read from a file.
#[derive(Debug, Clone, PartialEq)]
pub enum SoundEntry {
    /// `guisound`.
    Gui(GuiSound),
    /// `music`.
    Music(MusicClip),
    /// Every other element name.
    World(WorldSound),
}

impl SoundEntry {
    fn identifier(&self) -> &str {
        match self {
            Self::Gui(g) => &g.identifier,
            Self::Music(m) => &m.identifier,
            Self::World(w) => &w.identifier,
        }
    }
}

/// Default `range` of sounds-file entries (`audio.md` §2.3).
// Matches original behaviour: range 1000 unless given.
pub const DEFAULT_RANGE: f32 = 1000.0;

/// A problem the original reports (and then refuses the package for).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundError(pub String);

/// The identifier of a sound element (`audio.md` §2.4).
pub fn sound_identifier(element: &Element) -> String {
    if let Some(id) = element
        .attr("identifier")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return id.to_owned();
    }
    let file = element
        .attr("path")
        .filter(|p| !p.trim().is_empty())
        .or_else(|| element.attr("file"))
        .unwrap_or("");
    let name = file.rsplit(['/', '\\']).next().unwrap_or("");
    let stem = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    if stem.is_empty() {
        return String::new();
    }
    let mut id = format!("{}_{stem}", element.name);
    for attr in ["damagesoundtype", "type"] {
        if let Some(v) = element.attr(attr).filter(|v| !v.is_empty()) {
            id.push('_');
            id.push_str(v);
        }
    }
    id
}

fn float(element: &Element, name: &str, default: f32, errors: &mut Vec<SoundError>) -> f32 {
    match element.attr(name) {
        None => default,
        Some(v) => values::parse_f32(v).unwrap_or_else(|_| {
            errors.push(SoundError(format!(
                "{}: invalid {name} value {v:?}",
                element.name
            )));
            default
        }),
    }
}

fn boolean(element: &Element, name: &str) -> bool {
    element
        .attr(name)
        .and_then(|v| values::parse_bool(v).ok())
        .unwrap_or(false)
}

fn entry(element: &Element, errors: &mut Vec<SoundError>) -> Option<SoundEntry> {
    let identifier = sound_identifier(element);
    let file = element.attr("file").unwrap_or("").to_owned();
    let volume = float(element, "volume", 1.0, errors);
    if element.is("guisound") {
        let written = element.attr("guisoundtype").unwrap_or("UIMessage");
        let Some(kind) = GUI_SOUND_TYPES
            .iter()
            .find(|t| t.eq_ignore_ascii_case(written.trim()))
        else {
            errors.push(SoundError(format!(
                "guisound: unknown guisoundtype {written:?}"
            )));
            return None;
        };
        Some(SoundEntry::Gui(GuiSound {
            identifier,
            kind,
            file,
            volume,
        }))
    } else if element.is("music") {
        let intensity = element
            .attr("intensityrange")
            .map(|v| {
                let mut it = v.split(',').map(|p| values::parse_f32(p.trim()).ok());
                match (it.next().flatten(), it.next().flatten()) {
                    (Some(a), Some(b)) => [a, b],
                    _ => {
                        errors.push(SoundError(format!("music: invalid intensityrange {v:?}")));
                        [0.0, 100.0]
                    }
                }
            })
            .unwrap_or([0.0, 100.0]);
        Some(SoundEntry::Music(MusicClip {
            identifier,
            kind: element.attr("type").unwrap_or("").trim().to_lowercase(),
            file,
            volume,
            intensity,
            duck: boolean(element, "duckvolume"),
            random_start: boolean(element, "startfromrandomtime"),
            continue_previous: boolean(element, "continuefromprevioustime"),
            minimum_play: float(element, "minimumplayduration", 0.0, errors),
            mute_intensity: boolean(element, "muteintensitytracks"),
            force_intensity: element
                .attr("forceintensitytrack")
                .map(|_| float(element, "forceintensitytrack", 0.0, errors)),
        }))
    } else {
        let pool = element
            .attr("sourcepool")
            .map(str::trim)
            .unwrap_or("Default");
        let voice_pool = if pool.eq_ignore_ascii_case("voice") {
            true
        } else if pool.eq_ignore_ascii_case("default") {
            false
        } else {
            errors.push(SoundError(format!(
                "{}: invalid sourcepool {pool:?}",
                element.name
            )));
            false
        };
        let damage_range = element
            .attr("damagerange")
            .map(|v| {
                values::parse_vec2(v).unwrap_or_else(|_| {
                    errors.push(SoundError(format!(
                        "{}: invalid damagerange {v:?}",
                        element.name
                    )));
                    [0.0, 0.0]
                })
            })
            .unwrap_or([0.0, 0.0]);
        Some(SoundEntry::World(WorldSound {
            identifier,
            kind: element.name.to_lowercase(),
            file,
            volume,
            range: float(element, "range", DEFAULT_RANGE, errors),
            voice_pool,
            damage_type: element
                .attr("damagesoundtype")
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .unwrap_or("None")
                .to_lowercase(),
            damage_range,
            required_tag: element
                .attr("requiredtag")
                .unwrap_or("")
                .trim()
                .to_lowercase(),
            ignore_muffling: boolean(element, "ignoremuffling"),
        }))
    }
}

/// The sound entries of one file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundFile {
    /// `(entry, is_override)` in document order.
    pub entries: Vec<(SoundEntry, bool)>,
    /// The file contains a `<Clear>` element (`content-packages.md` §5.2).
    pub clear: bool,
}

/// Reads the sound entries of one file.
pub fn parse_sounds(root: &Element, errors: &mut Vec<SoundError>) -> SoundFile {
    let mut out = SoundFile::default();
    visit(root, false, &mut out, errors);
    out
}

fn visit(element: &Element, is_override: bool, out: &mut SoundFile, errors: &mut Vec<SoundError>) {
    if element.is("clear") {
        out.clear = true;
    }
    if element.is("sounds") || element.is("override") || element.is("clear") {
        let flag = is_override || element.is("override");
        for child in &element.children {
            visit(child, flag, out, errors);
        }
    } else if let Some(e) = entry(element, errors) {
        out.entries.push((e, is_override));
    }
}

/// The active sounds of the enabled packages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundSet {
    /// UI sounds with the index of their package.
    pub gui: Vec<(GuiSound, usize)>,
    /// Music clips with the index of their package.
    pub music: Vec<(MusicClip, usize)>,
    /// Every other kind with the index of its package, in first-definition
    /// order (package order of the files given, then document order).
    pub world: Vec<(WorldSound, usize)>,
}

impl SoundSet {
    /// Builds the active set from every file's entries, given with their
    /// package index (core 0, then the regular list from the top): per
    /// identifier the override from the lowest index wins, else the base
    /// (`content-packages.md` §5.2). Repeated base definitions are reported.
    /// A `<Clear>` hides everything from packages with a lower index than the
    /// highest-index clearing package.
    pub fn build(files: &[(usize, SoundFile)], errors: &mut Vec<SoundError>) -> Self {
        let mut bases: HashMap<String, (usize, SoundEntry)> = HashMap::default();
        let mut overrides: HashMap<String, (usize, SoundEntry)> = HashMap::default();
        let mut order: Vec<String> = Vec::new();
        let cleared_below = files
            .iter()
            .filter(|(_, f)| f.clear)
            .map(|(p, _)| *p)
            .max()
            .unwrap_or(0);
        for (package, file) in files {
            if *package < cleared_below {
                continue;
            }
            for (entry, is_override) in &file.entries {
                let key = entry.identifier().to_lowercase();
                if !order.contains(&key) {
                    order.push(key.clone());
                }
                if *is_override {
                    match overrides.get(&key) {
                        Some((p, _)) if *p <= *package => {}
                        _ => {
                            overrides.insert(key, (*package, entry.clone()));
                        }
                    }
                } else {
                    match bases.entry(key) {
                        std::collections::hash_map::Entry::Occupied(_) => {
                            errors.push(SoundError(format!(
                                "sound {} already exists; try overriding",
                                entry.identifier()
                            )));
                        }
                        std::collections::hash_map::Entry::Vacant(slot) => {
                            slot.insert((*package, entry.clone()));
                        }
                    }
                }
            }
        }
        let mut set = Self::default();
        for key in order {
            let Some((package, entry)) = overrides.remove(&key).or_else(|| bases.remove(&key))
            else {
                continue;
            };
            match entry {
                SoundEntry::Gui(g) => set.gui.push((g, package)),
                SoundEntry::Music(m) => set.music.push((m, package)),
                SoundEntry::World(w) => set.world.push((w, package)),
            }
        }
        set
    }

    /// The world entries of an element name (a tag, `world-audio.md` §2.1).
    pub fn world_of(&self, kind: &str) -> Vec<&(WorldSound, usize)> {
        self.world
            .iter()
            .filter(|(w, _)| w.kind.eq_ignore_ascii_case(kind))
            .collect()
    }

    /// The ordered list of `flow` or `splash` entries (`world-audio.md`
    /// §2.4): by package index, then document order; the position is the
    /// strength level.
    pub fn ordered(&self, kind: &str) -> Vec<&(WorldSound, usize)> {
        let mut list = self.world_of(kind);
        list.sort_by_key(|(_, package)| *package);
        list
    }

    /// The UI sounds of a type.
    pub fn gui_of(&self, kind: &str) -> Vec<&(GuiSound, usize)> {
        self.gui
            .iter()
            .filter(|(g, _)| g.kind.eq_ignore_ascii_case(kind))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn file(xml: &str) -> SoundFile {
        let doc = Document::parse(xml).unwrap();
        let mut errors = Vec::new();
        let out = parse_sounds(&doc.root, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        out
    }

    fn entries(xml: &str) -> Vec<(SoundEntry, bool)> {
        file(xml).entries
    }

    #[test]
    fn identifiers_are_derived() {
        let doc = Document::parse(
            r#"<sounds>
                 <guisound file="Content/Sounds/UI/UI_labelSelect.ogg" guisoundtype="Select"/>
                 <music file="Music/Layer 0 - Basic.ogg" type="intensity"/>
                 <music identifier="mainmenumusic" file="a.ogg" type="menu"/>
               </sounds>"#,
        )
        .unwrap();
        let ids: Vec<String> = doc.root.children.iter().map(sound_identifier).collect();
        assert_eq!(
            ids,
            [
                "guisound_UI_labelSelect",
                "music_Layer 0 - Basic_intensity",
                "mainmenumusic"
            ]
        );
    }

    #[test]
    fn music_attributes_and_defaults() {
        let e = entries(
            r#"<sounds><music identifier="m" file="m.ogg" type="Menu"
                 continuefromprevioustime="true" intensityrange="0,25" volume="0.5"/></sounds>"#,
        );
        let SoundEntry::Music(m) = &e[0].0 else {
            panic!("music expected")
        };
        assert_eq!(m.kind, "menu");
        assert_eq!(m.intensity, [0.0, 25.0]);
        assert!(m.continue_previous && !m.random_start);
        assert_eq!(m.volume, 0.5);
    }

    #[test]
    fn override_from_the_lowest_index_wins_and_new_ids_add_variants() {
        let vanilla = file(
            r#"<sounds>
                 <guisound file="UI/select.ogg" guisoundtype="Select"/>
                 <music identifier="mainmenumusic" file="vanilla.ogg" type="menu"/>
               </sounds>"#,
        );
        let dlc = file(
            r#"<sounds><override>
                 <music identifier="mainmenumusic" file="dlc.ogg" type="menu"/>
               </override>
               <guisound file="UI/other.ogg" guisoundtype="select"/></sounds>"#,
        );
        let mut errors = Vec::new();
        let set = SoundSet::build(&[(0, vanilla), (1, dlc)], &mut errors);
        assert!(errors.is_empty());
        assert_eq!(set.music.len(), 1);
        assert_eq!(set.music[0].0.file, "dlc.ogg");
        assert_eq!(set.gui_of("Select").len(), 2);
    }

    #[test]
    fn unknown_gui_type_and_repeated_base_are_errors() {
        let doc =
            Document::parse(r#"<sounds><guisound file="a.ogg" guisoundtype="Nope"/></sounds>"#)
                .unwrap();
        let mut errors = Vec::new();
        assert!(parse_sounds(&doc.root, &mut errors).entries.is_empty());
        assert_eq!(errors.len(), 1);
        let a = file(r#"<sounds><guisound file="a.ogg" guisoundtype="Select"/></sounds>"#);
        let mut errors = Vec::new();
        SoundSet::build(&[(0, a.clone()), (1, a)], &mut errors);
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn clear_hides_packages_with_a_lower_index() {
        let vanilla = file(r#"<sounds><guisound file="v.ogg" guisoundtype="Select"/></sounds>"#);
        let top = file(r#"<sounds><guisound file="top.ogg" guisoundtype="Select"/></sounds>"#);
        let clearing =
            file(r#"<sounds><clear/><guisound file="mine.ogg" guisoundtype="Select"/></sounds>"#);
        let mut errors = Vec::new();
        // Core 0, the top mod 1, the clearing mod 2 (below it).
        let set = SoundSet::build(&[(0, vanilla), (1, top), (2, clearing)], &mut errors);
        let files: Vec<&str> = set.gui.iter().map(|(g, _)| g.file.as_str()).collect();
        assert_eq!(files, ["mine.ogg"]);
    }

    #[test]
    fn world_kinds_and_their_attributes() {
        let e = entries(
            r#"<sounds>
                 <damagesound file="d/a.ogg" damagesoundtype="StructureBlunt" damagerange="3,30"
                   requiredtag="Glass" ignoremuffling="true"/>
                 <footstep_metal file="f.ogg" volume="0.5" range="500"/>
                 <radiostatic file="r.ogg" sourcepool="Voice"/>
                 <Flow file="flow.ogg"/>
               </sounds>"#,
        );
        let world: Vec<&WorldSound> = e
            .iter()
            .filter_map(|(e, _)| match e {
                SoundEntry::World(w) => Some(w),
                _ => None,
            })
            .collect();
        assert_eq!(world.len(), 4);
        assert_eq!(world[0].kind, "damagesound");
        assert_eq!(world[0].damage_type, "structureblunt");
        assert_eq!(world[0].damage_range, [3.0, 30.0]);
        assert_eq!(world[0].required_tag, "glass");
        assert!(world[0].ignore_muffling);
        assert_eq!(world[0].identifier, "damagesound_a_StructureBlunt");
        assert_eq!((world[1].volume, world[1].range), (0.5, 500.0));
        assert!(world[2].voice_pool);
        assert_eq!(world[3].kind, "flow");
        assert_eq!(world[3].range, DEFAULT_RANGE);
        assert_eq!(world[3].damage_type, "none");
    }

    #[test]
    fn ordered_lists_follow_package_then_document_order() {
        let core = file(r#"<sounds><splash file="s0.ogg"/><splash file="s1.ogg"/></sounds>"#);
        let modded = file(r#"<sounds><splash file="m0.ogg"/></sounds>"#);
        let mut errors = Vec::new();
        let set = SoundSet::build(&[(1, modded), (0, core)], &mut errors);
        let files: Vec<&str> = set
            .ordered("splash")
            .iter()
            .map(|(w, _)| w.file.as_str())
            .collect();
        assert_eq!(files, ["s0.ogg", "s1.ogg", "m0.ogg"]);
    }

    #[test]
    fn bad_source_pool_is_an_error() {
        let doc =
            Document::parse(r#"<sounds><zap file="z.ogg" sourcepool="Nope"/></sounds>"#).unwrap();
        let mut errors = Vec::new();
        parse_sounds(&doc.root, &mut errors);
        assert_eq!(errors.len(), 1);
    }
}

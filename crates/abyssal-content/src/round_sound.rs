// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Round sounds: `<Sound>` elements inside item components, characters and
//! ragdoll limbs, with the item component types and selection modes.
//! Rules: `docs/specs/world-audio.md` §5 (attributes, pitch), §6.1 (item
//! component sounds), §8.1 (character sounds), §8.4 (limb sound tags).
//!
//! Unlike sounds files, a broken round sound only drops that element; the
//! package does not fail (§5.2). Problems are returned as messages for the
//! log.

use std::path::PathBuf;

use abyssal_xml::{Element, values};

/// Default `range` of a round sound (§5.1).
// Matches original behaviour: range 1000, volume 1.
pub const DEFAULT_RANGE: f32 = 1000.0;

/// Largest pitch accepted without an error (§5.3).
const MAX_PITCH: f32 = 4.0;
/// Smallest `max` of a `min,max` pitch range that is used (§5.3).
const MIN_PITCH_MAX: f32 = 0.25;

/// Resolves a content path of the owning package to a file.
pub type ResolveSound<'a> = dyn Fn(&str) -> Option<PathBuf> + 'a;

/// One `<Sound>` element (§5.1).
#[derive(Debug, Clone, PartialEq)]
pub struct RoundSound {
    /// `file` (or `sound`) as written.
    pub file: String,
    /// The resolved file.
    pub path: PathBuf,
    /// `stream`.
    pub stream: bool,
    /// `range`: far distance; near = 0.4 × range.
    pub range: f32,
    /// `volume` (not capped).
    pub volume: f32,
    /// `dontmuffle`.
    pub dont_muffle: bool,
    /// `mutebackgroundmusic`.
    pub mute_background_music: bool,
    /// `volumeproperty` (compared ignoring case), if any.
    pub volume_property: Option<String>,
    /// `targetitemcomponent` (compared exactly), if any.
    pub target_item_component: Option<String>,
    /// Pitch range drawn from per play (§5.3).
    pub pitch: [f32; 2],
}

fn float(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| values::parse_f32(v.trim()).ok())
        .unwrap_or(default)
}

fn boolean(el: &Element, name: &str) -> bool {
    el.attr(name)
        .and_then(|v| values::parse_bool(v.trim()).ok())
        .unwrap_or(false)
}

fn text(el: &Element, name: &str) -> Option<String> {
    el.attr(name)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// Parses a frequency multiplier (§5.3): a plain float (unparseable → 1),
/// or `min,max`, used only when max ≥ 0.25. A maximum above 4 is reported
/// (and still used).
pub fn parse_pitch(value: Option<&str>, errors: &mut Vec<String>) -> [f32; 2] {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return [1.0, 1.0];
    };
    let range = if let Some((a, b)) = value.split_once(',') {
        let a = values::parse_f32(a.trim()).unwrap_or(1.0);
        let b = values::parse_f32(b.trim()).unwrap_or(1.0);
        if b >= MIN_PITCH_MAX {
            [a, b]
        } else {
            [1.0, 1.0]
        }
    } else {
        let v = values::parse_f32(value).unwrap_or(1.0);
        [v, v]
    };
    if range[1] > MAX_PITCH {
        errors.push(format!(
            "sound frequency multiplier {value:?} is above the maximum of {MAX_PITCH}"
        ));
    }
    range
}

/// Reads one `<Sound>` element (§5.1, §5.2). `None` (with a message) when
/// it has no file or the file does not exist.
pub fn parse_round_sound(
    el: &Element,
    resolve: &ResolveSound<'_>,
    errors: &mut Vec<String>,
) -> Option<RoundSound> {
    let file = el
        .attr("file")
        .or_else(|| el.attr("sound"))
        .map(str::trim)
        .unwrap_or("");
    if file.is_empty() {
        errors.push(format!("<{}> with no file path", el.name));
        return None;
    }
    let Some(path) = resolve(file) else {
        errors.push(format!("sound file {file:?} not found"));
        return None;
    };
    let pitch = parse_pitch(
        el.attr("frequencymultiplier")
            .or_else(|| el.attr("frequency")),
        errors,
    );
    Some(RoundSound {
        file: file.to_owned(),
        path,
        stream: boolean(el, "stream"),
        range: float(el, "range", DEFAULT_RANGE),
        volume: float(el, "volume", 1.0),
        dont_muffle: boolean(el, "dontmuffle"),
        mute_background_music: boolean(el, "mutebackgroundmusic"),
        volume_property: text(el, "volumeproperty"),
        target_item_component: text(el, "targetitemcomponent"),
        pitch,
    })
}

/// When an item component's sound plays (`ActionType`, §6.1). Names and
/// order are the data format's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum ActionType {
    Always,
    OnPicked,
    OnUse,
    OnSecondaryUse,
    OnWearing,
    OnContaining,
    OnContained,
    OnNotContained,
    OnActive,
    OnFailure,
    OnBroken,
    OnFire,
    InWater,
    NotInWater,
    OnImpact,
    OnEating,
    OnDamaged,
    OnSevered,
    OnProduceSpawned,
    OnOpen,
    OnClose,
    OnSpawn,
    OnSuccess,
    OnAbility,
    OnInserted,
    OnRemoved,
    OnDeconstructing,
    OnDeconstructed,
    Undefined,
    OnEquippedAsProsthetic,
    OnTreatment,
}

impl ActionType {
    /// Every type in data-format order (numbers 0…30).
    pub const ALL: [Self; 31] = [
        Self::Always,
        Self::OnPicked,
        Self::OnUse,
        Self::OnSecondaryUse,
        Self::OnWearing,
        Self::OnContaining,
        Self::OnContained,
        Self::OnNotContained,
        Self::OnActive,
        Self::OnFailure,
        Self::OnBroken,
        Self::OnFire,
        Self::InWater,
        Self::NotInWater,
        Self::OnImpact,
        Self::OnEating,
        Self::OnDamaged,
        Self::OnSevered,
        Self::OnProduceSpawned,
        Self::OnOpen,
        Self::OnClose,
        Self::OnSpawn,
        Self::OnSuccess,
        Self::OnAbility,
        Self::OnInserted,
        Self::OnRemoved,
        Self::OnDeconstructing,
        Self::OnDeconstructed,
        Self::Undefined,
        Self::OnEquippedAsProsthetic,
        Self::OnTreatment,
    ];

    /// The data-format name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::OnPicked => "OnPicked",
            Self::OnUse => "OnUse",
            Self::OnSecondaryUse => "OnSecondaryUse",
            Self::OnWearing => "OnWearing",
            Self::OnContaining => "OnContaining",
            Self::OnContained => "OnContained",
            Self::OnNotContained => "OnNotContained",
            Self::OnActive => "OnActive",
            Self::OnFailure => "OnFailure",
            Self::OnBroken => "OnBroken",
            Self::OnFire => "OnFire",
            Self::InWater => "InWater",
            Self::NotInWater => "NotInWater",
            Self::OnImpact => "OnImpact",
            Self::OnEating => "OnEating",
            Self::OnDamaged => "OnDamaged",
            Self::OnSevered => "OnSevered",
            Self::OnProduceSpawned => "OnProduceSpawned",
            Self::OnOpen => "OnOpen",
            Self::OnClose => "OnClose",
            Self::OnSpawn => "OnSpawn",
            Self::OnSuccess => "OnSuccess",
            Self::OnAbility => "OnAbility",
            Self::OnInserted => "OnInserted",
            Self::OnRemoved => "OnRemoved",
            Self::OnDeconstructing => "OnDeconstructing",
            Self::OnDeconstructed => "OnDeconstructed",
            Self::Undefined => "Undefined",
            Self::OnEquippedAsProsthetic => "OnEquippedAsProsthetic",
            Self::OnTreatment => "OnTreatment",
        }
    }

    /// Parses a name ignoring case; `OnDeath` is an alias of `OnBroken`.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        if name.eq_ignore_ascii_case("ondeath") {
            return Some(Self::OnBroken);
        }
        Self::ALL
            .iter()
            .copied()
            .find(|t| t.name().eq_ignore_ascii_case(name))
    }
}

/// How one sound of a type's list is chosen (§6.1, §6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionMode {
    /// Uniformly at random.
    #[default]
    Random,
    /// By the user's entity id.
    CharacterSpecific,
    /// By the item's entity id.
    ItemSpecific,
    /// Every sound of the list.
    All,
    /// By the component's `ManuallySelectedSound`.
    Manual,
}

impl SelectionMode {
    /// Parses a name ignoring case.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        [
            ("random", Self::Random),
            ("characterspecific", Self::CharacterSpecific),
            ("itemspecific", Self::ItemSpecific),
            ("all", Self::All),
            ("manual", Self::Manual),
        ]
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, m)| *m)
    }
}

/// One item component sound (§6.1).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemSound {
    /// The round sound.
    pub sound: RoundSound,
    /// `type`.
    pub kind: ActionType,
    /// `loop`.
    pub looping: bool,
    /// `onlyinsamesub`.
    pub only_in_same_sub: bool,
}

/// The sounds of one type on a component, in document order.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundGroup {
    /// The type.
    pub kind: ActionType,
    /// Selection mode (§6.1 step 5).
    pub mode: SelectionMode,
    /// The sounds.
    pub sounds: Vec<ItemSound>,
}

/// The sounds of one item component.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ComponentSounds {
    /// Index among the prefab's component elements.
    pub component: usize,
    /// Component element name as written.
    pub name: String,
    /// Groups by type, in order of first appearance.
    pub groups: Vec<SoundGroup>,
    /// `poweronsound` child (powered components, §6.7).
    pub power_on: Option<RoundSound>,
    /// `ManuallySelectedSound` of the prefab element (default 0).
    pub manually_selected: i32,
}

impl ComponentSounds {
    /// The group of a type.
    pub fn group(&self, kind: ActionType) -> Option<&SoundGroup> {
        self.groups.iter().find(|g| g.kind == kind)
    }

    /// Whether any sound loops (such components need sound updates).
    pub fn has_loops(&self) -> bool {
        self.groups
            .iter()
            .any(|g| g.sounds.iter().any(|s| s.looping))
    }
}

/// Reads the `sound` / `itemsound` children of an item component element
/// (§6.1). `None` when it has none (and no power-on sound).
pub fn parse_component_sounds(
    component: usize,
    el: &Element,
    resolve: &ResolveSound<'_>,
    errors: &mut Vec<String>,
) -> Option<ComponentSounds> {
    let mut out = ComponentSounds {
        component,
        name: el.name.clone(),
        manually_selected: el
            .attr("manuallyselectedsound")
            .and_then(|v| values::parse_i32(v.trim()).ok())
            .unwrap_or(0),
        ..ComponentSounds::default()
    };
    for child in &el.children {
        if child.is("poweronsound") {
            if out.power_on.is_none() {
                out.power_on = parse_round_sound(child, resolve, errors);
            }
            continue;
        }
        if !(child.is("sound") || child.is("itemsound")) {
            continue;
        }
        let file = child
            .attr("file")
            .or_else(|| child.attr("sound"))
            .unwrap_or("")
            .trim();
        if file.is_empty() {
            errors.push(format!("{}: sound with no file path", el.name));
            continue;
        }
        let Some(kind) = child.attr("type").and_then(ActionType::parse) else {
            errors.push(format!(
                "{}: sound {file:?} has an invalid type {:?}",
                el.name,
                child.attr("type").unwrap_or("")
            ));
            continue;
        };
        let Some(sound) = parse_round_sound(child, resolve, errors) else {
            continue;
        };
        let mode = child
            .attr("selectionmode")
            .and_then(SelectionMode::parse)
            .unwrap_or_default();
        let item_sound = ItemSound {
            sound,
            kind,
            looping: boolean(child, "loop"),
            only_in_same_sub: boolean(child, "onlyinsamesub"),
        };
        match out.groups.iter_mut().find(|g| g.kind == kind) {
            Some(group) => {
                // A later element changes the mode only while it is Random.
                if group.mode == SelectionMode::Random {
                    group.mode = mode;
                }
                group.sounds.push(item_sound);
            }
            None => out.groups.push(SoundGroup {
                kind,
                mode,
                sounds: vec![item_sound],
            }),
        }
    }
    (!out.groups.is_empty() || out.power_on.is_some()).then_some(out)
}

/// The loops of a singularity reactor that are as loud as its rates
/// (`home-harbor/10-singularity.md` §1), each like a component of its own:
/// they sound at the same time.
fn rate_sounds(
    component: usize,
    el: &Element,
    resolve: &ResolveSound<'_>,
    errors: &mut Vec<String>,
) -> Vec<ComponentSounds> {
    let mut out = Vec::new();
    for name in ["FeedingRateSound", "ContainmentRateSound"] {
        for child in el.children.iter().filter(|c| c.is(name)) {
            let Some(mut sound) = parse_round_sound(child, resolve, errors) else {
                continue;
            };
            sound.volume_property = Some(name.to_owned());
            let kind = ActionType::OnActive;
            let sounds = vec![ItemSound {
                sound,
                kind,
                looping: true,
                only_in_same_sub: false,
            }];
            out.push(ComponentSounds {
                component,
                name: el.name.clone(),
                groups: vec![SoundGroup {
                    kind,
                    mode: SelectionMode::default(),
                    sounds,
                }],
                ..ComponentSounds::default()
            });
        }
    }
    out
}

/// An item prefab's sound definitions.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ItemSoundDefs {
    /// Components with sounds, in component order.
    pub components: Vec<ComponentSounds>,
    /// `impactsoundtag` of the item element, lower case (§6.8).
    pub impact_tag: Option<String>,
    /// Problems found while reading (logged; the elements are dropped).
    pub errors: Vec<String>,
}

impl ItemSoundDefs {
    /// Reads the sounds of every component element of an item (`components`
    /// in prefab order) and the impact tag.
    pub fn parse(
        item: &Element,
        components: &[crate::prefabs::item::ComponentDef],
        resolve: &ResolveSound<'_>,
    ) -> Self {
        let mut errors = Vec::new();
        let components = components
            .iter()
            .enumerate()
            .flat_map(|(k, c)| {
                let own = parse_component_sounds(k, &c.element, resolve, &mut errors);
                let rates = rate_sounds(k, &c.element, resolve, &mut errors);
                own.into_iter().chain(rates)
            })
            .collect();
        Self {
            components,
            impact_tag: text(item, "impactsoundtag").map(|t| t.to_lowercase()),
            errors,
        }
    }

    /// Whether the item has any component sound.
    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }
}

/// The state a character sound belongs to (§8.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum CharacterSoundState {
    Idle,
    Attack,
    Die,
    Damage,
    Happy,
    Unhappy,
}

impl CharacterSoundState {
    /// Parses a name ignoring case.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        [
            ("idle", Self::Idle),
            ("attack", Self::Attack),
            ("die", Self::Die),
            ("damage", Self::Damage),
            ("happy", Self::Happy),
            ("unhappy", Self::Unhappy),
        ]
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, s)| *s)
    }
}

/// One character `sound` element (§8.1).
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterSound {
    /// The round sound (pitch and music muting are ignored for characters).
    pub sound: RoundSound,
    /// `state`.
    pub state: CharacterSoundState,
    /// `tags` plus a legacy `gender`, lower case.
    pub tags: Vec<String>,
}

/// A species' sounds and its `soundinterval`.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterSounds {
    /// The sounds in document order.
    pub sounds: Vec<CharacterSound>,
    /// Minimum seconds between the character's sounds.
    pub interval: f32,
}

/// Default `soundinterval` (§8.1).
// Matches original behaviour: 10 s between a character's sounds.
pub const DEFAULT_SOUND_INTERVAL: f32 = 10.0;

/// Reads the `sound` children of a character element (§8.1).
pub fn parse_character_sounds(
    el: &Element,
    resolve: &ResolveSound<'_>,
    errors: &mut Vec<String>,
) -> CharacterSounds {
    let mut sounds = Vec::new();
    for child in el.children.iter().filter(|c| c.is("sound")) {
        let state = match child.attr("state") {
            None => CharacterSoundState::Idle,
            Some(s) => match CharacterSoundState::parse(s) {
                Some(state) => state,
                None => {
                    errors.push(format!("character sound: invalid state {s:?}"));
                    CharacterSoundState::Idle
                }
            },
        };
        let Some(sound) = parse_round_sound(child, resolve, errors) else {
            continue;
        };
        let mut tags: Vec<String> = values::identifier_list(child.attr("tags").unwrap_or(""))
            .filter(|t| !t.is_empty())
            .map(str::to_lowercase)
            .collect();
        if let Some(g) = child
            .attr("gender")
            .map(str::trim)
            .filter(|g| !g.is_empty() && !g.eq_ignore_ascii_case("none"))
        {
            tags.push(g.to_lowercase());
        }
        sounds.push(CharacterSound { sound, state, tags });
    }
    CharacterSounds {
        sounds,
        interval: float(el, "soundinterval", DEFAULT_SOUND_INTERVAL),
    }
}

/// A ragdoll limb's `sound` sub-element: its tag and volume (§8.4); `None`
/// without one or with an empty tag.
pub fn limb_sound(limb: &Element) -> Option<(String, f32)> {
    let el = limb.children.iter().find(|c| c.is("sound"))?;
    let tag = el.attr("tag").map(str::trim).filter(|t| !t.is_empty())?;
    Some((tag.to_lowercase(), float(el, "volume", 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn found(raw: &str) -> Option<PathBuf> {
        (!raw.contains("missing")).then(|| PathBuf::from(raw))
    }

    fn root(xml: &str) -> Element {
        Document::parse(xml).unwrap().root
    }

    #[test]
    fn round_sound_defaults_and_file_fallback() {
        let mut errors = Vec::new();
        let s = parse_round_sound(&root(r#"<Sound sound="a.ogg"/>"#), &found, &mut errors).unwrap();
        assert_eq!(s.file, "a.ogg");
        assert_eq!((s.range, s.volume, s.pitch), (1000.0, 1.0, [1.0, 1.0]));
        assert!(!s.dont_muffle && !s.stream && !s.mute_background_music);
        assert!(s.volume_property.is_none() && errors.is_empty());
        assert!(parse_round_sound(&root("<Sound/>"), &found, &mut errors).is_none());
        assert!(
            parse_round_sound(&root(r#"<Sound file="missing.ogg"/>"#), &found, &mut errors)
                .is_none()
        );
        assert_eq!(errors.len(), 2);
    }

    #[test]
    fn pitch_parsing() {
        let mut errors = Vec::new();
        assert_eq!(parse_pitch(Some("1.5"), &mut errors), [1.5, 1.5]);
        assert_eq!(parse_pitch(Some("0.8,1.2"), &mut errors), [0.8, 1.2]);
        assert_eq!(parse_pitch(Some("0.1,0.2"), &mut errors), [1.0, 1.0]);
        assert_eq!(parse_pitch(Some("nonsense"), &mut errors), [1.0, 1.0]);
        assert!(errors.is_empty());
        assert_eq!(parse_pitch(Some("1,5"), &mut errors), [1.0, 5.0]);
        assert_eq!(errors.len(), 1);
        let s = parse_round_sound(
            &root(r#"<Sound file="a.ogg" frequency="0.9,1.1"/>"#),
            &found,
            &mut errors,
        )
        .unwrap();
        assert_eq!(s.pitch, [0.9, 1.1]);
    }

    #[test]
    fn component_sounds_types_modes_and_errors() {
        let el = root(
            r#"<Door manuallyselectedsound="2">
                 <sound file="d1.ogg" type="OnUse" range="500"/>
                 <sound file="d2.ogg" type="onuse" selectionmode="Manual"/>
                 <sound file="b.ogg" type="OnDeath" selectionmode="All"/>
                 <sound file="b2.ogg" type="OnBroken" selectionmode="Random"/>
                 <sound file="loop.ogg" type="OnActive" loop="true" onlyinsamesub="true"
                   volumeproperty="CurrFlow" volume="0.001"/>
                 <sound type="OnUse"/>
                 <sound file="x.ogg"/>
                 <sound file="x.ogg" type="Nope"/>
                 <poweronsound file="on.ogg"/>
                 <StatusEffect><sound file="effect.ogg"/></StatusEffect>
               </Door>"#,
        );
        let mut errors = Vec::new();
        let c = parse_component_sounds(3, &el, &found, &mut errors).unwrap();
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert_eq!(c.component, 3);
        assert_eq!(c.manually_selected, 2);
        let on_use = c.group(ActionType::OnUse).unwrap();
        assert_eq!(on_use.sounds.len(), 2);
        // The first element was Random, so the second one's mode applies.
        assert_eq!(on_use.mode, SelectionMode::Manual);
        let broken = c.group(ActionType::OnBroken).unwrap();
        assert_eq!(broken.mode, SelectionMode::All);
        assert_eq!(broken.sounds.len(), 2);
        let active = &c.group(ActionType::OnActive).unwrap().sounds[0];
        assert!(active.looping && active.only_in_same_sub);
        assert_eq!(active.sound.volume_property.as_deref(), Some("CurrFlow"));
        assert!(c.has_loops());
        assert!(c.power_on.is_some());
        assert!(parse_component_sounds(0, &root("<Pump/>"), &found, &mut errors).is_none());
    }

    #[test]
    fn action_type_names_and_order() {
        assert_eq!(ActionType::ALL.len(), 31);
        assert_eq!(ActionType::ALL[8], ActionType::OnActive);
        assert_eq!(ActionType::ALL[29], ActionType::OnEquippedAsProsthetic);
        assert_eq!(ActionType::parse("onopen"), Some(ActionType::OnOpen));
        assert_eq!(ActionType::parse("OnDeath"), Some(ActionType::OnBroken));
        assert_eq!(ActionType::parse(""), None);
    }

    #[test]
    fn character_sounds() {
        let el = root(
            r#"<Character soundinterval="30">
                 <sound file="idle.ogg"/>
                 <sound file="hurt.ogg" state="Damage" range="500" tags="Male"/>
                 <sound file="hurt2.ogg" state="damage" gender="female"/>
                 <sound file="g.ogg" state="Die" gender="None"/>
               </Character>"#,
        );
        let mut errors = Vec::new();
        let s = parse_character_sounds(&el, &found, &mut errors);
        assert!(errors.is_empty());
        assert_eq!(s.interval, 30.0);
        assert_eq!(s.sounds.len(), 4);
        assert_eq!(s.sounds[0].state, CharacterSoundState::Idle);
        assert_eq!(s.sounds[1].tags, ["male"]);
        assert_eq!(s.sounds[2].tags, ["female"]);
        assert!(s.sounds[3].tags.is_empty());
        let plain = parse_character_sounds(&root("<Character/>"), &found, &mut errors);
        assert_eq!(plain.interval, DEFAULT_SOUND_INTERVAL);
    }

    #[test]
    fn limb_sound_tag() {
        assert_eq!(
            limb_sound(&root(
                r#"<limb><sound tag="footstep_metal" volume="0.7"/></limb>"#
            )),
            Some(("footstep_metal".to_owned(), 0.7))
        );
        assert_eq!(limb_sound(&root(r#"<limb><sound tag=""/></limb>"#)), None);
        assert_eq!(limb_sound(&root("<limb/>")), None);
    }
}

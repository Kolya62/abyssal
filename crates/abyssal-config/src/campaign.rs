// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Campaign settings, their presets and derived definitions.
//! Rules: `docs/specs/campaign-setup.md` §2.2.
//!
//! Abyssal keeps the settings in its own `config.toml` (as
//! [`crate::Settings::campaign`]); the original's `campaignsettings` element is
//! only read, once, when the player config is imported. [`CampaignSettings::to_attributes`]
//! gives the element in the original's form for whoever needs to write it.

use abyssal_xml::Element;
use serde::{Deserialize, Serialize};

/// Starting balance used when the presets file has no value for the chosen
/// option. Matches original behaviour: the default initial money.
pub const DEFAULT_INITIAL_MONEY: i32 = 8000;

/// Lowest accepted `MaxMissionCount`.
pub const MIN_MISSION_COUNT: i32 = 1;
/// Highest accepted `MaxMissionCount`.
pub const MAX_MISSION_COUNT: i32 = 10;

/// World hostility, as the original's option enum (same names and order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WorldHostility {
    /// Low.
    Low,
    /// Medium.
    #[default]
    Medium,
    /// High.
    High,
    /// Hellish (hidden in the settings window unless Shift is held).
    Hellish,
}

impl WorldHostility {
    /// All values in option order.
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Hellish];

    /// The member name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Hellish => "Hellish",
        }
    }
}

/// Starting balance option, as the original's option enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StartingBalance {
    /// Low.
    Low,
    /// Medium.
    #[default]
    Medium,
    /// High.
    High,
}

impl StartingBalance {
    /// All values in option order.
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    /// The member name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

/// Patdown probability option, as the original's option enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PatdownProbability {
    /// No patdowns.
    Off,
    /// Low.
    Low,
    /// Medium.
    #[default]
    Medium,
    /// High.
    High,
}

impl PatdownProbability {
    /// All values in option order.
    pub const ALL: [Self; 4] = [Self::Off, Self::Low, Self::Medium, Self::High];

    /// The member name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

/// Settings of a single-player campaign (§2.2). Field docs name the
/// attribute used in the config and in presets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CampaignSettings {
    /// `PresetName`: a preset name, or empty for custom settings.
    pub preset_name: String,
    /// `TutorialEnabled`.
    pub tutorial_enabled: bool,
    /// `RadiationEnabled`.
    pub radiation_enabled: bool,
    /// `MaxMissionCount`, always within 1–10.
    pub max_mission_count: i32,
    /// `WorldHostility`.
    pub world_hostility: WorldHostility,
    /// `StartItemSet`: a start item set identifier, as written.
    pub start_item_set: String,
    /// `StartingBalanceAmount`.
    pub starting_balance: StartingBalance,
    /// `CrewVitalityMultiplier`.
    pub crew_vitality_multiplier: f32,
    /// `NonCrewVitalityMultiplier`.
    pub non_crew_vitality_multiplier: f32,
    /// `OxygenMultiplier`.
    pub oxygen_multiplier: f32,
    /// `FuelMultiplier`.
    pub fuel_multiplier: f32,
    /// `MissionRewardMultiplier`.
    pub mission_reward_multiplier: f32,
    /// `ExperienceRewardMultiplier`.
    pub experience_reward_multiplier: f32,
    /// `ShopPriceMultiplier`.
    pub shop_price_multiplier: f32,
    /// `ShipyardPriceMultiplier`.
    pub shipyard_price_multiplier: f32,
    /// `RepairFailMultiplier`.
    pub repair_fail_multiplier: f32,
    /// `ShowHuskWarning`.
    pub show_husk_warning: bool,
    /// `PatdownProbability`.
    pub patdown_probability: PatdownProbability,
}

impl Default for CampaignSettings {
    fn default() -> Self {
        Self {
            preset_name: "Normal".to_owned(),
            tutorial_enabled: true,
            radiation_enabled: false,
            max_mission_count: 2,
            world_hostility: WorldHostility::Medium,
            start_item_set: "normal".to_owned(),
            starting_balance: StartingBalance::Medium,
            crew_vitality_multiplier: 1.0,
            non_crew_vitality_multiplier: 1.0,
            oxygen_multiplier: 1.0,
            fuel_multiplier: 1.0,
            mission_reward_multiplier: 1.0,
            experience_reward_multiplier: 1.0,
            shop_price_multiplier: 1.0,
            shipyard_price_multiplier: 1.0,
            repair_fail_multiplier: 1.0,
            show_husk_warning: true,
            patdown_probability: PatdownProbability::Medium,
        }
    }
}

/// Range of a float setting in the settings window (§2.2 table).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatSetting {
    /// Attribute name of the setting (also the key for
    /// [`CampaignSettings::get_float`] / [`CampaignSettings::set_float`]).
    pub key: &'static str,
    /// Lowest value the window allows.
    pub min: f32,
    /// Highest value the window allows.
    pub max: f32,
    /// Step of the number input.
    pub step: f32,
}

/// The float settings in config order, with their window ranges.
/// Matches original behaviour: the multiplier range constants (oxygen and fuel
/// use the default range 0.2–2.0).
pub const FLOAT_SETTINGS: [FloatSetting; 9] = [
    float_setting("CrewVitalityMultiplier", 0.5, 2.0, 0.1),
    float_setting("NonCrewVitalityMultiplier", 0.5, 3.0, 0.1),
    float_setting("OxygenMultiplier", 0.2, 2.0, 0.1),
    float_setting("FuelMultiplier", 0.2, 2.0, 0.1),
    float_setting("MissionRewardMultiplier", 0.5, 2.0, 0.1),
    float_setting("ExperienceRewardMultiplier", 0.5, 2.0, 0.1),
    float_setting("ShopPriceMultiplier", 0.1, 3.0, 0.1),
    float_setting("ShipyardPriceMultiplier", 0.1, 3.0, 0.1),
    float_setting("RepairFailMultiplier", 0.5, 5.0, 0.5),
];

const fn float_setting(key: &'static str, min: f32, max: f32, step: f32) -> FloatSetting {
    FloatSetting {
        key,
        min,
        max,
        step,
    }
}

/// Index of a float setting in [`FLOAT_SETTINGS`] (case-insensitive).
fn float_index(name: &str) -> Option<usize> {
    FLOAT_SETTINGS
        .iter()
        .position(|f| f.key.eq_ignore_ascii_case(name))
}

/// `[Serialize]` int form: optional whitespace and sign, digits only.
fn parse_plain_int(v: &str) -> Option<i32> {
    v.trim().parse().ok()
}

/// `[Serialize]` float form: `.` decimal, exponent allowed, no group
/// separators and no `f` suffix.
fn parse_plain_float(v: &str) -> Option<f32> {
    let v = v.trim();
    if v.is_empty()
        || !v
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | 'e' | 'E'))
    {
        return None;
    }
    v.parse().ok()
}

/// Enum by member name (any case) or by index into `all`.
fn parse_enum<T: Copy>(v: &str, all: &[T], name: fn(T) -> &'static str) -> Option<T> {
    let v = v.trim();
    if let Some(value) = all.iter().find(|m| name(**m).eq_ignore_ascii_case(v)) {
        return Some(*value);
    }
    let index: usize = v.parse().ok()?;
    all.get(index).copied()
}

/// Shortest text that reads back as the same float (`1`, `1.5`, `1.3000001`).
fn format_float(v: f32) -> String {
    v.to_string()
}

fn format_bool(v: bool) -> String {
    if v { "True" } else { "False" }.to_owned()
}

impl CampaignSettings {
    /// Reads a `campaignsettings` element (config or preset): defaults first,
    /// then every attribute whose name matches a field, case-insensitively.
    /// Invalid enum values are reported and leave the default; invalid
    /// numbers silently leave the default. `MaxMissionCount` is clamped.
    pub fn from_element(e: &Element) -> Self {
        let mut s = Self::default();
        for (name, value) in &e.attributes {
            s.apply(name, value);
        }
        s
    }

    fn apply(&mut self, name: &str, value: &str) {
        let key = name.to_ascii_lowercase();
        let enum_error = |kind: &str| {
            tracing::error!("campaign settings: invalid {kind} value {value:?}; using the default");
        };
        match key.as_str() {
            "presetname" => self.preset_name = value.to_owned(),
            "tutorialenabled" => {
                self.tutorial_enabled = abyssal_xml::values::parse_serialized_bool(value);
            }
            "radiationenabled" => {
                self.radiation_enabled = abyssal_xml::values::parse_serialized_bool(value);
            }
            "showhuskwarning" => {
                self.show_husk_warning = abyssal_xml::values::parse_serialized_bool(value);
            }
            "maxmissioncount" => {
                if let Some(n) = parse_plain_int(value) {
                    self.set_max_mission_count(n);
                }
            }
            "worldhostility" => {
                match parse_enum(value, &WorldHostility::ALL, WorldHostility::name) {
                    Some(v) => self.world_hostility = v,
                    None => enum_error("WorldHostility"),
                }
            }
            "startingbalanceamount" => {
                match parse_enum(value, &StartingBalance::ALL, StartingBalance::name) {
                    Some(v) => self.starting_balance = v,
                    None => enum_error("StartingBalanceAmount"),
                }
            }
            "patdownprobability" => {
                match parse_enum(value, &PatdownProbability::ALL, PatdownProbability::name) {
                    Some(v) => self.patdown_probability = v,
                    None => enum_error("PatdownProbability"),
                }
            }
            "startitemset" => self.start_item_set = value.to_owned(),
            _ => {
                if let Some(slot) = self.float_mut(name)
                    && let Some(v) = parse_plain_float(value)
                {
                    *slot = v;
                }
            }
        }
    }

    /// Sets `MaxMissionCount`, clamped to 1–10 like every assignment in the
    /// original.
    pub fn set_max_mission_count(&mut self, n: i32) {
        self.max_mission_count = n.clamp(MIN_MISSION_COUNT, MAX_MISSION_COUNT);
    }

    /// The element's attributes as the original writes them (§2.2.1): every
    /// field, in its order, with `True`/`False`, enum member names and floats
    /// in shortest form.
    pub fn to_attributes(&self) -> Vec<(&'static str, String)> {
        let mut out = vec![
            ("PresetName", self.preset_name.clone()),
            ("TutorialEnabled", format_bool(self.tutorial_enabled)),
            ("RadiationEnabled", format_bool(self.radiation_enabled)),
            ("MaxMissionCount", self.max_mission_count.to_string()),
            ("WorldHostility", self.world_hostility.name().to_owned()),
            ("StartItemSet", self.start_item_set.clone()),
            (
                "StartingBalanceAmount",
                self.starting_balance.name().to_owned(),
            ),
        ];
        out.extend(FLOAT_SETTINGS.iter().map(|f| {
            let v = self.get_float(f.key).unwrap_or_default();
            (f.key, format_float(v))
        }));
        out.push(("ShowHuskWarning", format_bool(self.show_husk_warning)));
        out.push((
            "PatdownProbability",
            self.patdown_probability.name().to_owned(),
        ));
        out
    }

    fn float_mut(&mut self, name: &str) -> Option<&mut f32> {
        Some(match float_index(name)? {
            0 => &mut self.crew_vitality_multiplier,
            1 => &mut self.non_crew_vitality_multiplier,
            2 => &mut self.oxygen_multiplier,
            3 => &mut self.fuel_multiplier,
            4 => &mut self.mission_reward_multiplier,
            5 => &mut self.experience_reward_multiplier,
            6 => &mut self.shop_price_multiplier,
            7 => &mut self.shipyard_price_multiplier,
            _ => &mut self.repair_fail_multiplier,
        })
    }

    /// A float setting by attribute name (case-insensitive, see
    /// [`FLOAT_SETTINGS`]); `None` for other names.
    pub fn get_float(&self, name: &str) -> Option<f32> {
        Some(match float_index(name)? {
            0 => self.crew_vitality_multiplier,
            1 => self.non_crew_vitality_multiplier,
            2 => self.oxygen_multiplier,
            3 => self.fuel_multiplier,
            4 => self.mission_reward_multiplier,
            5 => self.experience_reward_multiplier,
            6 => self.shop_price_multiplier,
            7 => self.shipyard_price_multiplier,
            _ => self.repair_fail_multiplier,
        })
    }

    /// Sets a float setting by attribute name (case-insensitive). Not
    /// clamped: the settings window enforces the range. Unknown names are
    /// ignored.
    pub fn set_float(&mut self, name: &str, value: f32) {
        if let Some(slot) = self.float_mut(name) {
            *slot = value;
        }
    }
}

/// One derived value of `CampaignSettingDefinitions`: option name → number.
#[derive(Debug, Clone, PartialEq)]
struct Definition {
    name: String,
    options: Vec<(String, f64)>,
}

/// The presets and definitions of `Data/campaignsettings.xml` (§2.2.2).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CampaignPresets {
    /// Presets in file order.
    pub presets: Vec<CampaignSettings>,
    definitions: Vec<Definition>,
    /// The content does without radiation, whatever the settings say (Home &
    /// Harbor).
    pub no_radiation: bool,
}

impl CampaignPresets {
    /// Reads the presets file's root element (its name is not checked).
    pub fn parse(root: &Element) -> Self {
        let mut out = Self::default();
        for child in &root.children {
            if child.is("campaignsettings") {
                out.presets.push(CampaignSettings::from_element(child));
            } else if child.is("CampaignSettingDefinitions") {
                for def in &child.children {
                    out.add_definition(def);
                }
            }
        }
        out
    }

    fn add_definition(&mut self, def: &Element) {
        if self
            .definitions
            .iter()
            .any(|d| d.name.eq_ignore_ascii_case(&def.name))
        {
            tracing::error!(
                "campaign settings: duplicate definition {:?}; keeping the first",
                def.name
            );
            return;
        }
        let mut options = Vec::with_capacity(def.attributes.len());
        for (option, value) in &def.attributes {
            match abyssal_xml::values::parse_f32(value) {
                Ok(v) => options.push((option.clone(), f64::from(v))),
                Err(e) => tracing::error!(
                    "campaign settings: definition {:?}, option {option:?}: {e}",
                    def.name
                ),
            }
        }
        self.definitions.push(Definition {
            name: def.name.clone(),
            options,
        });
    }

    /// The value of definition `name` for `option` (both case-insensitive).
    pub fn definition(&self, name: &str, option: &str) -> Option<f64> {
        let def = self
            .definitions
            .iter()
            .find(|d| d.name.eq_ignore_ascii_case(name))?;
        def.options
            .iter()
            .find(|(o, _)| o.eq_ignore_ascii_case(option))
            .map(|(_, v)| *v)
    }

    /// The starting balance for `s`: the `StartingBalanceAmount` definition
    /// for its option, else an error and [`DEFAULT_INITIAL_MONEY`].
    pub fn initial_money(&self, s: &CampaignSettings) -> i32 {
        let option = s.starting_balance.name();
        match self.definition("StartingBalanceAmount", option) {
            Some(v) => v as i32,
            None => {
                tracing::error!(
                    "campaign settings: no StartingBalanceAmount value for {option:?}; using {DEFAULT_INITIAL_MONEY}"
                );
                DEFAULT_INITIAL_MONEY
            }
        }
    }

    /// The preset named `name` (case-insensitive).
    pub fn find(&self, name: &str) -> Option<&CampaignSettings> {
        self.presets
            .iter()
            .find(|p| p.preset_name.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn element(xml: &str) -> Element {
        Document::parse(xml).unwrap().root
    }

    #[test]
    fn missing_attributes_give_defaults() {
        let s = CampaignSettings::from_element(&element("<campaignsettings/>"));
        assert_eq!(s, CampaignSettings::default());
        assert_eq!(s.preset_name, "Normal");
        assert_eq!(s.start_item_set, "normal");
        assert_eq!(s.max_mission_count, 2);
    }

    #[test]
    fn names_and_enum_values_are_case_insensitive() {
        let s = CampaignSettings::from_element(&element(
            r#"<CampaignSettings PRESETNAME="Hard" worldhostility="hellish"
                 startingbalanceamount="LOW" PatdownProbability="0" oxygenmultiplier="0.7"
                 StartItemSet="Hard" unknown="1"/>"#,
        ));
        assert_eq!(s.preset_name, "Hard");
        assert_eq!(s.world_hostility, WorldHostility::Hellish);
        assert_eq!(s.starting_balance, StartingBalance::Low);
        assert_eq!(
            s.patdown_probability,
            PatdownProbability::Off,
            "numbers index the members"
        );
        assert_eq!(s.oxygen_multiplier, 0.7);
        assert_eq!(s.start_item_set, "Hard", "identifier kept as written");
    }

    #[test]
    fn bad_values_keep_defaults() {
        let s = CampaignSettings::from_element(&element(
            r#"<c worldhostility="extreme" startingbalanceamount="9" fuelmultiplier="1,5"
                 shoppricemultiplier="2f" maxmissioncount="3.0"/>"#,
        ));
        assert_eq!(s.world_hostility, WorldHostility::Medium);
        assert_eq!(s.starting_balance, StartingBalance::Medium);
        assert_eq!(s.fuel_multiplier, 1.0, "no group separators");
        assert_eq!(s.shop_price_multiplier, 1.0, "no f suffix");
        assert_eq!(s.max_mission_count, 2, "plain integer form only");
    }

    #[test]
    fn bools_are_true_only_for_true() {
        let s = CampaignSettings::from_element(&element(
            r#"<c tutorialenabled="1" radiationenabled="TRUE" showhuskwarning=" true"/>"#,
        ));
        assert!(!s.tutorial_enabled);
        assert!(s.radiation_enabled);
        assert!(!s.show_husk_warning, "not trimmed");
    }

    #[test]
    fn mission_count_is_clamped() {
        let high = CampaignSettings::from_element(&element(r#"<c maxmissioncount="50"/>"#));
        assert_eq!(high.max_mission_count, 10);
        let low = CampaignSettings::from_element(&element(r#"<c maxmissioncount="-3"/>"#));
        assert_eq!(low.max_mission_count, 1);
    }

    #[test]
    fn attributes_follow_the_original_order_and_forms() {
        let mut s = CampaignSettings {
            preset_name: String::new(),
            radiation_enabled: true,
            world_hostility: WorldHostility::High,
            ..CampaignSettings::default()
        };
        s.set_float("crewvitalitymultiplier", 1.5);
        s.set_float("RepairFailMultiplier", 1.3000001);
        let text: String = s
            .to_attributes()
            .iter()
            .map(|(k, v)| format!(" {k}=\"{v}\""))
            .collect();
        assert_eq!(
            text,
            " PresetName=\"\" TutorialEnabled=\"True\" RadiationEnabled=\"True\" \
             MaxMissionCount=\"2\" WorldHostility=\"High\" StartItemSet=\"normal\" \
             StartingBalanceAmount=\"Medium\" CrewVitalityMultiplier=\"1.5\" \
             NonCrewVitalityMultiplier=\"1\" OxygenMultiplier=\"1\" FuelMultiplier=\"1\" \
             MissionRewardMultiplier=\"1\" ExperienceRewardMultiplier=\"1\" \
             ShopPriceMultiplier=\"1\" ShipyardPriceMultiplier=\"1\" \
             RepairFailMultiplier=\"1.3000001\" ShowHuskWarning=\"True\" \
             PatdownProbability=\"Medium\""
        );
    }

    #[test]
    fn written_attributes_read_back() {
        let mut s = CampaignSettings {
            preset_name: "Custom".into(),
            patdown_probability: PatdownProbability::Off,
            ..CampaignSettings::default()
        };
        s.set_float("ShopPriceMultiplier", 0.1 + 0.1 + 0.1);
        let attrs: String = s
            .to_attributes()
            .iter()
            .map(|(k, v)| format!(" {k}=\"{v}\""))
            .collect();
        let back = CampaignSettings::from_element(&element(&format!("<c{attrs}/>")));
        assert_eq!(back, s);
    }

    #[test]
    fn float_table_covers_every_multiplier() {
        let mut s = CampaignSettings::default();
        for (i, f) in FLOAT_SETTINGS.iter().enumerate() {
            s.set_float(f.key, i as f32);
            assert!(f.min < f.max && f.step > 0.0);
        }
        for (i, f) in FLOAT_SETTINGS.iter().enumerate() {
            assert_eq!(s.get_float(&f.key.to_lowercase()), Some(i as f32));
        }
        assert_eq!(s.get_float("MaxMissionCount"), None);
        assert_eq!(s.repair_fail_multiplier, 8.0);
    }

    const PRESETS: &str = r#"<Whatever>
        <campaignsettingdefinitions>
          <StartingBalanceAmount low="100" MEDIUM="200.5" />
          <startingbalanceamount low="1" medium="2" high="3" />
          <LevelDifficultyMultiplier low="0.6" bad="x" />
        </campaignsettingdefinitions>
        <CampaignSettings presetname="Easy" StartingBalanceAmount="high" />
        <other presetname="Ignored" />
        <campaignSettings presetname="Normal" StartingBalanceAmount="medium" />
        <CampaignSettings presetname="Cheap" StartingBalanceAmount="low" />
      </Whatever>"#;

    #[test]
    fn presets_and_initial_money() {
        let p = CampaignPresets::parse(&element(PRESETS));
        let names: Vec<_> = p.presets.iter().map(|s| s.preset_name.as_str()).collect();
        assert_eq!(names, ["Easy", "Normal", "Cheap"]);
        assert_eq!(
            p.find("normal").map(|s| s.starting_balance),
            Some(StartingBalance::Medium)
        );
        assert!(p.find("Hard").is_none());
        assert_eq!(p.initial_money(&p.presets[2]), 100);
        assert_eq!(p.initial_money(&p.presets[1]), 200, "truncated");
        assert_eq!(
            p.initial_money(&p.presets[0]),
            DEFAULT_INITIAL_MONEY,
            "the duplicate definition with `high` was dropped"
        );
        assert_eq!(
            p.definition("leveldifficultymultiplier", "LOW"),
            Some(0.6f32.into())
        );
        assert_eq!(p.definition("LevelDifficultyMultiplier", "bad"), None);
    }

    #[test]
    fn empty_presets_fall_back() {
        let p = CampaignPresets::parse(&element("<CampaignSettingPresets/>"));
        assert!(p.presets.is_empty());
        assert_eq!(
            p.initial_money(&CampaignSettings::default()),
            DEFAULT_INITIAL_MONEY
        );
    }

    #[test]
    #[ignore = "needs ABYSSAL_GAME_DIR"]
    fn vanilla_presets() {
        let Some(dir) = std::env::var_os("ABYSSAL_GAME_DIR") else {
            return;
        };
        let bytes =
            std::fs::read(std::path::Path::new(&dir).join("Data/campaignsettings.xml")).unwrap();
        let p = CampaignPresets::parse(&Document::parse_bytes(&bytes).unwrap().root);
        let names: Vec<_> = p.presets.iter().map(|s| s.preset_name.as_str()).collect();
        assert_eq!(names, ["Easy", "Normal", "Hard", "Abyssal"]);

        use PatdownProbability as P;
        use StartingBalance as B;
        use WorldHostility as W;
        // (tutorial, radiation, funds, item set, missions, hostility, nine
        // multipliers in table order, patdown, husk warning)
        type Row = (bool, bool, B, &'static str, i32, W, [f32; 9], P, bool);
        let expected: [Row; 4] = [
            (
                true,
                false,
                B::High,
                "easy",
                2,
                W::Low,
                [1.1, 1.0, 1.2, 1.2, 1.0, 1.0, 0.9, 0.9, 1.0],
                P::Low,
                true,
            ),
            (
                true,
                false,
                B::Medium,
                "normal",
                2,
                W::Medium,
                [1.0; 9],
                P::Medium,
                true,
            ),
            (
                false,
                false,
                B::Low,
                "hard",
                2,
                W::High,
                [1.0, 1.0, 0.7, 0.9, 1.0, 1.0, 1.5, 1.0, 2.0],
                P::High,
                false,
            ),
            (
                false,
                false,
                B::Low,
                "hard",
                2,
                W::High,
                [0.9, 1.1, 0.4, 0.8, 0.8, 0.8, 2.0, 1.2, 5.0],
                P::High,
                false,
            ),
        ];
        for (s, e) in p.presets.iter().zip(expected) {
            let floats = FLOAT_SETTINGS.map(|f| s.get_float(f.key).unwrap());
            assert_eq!(
                (
                    s.tutorial_enabled,
                    s.radiation_enabled,
                    s.starting_balance,
                    s.start_item_set.as_str(),
                    s.max_mission_count,
                    s.world_hostility,
                    floats,
                    s.patdown_probability,
                    s.show_husk_warning,
                ),
                e,
                "preset {}",
                s.preset_name
            );
        }
        let money = |b| {
            p.initial_money(&CampaignSettings {
                starting_balance: b,
                ..CampaignSettings::default()
            })
        };
        assert_eq!(
            (money(B::Low), money(B::Medium), money(B::High)),
            (6000, 8500, 10000)
        );
    }
}

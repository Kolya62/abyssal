// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby's two lists of settings: those of the game mode and the
//! general ones about respawning.
//! Rules: `docs/specs/net-lobby-screen.md` §6, §7.

use super::missions::DIMMED;
use super::model::{
    BotSpawnMode, Choice, LobbyAction, LobbyContent, LobbyData, LobbySetting, LobbySettings,
    MAX_PLAYERS, RANDOM, RespawnMode,
};
use super::perks::PerksPage;
use super::subs::display_name;
use super::widgets::{
    Carousel, Slider, SliderSpec, fit_row, gap, named, percent, px, readable_time, sub_header,
};
use crate::color::Color;
use crate::hud::character::paint::gradient;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Highest traitor danger.
const DANGERS: usize = 3;

/// The settings with a slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SliderKey {
    WinScore,
    StunResist,
    Difficulty,
    Traitors,
    Interval,
    MinRespawn,
    Transport,
    LossOnDeath,
    LossOnRespawn,
    ReplaceCost,
}

/// The settings with a tick box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TickKey {
    TrackOpponent,
    SpawnMonsters,
    SpawnWrecks,
    Shuttle,
    BotTakeover,
    Ironman,
}

/// The settings with a carousel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CarouselKey {
    BotCount,
    BotSpawnMode,
    TraitorPlayers,
    Respawn,
}

/// The settings with a dropdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DropKey {
    Outpost,
    Biome,
    Shuttle,
}

/// The right end of the transport time slider means "no limit".
const TRANSPORT_END: f32 = 660.0;

impl SliderKey {
    fn spec(self) -> SliderSpec<'static> {
        let (header, tooltip, range, step) = match self {
            Self::WinScore => (
                "ServerSettingsWinScorePvP",
                "ServerSettingsWinScorePvPTooltip",
                [10.0, 1000.0],
                10.0,
            ),
            Self::StunResist => (
                "",
                "gamemodesettings.stunresistancetooltip",
                [0.0, 1.0],
                0.1,
            ),
            Self::Difficulty => (
                "LevelDifficulty",
                "LevelDifficultyExplanation",
                [0.0, 100.0],
                1.0,
            ),
            Self::Traitors => (
                "traitor.probability",
                "traitor.probability.tooltip",
                [0.0, 1.0],
                0.01,
            ),
            Self::Interval => ("ServerSettingsRespawnInterval", "", [10.0, 600.0], 10.0),
            Self::MinRespawn => (
                "ServerSettingsMinRespawn",
                "ServerSettingsMinRespawnToolTip",
                [0.0, 1.0],
                0.1,
            ),
            Self::Transport => (
                "ServerSettingsRespawnDuration",
                "ServerSettingsRespawnDurationTooltip",
                [60.0, TRANSPORT_END],
                60.0,
            ),
            Self::LossOnDeath => (
                "ServerSettingsSkillLossPercentageOnDeath",
                "ServerSettingsSkillLossPercentageOnDeathToolTip",
                [0.0, 100.0],
                1.0,
            ),
            Self::LossOnRespawn => (
                "ServerSettingsSkillLossPercentageOnImmediateRespawn",
                "ServerSettingsSkillLossPercentageOnImmediateRespawnToolTip",
                [0.0, 100.0],
                1.0,
            ),
            Self::ReplaceCost => (
                "ServerSettings.ReplaceCostPercentage",
                "ServerSettings.ReplaceCostPercentage.tooltip",
                [0.0, 200.0],
                10.0,
            ),
        };
        SliderSpec {
            header,
            tooltip,
            range,
            step,
        }
    }

    /// The setting as a place on the slider.
    fn value(self, s: &LobbySettings) -> f32 {
        match self {
            Self::WinScore => s.pvp_win_score as f32,
            Self::StunResist => s.pvp_stun_resist,
            Self::Difficulty => s.difficulty,
            Self::Traitors => s.traitor_probability,
            Self::Interval => s.respawn_interval,
            Self::MinRespawn => s.min_respawn_ratio,
            Self::Transport if s.max_transport_time <= 0.0 => TRANSPORT_END,
            Self::Transport => s.max_transport_time,
            Self::LossOnDeath => s.skill_loss_on_death,
            Self::LossOnRespawn => s.skill_loss_on_respawn,
            Self::ReplaceCost => s.replace_cost,
        }
    }

    fn setting(self, v: f32) -> LobbySetting {
        match self {
            Self::WinScore => LobbySetting::PvpWinScore(v.round() as i32),
            Self::StunResist => LobbySetting::PvpStunResist(v),
            Self::Difficulty => LobbySetting::Difficulty(v),
            Self::Traitors => LobbySetting::TraitorProbability(v),
            Self::Interval => LobbySetting::RespawnInterval(v),
            Self::MinRespawn => LobbySetting::MinRespawnRatio(v),
            Self::Transport if v >= TRANSPORT_END => LobbySetting::MaxTransportTime(0.0),
            Self::Transport => LobbySetting::MaxTransportTime(v),
            Self::LossOnDeath => LobbySetting::SkillLossOnDeath(v),
            Self::LossOnRespawn => LobbySetting::SkillLossOnRespawn(v),
            Self::ReplaceCost => LobbySetting::ReplaceCost(v),
        }
    }

    /// The shown value and its colour, for a value and the bar's position.
    fn shown(
        self,
        ui: &Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        v: f32,
        position: f32,
    ) -> (String, Option<Color>) {
        let color = |name: &str| named(ui, name);
        match self {
            Self::WinScore => (
                t.game("ServerSettingsWinScoreValuePvP")
                    .replace("[value]", &format!("{v:.0}")),
                None,
            ),
            Self::StunResist => (
                t.game("gamemodesettings.stunresistance")
                    .replace("[percentage]", &format!("{:.0}", v * 100.0)),
                None,
            ),
            Self::Difficulty => {
                let n = content.difficulties.len();
                let at = ((n as f32 * position) as usize).min(n.saturating_sub(1));
                let number = percent(t, v / 100.0);
                let text = match content.difficulties.get(at) {
                    Some(name) => format!("{name} ({number})"),
                    None => number,
                };
                let color = gradient(position, &["Green", "Orange", "Red"].map(color));
                (text, Some(color))
            }
            Self::Traitors => {
                let color = if position <= 0.0 {
                    color("Green")
                } else {
                    gradient(position, &["Yellow", "Orange", "Red"].map(color))
                };
                (percent(t, v), Some(color))
            }
            Self::Interval => (readable_time(t, v), None),
            Self::MinRespawn => (percent(t, v), None),
            Self::Transport if v >= TRANSPORT_END => (t.game("Unlimited"), None),
            Self::Transport => (readable_time(t, v), None),
            Self::LossOnDeath | Self::LossOnRespawn => (percent(t, v / 100.0), None),
            Self::ReplaceCost if v < 1.0 => {
                (t.game("ServerSettings.ReplaceCostPercentage.Free"), None)
            }
            Self::ReplaceCost => (percent(t, v / 100.0), None),
        }
    }

    /// §7.1.
    fn enabled(self, d: &LobbyData) -> bool {
        let mode = d.settings.respawn_mode;
        let mid_round = mode != RespawnMode::BetweenRounds;
        d.may.manage_settings
            && match self {
                Self::WinScore | Self::StunResist | Self::Traitors => true,
                Self::Difficulty => !d.is_campaign(),
                Self::Interval | Self::MinRespawn | Self::Transport => mid_round,
                Self::LossOnDeath => mode != RespawnMode::Permadeath,
                Self::LossOnRespawn => mid_round && mode != RespawnMode::Permadeath,
                Self::ReplaceCost => TickKey::BotTakeover.enabled(d),
            }
    }
}

impl TickKey {
    fn label(self) -> [&'static str; 2] {
        match self {
            Self::TrackOpponent => [
                "ServerSettingsTrackOpponentInPvP",
                "gamemodesettings.markenemylocationtooltip",
            ],
            Self::SpawnMonsters => [
                "gamemodesettings.spawnmonsters",
                "gamemodesettings.spawnmonsterstooltip",
            ],
            Self::SpawnWrecks => [
                "gamemodesettings.spawnwrecks",
                "gamemodesettings.spawnwreckstooltip",
            ],
            Self::Shuttle => ["RespawnShuttle", "RespawnShuttleExplanation"],
            Self::BotTakeover => ["AllowBotTakeover", "AllowBotTakeover.Tooltip"],
            Self::Ironman => ["IronmanMode", "IronmanMode.Tooltip"],
        }
    }

    fn value(self, s: &LobbySettings) -> bool {
        match self {
            Self::TrackOpponent => s.pvp_track_opponent,
            Self::SpawnMonsters => s.pvp_spawn_monsters,
            Self::SpawnWrecks => s.pvp_spawn_wrecks,
            Self::Shuttle => s.use_shuttle,
            Self::BotTakeover => s.allow_bot_takeover,
            Self::Ironman => s.ironman,
        }
    }

    fn setting(self, on: bool) -> LobbySetting {
        match self {
            Self::TrackOpponent => LobbySetting::PvpTrackOpponent(on),
            Self::SpawnMonsters => LobbySetting::PvpSpawnMonsters(on),
            Self::SpawnWrecks => LobbySetting::PvpSpawnWrecks(on),
            Self::Shuttle => LobbySetting::UseShuttle(on),
            Self::BotTakeover => LobbySetting::AllowBotTakeover(on),
            Self::Ironman => LobbySetting::Ironman(on),
        }
    }

    fn enabled(self, d: &LobbyData) -> bool {
        let mode = d.settings.respawn_mode;
        let permadeath = mode == RespawnMode::Permadeath && !d.round_running;
        d.may.manage_settings
            && match self {
                Self::TrackOpponent | Self::SpawnMonsters | Self::SpawnWrecks => true,
                Self::Shuttle => mode != RespawnMode::BetweenRounds && !d.round_running,
                Self::BotTakeover => permadeath && !d.settings.ironman,
                Self::Ironman => permadeath,
            }
    }
}

impl CarouselKey {
    fn index(self, s: &LobbySettings) -> usize {
        match self {
            Self::BotCount => usize::from(s.bot_count),
            Self::BotSpawnMode => usize::from(s.bot_spawn_mode == BotSpawnMode::Fill),
            Self::TraitorPlayers => usize::from(s.traitors_min_players.max(1) - 1),
            Self::Respawn => RespawnMode::ALL
                .iter()
                .position(|m| *m == s.respawn_mode)
                .unwrap_or(0),
        }
    }

    fn setting(self, index: usize) -> LobbySetting {
        let n = u8::try_from(index).unwrap_or(0);
        match self {
            Self::BotCount => LobbySetting::BotCount(n),
            Self::BotSpawnMode if index == 1 => LobbySetting::BotSpawnMode(BotSpawnMode::Fill),
            Self::BotSpawnMode => LobbySetting::BotSpawnMode(BotSpawnMode::Normal),
            Self::TraitorPlayers => LobbySetting::TraitorsMinPlayers(n + 1),
            Self::Respawn => {
                LobbySetting::RespawnMode(RespawnMode::ALL.get(index).copied().unwrap_or_default())
            }
        }
    }

    fn enabled(self, d: &LobbyData) -> bool {
        d.may.manage_settings
            && match self {
                Self::BotCount | Self::BotSpawnMode => !d.campaign_running,
                Self::TraitorPlayers => d.settings.traitor_probability > 0.0,
                Self::Respawn => !d.round_running,
            }
    }
}

/// A dropdown with identifiers behind its entries.
#[derive(Debug)]
struct Drop {
    key: DropKey,
    /// The list row it is in.
    row: NodeId,
    drop: NodeId,
    entries: Vec<Choice>,
}

impl Drop {
    fn build(ui: &mut Ui, key: DropKey, row: NodeId, place: Layout) -> Self {
        let drop = ui.drop_down(Some(row), place, &[], None, StyleRef::Default);
        Self {
            key,
            row,
            drop,
            entries: Vec::new(),
        }
    }

    /// Shows these entries with one of them chosen; an open list closes
    /// only when the entries changed.
    fn set(&mut self, ui: &mut Ui, entries: Vec<Choice>, selected: Option<usize>) {
        if self.entries != entries {
            // As large as before: the row has been laid out already.
            let r = ui.rect(self.drop);
            ui.remove(self.drop);
            let names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
            self.drop = ui.drop_down(
                Some(self.row),
                Layout::abs(r.w, r.h),
                &names,
                None,
                StyleRef::Default,
            );
            if let Some((button, list)) = ui.drop_down_parts(self.drop) {
                ui.set_auto_scale(button, true, false);
                // Wide lists, to the right from the box's left edge.
                let wide = if self.key == DropKey::Shuttle {
                    1.5
                } else {
                    2.0
                };
                let rows = if self.key == DropKey::Shuttle { 10 } else { 6 };
                ui.set_drop_down_list_size(self.drop, wide, rows);
                let left = [Anchor::BottomLeft, Anchor::TopLeft];
                let right = [Anchor::BottomRight, Anchor::TopRight];
                // Abyssal: the last column's lists open to the left, or they
                // would lie over the chat.
                let [a, p] = if self.key == DropKey::Shuttle {
                    right
                } else {
                    left
                };
                ui.set_anchor(list, a, p);
                for item in ui.list_items(list) {
                    ui.set_auto_scale(item, true, false);
                }
            }
            ui.dim_disabled_tree(self.drop, DIMMED);
            self.entries = entries;
        }
        if let Some(i) = selected
            && ui.drop_down_selected(self.drop) != Some(i)
        {
            ui.select_drop_down(self.drop, i);
        }
    }
}

/// A row whose label wraps: the row, the label and the control beside it.
#[derive(Debug)]
struct Labelled {
    row: NodeId,
    label: NodeId,
    control: i32,
}

/// Both lists.
#[derive(Debug)]
pub(super) struct Settings {
    lists: [NodeId; 2],
    widths: [i32; 2],
    sliders: Vec<(SliderKey, Slider)>,
    ticks: Vec<(TickKey, NodeId)>,
    carousels: Vec<(CarouselKey, Carousel)>,
    drops: Vec<Drop>,
    labelled: Vec<Labelled>,
    seed: NodeId,
    seed_row: NodeId,
    danger_label: NodeId,
    danger_buttons: [NodeId; 2],
    marks: Vec<NodeId>,
    /// The tabs of the general settings and of the perks.
    pages: [NodeId; 2],
    /// What holds the tabs and both pages.
    general: NodeId,
    perks: PerksPage,
}

/// A row of a list: a wrapped label at the left, room for a control.
fn labelled_row(
    ui: &mut Ui,
    list: NodeId,
    text: &str,
    tooltip: Option<String>,
    w: f32,
) -> (NodeId, NodeId) {
    let row = ui.group(Some(list), Layout::rel(1.0, 0.1), true, Anchor::CenterLeft);
    ui.set_group(row, 0, 0.0, true);
    let label = ui.text(
        Some(row),
        Layout::rel(w, 1.0),
        text,
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(label, None, true, None);
    ui.set_tooltip(label, tooltip);
    (row, label)
}

impl Settings {
    /// Builds the mode's settings into one column, the general ones into
    /// another.
    pub fn build(
        ui: &mut Ui,
        parent: NodeId,
        beside: NodeId,
        t: &dyn MenuTexts,
        content: &LobbyContent,
    ) -> Self {
        // --- the game mode's settings ---
        let holder = ui.group(Some(parent), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(holder, 0, 0.0, true);
        sub_header(ui, holder, &t.game("GameModeSettings"));
        let mode_list = ui.list_box(Some(holder), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_selectable(mode_list, false);
        ui.recompute();
        let list = ui.list_content(mode_list);
        let line = ui.style_height("GUITextBox").unwrap_or(px(ui, 30.0)).max(1);

        let mut sliders = Vec::new();
        let mut ticks = Vec::new();
        let mut carousels = Vec::new();
        let mut labelled = Vec::new();
        let mut drops = Vec::new();
        let slider = |ui: &mut Ui, list: NodeId, key: SliderKey| {
            (key, Slider::build(ui, list, t, key.spec()))
        };
        let tick = |ui: &mut Ui, parent: NodeId, key: TickKey| {
            let [label, tip] = key.label();
            let mut label = t.game(label);
            if key == TickKey::Ironman {
                label = label.to_uppercase();
            }
            let id = ui.tick_box(
                Some(parent),
                Layout::rel(1.0, 1.0),
                &label,
                StyleRef::Default,
            );
            ui.set_tooltip(id, Some(t.game(tip)));
            ui.set_auto_scale(id, true, false);
            (key, id)
        };
        for key in [SliderKey::WinScore, SliderKey::StunResist] {
            sliders.push(slider(ui, list, key));
        }
        for key in [
            TickKey::TrackOpponent,
            TickKey::SpawnMonsters,
            TickKey::SpawnWrecks,
        ] {
            ticks.push(tick(ui, list, key));
        }
        for (key, label, tip) in [
            (
                DropKey::Outpost,
                "gamemodesettings.outpost",
                Some("gamemodesettings.outposttooltip"),
            ),
            (DropKey::Biome, "biome", None),
        ] {
            let tip = tip.map(|k| t.game(k));
            let (row, label) = labelled_row(ui, list, &t.game(label), tip, 0.5);
            drops.push(Drop::build(ui, key, row, Layout::rel(0.5, 1.0)));
            labelled.push(Labelled {
                row,
                label,
                control: line,
            });
        }
        let (seed_row, label) = labelled_row(ui, list, &t.game("LevelSeed"), None, 0.5);
        let seed = ui.text_box(
            Some(seed_row),
            Layout::rel(0.5, 1.0),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        labelled.push(Labelled {
            row: seed_row,
            label,
            control: line,
        });
        sliders.push(slider(ui, list, SliderKey::Difficulty));

        let carousel = |ui: &mut Ui,
                        list: NodeId,
                        key: CarouselKey,
                        label: [&str; 2],
                        w: [f32; 2],
                        values: Vec<(String, String)>| {
            let tip = (!label[1].is_empty()).then(|| t.game(label[1]));
            let (row, text) = labelled_row(ui, list, &t.game(label[0]), tip, w[0]);
            let it = Carousel::build(ui, row, w[1], values);
            let row = Labelled {
                row,
                label: text,
                control: line,
            };
            ((key, it), row)
        };
        let numbers = |from: u8| {
            (from..=MAX_PLAYERS)
                .map(|n| (n.to_string(), String::new()))
                .collect::<Vec<_>>()
        };
        sub_header(ui, list, &t.game("BotSettings"));
        let (it, row) = carousel(
            ui,
            list,
            CarouselKey::BotCount,
            ["BotCount", ""],
            [0.7, 0.5],
            numbers(0),
        );
        carousels.push(it);
        labelled.push(row);
        let modes = ["Normal", "Fill"].map(|m| {
            let tip = format!("botspawnmode.{m}.tooltip");
            (m.to_owned(), t.game(&tip))
        });
        let (it, row) = carousel(
            ui,
            list,
            CarouselKey::BotSpawnMode,
            ["BotSpawnMode", ""],
            [0.7, 0.5],
            modes.to_vec(),
        );
        carousels.push(it);
        labelled.push(row);

        sub_header(ui, list, &t.game("TraitorSettings"));
        let space = gap(ui, list, 1.0, 0.01);
        let five = px(ui, 5.0);
        ui.set_limits(space, [0, five], [i32::MAX, five]);
        sliders.push(slider(ui, list, SliderKey::Traitors));
        let (row, danger_label) = labelled_row(
            ui,
            list,
            &t.game("traitor.dangerlevelsetting"),
            Some(t.game("traitor.dangerlevelsetting.tooltip")),
            0.7,
        );
        labelled.push(Labelled {
            row,
            label: danger_label,
            control: line,
        });
        let control = ui.group(Some(row), Layout::rel(0.5, 1.0), true, Anchor::CenterLeft);
        ui.set_group(control, 0, 0.05, true);
        let arrow = |ui: &mut Ui, style: &str| {
            ui.button(
                Some(control),
                Layout::rel(0.15, 1.0),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            )
        };
        let less = arrow(ui, "GUIButtonToggleLeft");
        let group = ui.group(
            Some(control),
            Layout::rel(0.7, 1.0),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(group, 1, 0.0, true);
        let marks = (1..=DANGERS)
            .map(|i| {
                let mark = ui.image(
                    Some(group),
                    Layout::rel(0.75, 0.75),
                    StyleRef::Named("DifficultyIndicator"),
                );
                ui.set_rich_tooltip(
                    mark,
                    Some(format!(
                        "\u{2016}color:255,255,255\u{2016}{}\u{2016}color:end\u{2016}\n{}",
                        t.game(&format!("traitor.dangerlevel.{i}")),
                        t.game(&format!("traitor.dangerlevel.{i}.description")),
                    )),
                );
                mark
            })
            .collect();
        let more = arrow(ui, "GUIButtonToggleRight");
        let (it, row) = carousel(
            ui,
            list,
            CarouselKey::TraitorPlayers,
            [
                "ServerSettingsTraitorsMinPlayerCount",
                "ServerSettingsTraitorsMinPlayerCountToolTip",
            ],
            [0.7, 0.5],
            numbers(1),
        );
        carousels.push(it);
        labelled.push(row);

        // --- the general settings ---
        let holder = ui.group(Some(beside), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(holder, 0, 0.0, true);
        let tabs = ui.group(Some(holder), Layout::rel(1.0, 0.066), true, Anchor::TopLeft);
        ui.set_group(tabs, 0, 0.02, true);
        let pages = ["respawnsettings", "disembarkpointsettings"].map(|key| {
            let tab = ui.button(
                Some(tabs),
                Layout::rel(0.5, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Named("GUITabButton"),
            );
            ui.set_auto_scale(tab, true, false);
            tab
        });
        ui.set_selected(pages[0], true);
        let general_list = ui.list_box(Some(holder), Layout::rel(1.0, 0.934), StyleRef::Default);
        ui.set_list_selectable(general_list, false);
        ui.recompute();
        let list = ui.list_content(general_list);
        let modes = RespawnMode::ALL.map(|m| {
            (
                t.game(&format!("respawnmode.{}", m.name())),
                t.game(&format!("respawnmode.{}.tooltip", m.name())),
            )
        });
        let (it, row) = carousel(
            ui,
            list,
            CarouselKey::Respawn,
            ["RespawnMode", ""],
            [0.4, 0.6],
            modes.to_vec(),
        );
        carousels.push(it);
        labelled.push(row);
        let row = ui.group(Some(list), Layout::rel(1.0, 0.05), true, Anchor::CenterLeft);
        ui.set_group(row, 0, 0.0, true);
        ui.set_limits(row, [0, line], [i32::MAX, line]);
        ticks.push(tick(ui, row, TickKey::Shuttle));
        drops.push(Drop::build(
            ui,
            DropKey::Shuttle,
            row,
            Layout::rel(1.0, 1.0),
        ));
        for key in [
            SliderKey::Interval,
            SliderKey::MinRespawn,
            SliderKey::Transport,
            SliderKey::LossOnDeath,
            SliderKey::LossOnRespawn,
            SliderKey::ReplaceCost,
        ] {
            sliders.push(slider(ui, list, key));
        }
        for key in [TickKey::BotTakeover, TickKey::Ironman] {
            ticks.push(tick(ui, list, key));
        }
        for list in [mode_list, general_list] {
            ui.dim_disabled_tree(ui.list_content(list), DIMMED);
        }
        let perks = PerksPage::build(ui, holder, t, content);
        Self {
            lists: [mode_list, general_list],
            widths: [0; 2],
            sliders,
            ticks,
            carousels,
            drops,
            labelled,
            seed,
            seed_row,
            danger_label,
            danger_buttons: [less, more],
            marks,
            pages,
            general: holder,
            perks,
        }
    }

    /// Row heights follow the wrapped labels.
    fn fit(&mut self, ui: &mut Ui) {
        for _ in 0..3 {
            ui.recompute();
            let widths = self.lists.map(|l| ui.rect(ui.list_content(l)).w);
            if widths == self.widths {
                return;
            }
            self.widths = widths;
            for l in &self.labelled {
                fit_row(ui, l.row, l.label, l.control);
            }
            for (_, s) in &self.sliders {
                s.fit(ui);
            }
            self.fit_shuttle(ui);
        }
    }

    /// The shuttle's tick box shares its row with the dropdown: its words
    /// get smaller, and two lines when they would get too small.
    fn fit_shuttle(&self, ui: &mut Ui) {
        let tick = self.ticks.iter().find(|x| x.0 == TickKey::Shuttle);
        let label = tick.and_then(|x| ui.tick_box_label(x.1));
        let Some(label) = label else { return };
        ui.set_text_options(label, None, false, None);
        ui.set_auto_scale(label, true, false);
        if ui.text_scale(label) < 0.75 {
            ui.set_text_options(label, None, true, None);
            ui.fit_words(&[label], 1.0);
        }
    }

    fn show_value(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        key: SliderKey,
        s: &Slider,
    ) {
        let (text, color) = key.shown(ui, t, content, s.value(ui), s.position(ui));
        s.show(ui, &text);
        if let Some(c) = color {
            let dim = c.mul_alpha(DIMMED);
            ui.set_text_state_colors(s.label, [c, c, c, dim]);
        }
    }

    pub fn sync(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        old: Option<&LobbyData>,
        d: &LobbyData,
    ) {
        let was = old.map(|o| &o.settings);
        let now = &d.settings;
        for (key, s) in &self.sliders {
            if was.is_none_or(|w| key.value(w) != key.value(now)) {
                s.set(ui, key.value(now));
                Self::show_value(ui, t, content, *key, s);
            }
            ui.set_tree_enabled(s.root, key.enabled(d));
        }
        for (key, id) in &self.ticks {
            if was.is_none_or(|w| key.value(w) != key.value(now)) {
                ui.set_ticked(*id, key.value(now));
            }
            ui.set_tree_enabled(*id, key.enabled(d));
        }
        for (key, c) in &mut self.carousels {
            if was.is_none_or(|w| key.index(w) != key.index(now)) {
                c.select(ui, key.index(now));
            }
            ui.set_tree_enabled(c.root, key.enabled(d));
        }
        if was.is_none_or(|w| w.level_seed != now.level_seed)
            && ui.keyboard_focus() != Some(self.seed)
        {
            ui.set_text_box_text(self.seed, &now.level_seed);
        }
        ui.set_tree_enabled(self.seed_row, d.may.manage_settings && !d.is_campaign());

        // Dropdowns.
        let random = Choice {
            identifier: RANDOM.to_owned(),
            name: t.game("random"),
        };
        for drop in &mut self.drops {
            let mut entries = Vec::new();
            let (wanted, before, enabled) = match drop.key {
                DropKey::Outpost => {
                    entries.push(random.clone());
                    entries.extend(d.outposts.iter().cloned());
                    let shown = d.has_missions() && !d.outposts.is_empty();
                    ui.set_visible(drop.row, shown);
                    (&now.outpost, was.map(|w| &w.outpost), true)
                }
                DropKey::Biome => {
                    entries.push(random.clone());
                    entries.extend(content.biomes.iter().cloned());
                    ui.set_visible(drop.row, !d.is_campaign());
                    (&now.biome, was.map(|w| &w.biome), true)
                }
                DropKey::Shuttle => {
                    entries.extend(d.subs.iter().filter(|s| s.shuttle).map(|s| Choice {
                        identifier: format!("{}\n{}", s.key.name, s.key.hash),
                        name: display_name(t, s),
                    }));
                    let enabled = TickKey::Shuttle.enabled(d) && d.may.select_sub;
                    let key = |d: &LobbyData| {
                        d.selected_shuttle
                            .and_then(|i| d.subs.get(i))
                            .map(|s| format!("{}\n{}", s.key.name, s.key.hash))
                    };
                    let wanted = key(d);
                    let at = entries
                        .iter()
                        .position(|e| Some(&e.identifier) == wanted.as_ref());
                    let changed = drop.entries != entries || old.and_then(key) != wanted;
                    drop.set(ui, entries, at.filter(|_| changed));
                    ui.set_tree_enabled(drop.drop, enabled);
                    continue;
                }
            };
            let at = entries
                .iter()
                .position(|e| e.identifier.eq_ignore_ascii_case(wanted))
                .or(Some(0));
            let changed = drop.entries != entries || before != Some(wanted);
            drop.set(ui, entries, at.filter(|_| changed));
            ui.set_tree_enabled(drop.row, enabled && d.may.manage_settings);
        }

        // Traitor danger.
        let traitors = d.may.manage_settings && now.traitor_probability > 0.0;
        ui.set_enabled(self.danger_label, traitors);
        for b in self.danger_buttons {
            ui.set_enabled(b, traitors);
        }
        let colors = ["Green", "Orange", "Red"].map(|c| named(ui, c));
        for (i, mark) in self.marks.iter().enumerate() {
            let lit = i < usize::from(now.traitor_danger) && now.traitor_probability > 0.0;
            // Mission difficulties run from 1 to 4.
            let color = if lit {
                gradient(i as f32 / 3.0, &colors)
            } else {
                Color::rgba(128, 128, 128, 255).mul_alpha(0.5)
            };
            ui.set_color(*mark, color);
            ui.set_enabled(*mark, true);
        }
        if old.is_none_or(|o| {
            (&o.perks, &o.settings, o.me.team, o.is_pvp())
                != (&d.perks, &d.settings, d.me.team, d.is_pvp())
        }) {
            self.perks.sync(ui, t, content, d);
        }
        let pvp = d.is_pvp();
        for (key, s) in &self.sliders {
            if matches!(key, SliderKey::WinScore | SliderKey::StunResist) {
                ui.set_visible(s.root, pvp);
            }
        }
        for (key, id) in &self.ticks {
            if matches!(
                key,
                TickKey::TrackOpponent | TickKey::SpawnMonsters | TickKey::SpawnWrecks
            ) {
                ui.set_visible(*id, pvp);
            }
        }
    }

    pub fn event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        event: &UiEvent,
        d: &LobbyData,
        out: &mut Vec<LobbyAction>,
    ) {
        let mut set = |s: LobbySetting| out.push(LobbyAction::Setting(s));
        for (key, s) in &mut self.sliders {
            if s.moved(event) {
                Self::show_value(ui, t, content, *key, s);
                return;
            }
        }
        for (key, c) in &mut self.carousels {
            let campaign = d.is_campaign();
            let respawn = *key == CarouselKey::Respawn;
            let allowed =
                |i: usize| !respawn || campaign || RespawnMode::ALL[i] != RespawnMode::Permadeath;
            if c.event(ui, event, &allowed) {
                set(key.setting(c.index()));
                return;
            }
        }
        if let UiEvent::Clicked(id) = *event
            && let Some(page) = self.pages.iter().position(|p| *p == id)
        {
            for (k, tab) in self.pages.into_iter().enumerate() {
                ui.set_selected(tab, k == page);
            }
            ui.set_visible(self.lists[1], page == 0);
            ui.set_ignore_layout(self.lists[1], page != 0);
            self.perks.show(ui, page == 1);
            ui.relayout_group(self.general);
            ui.recompute();
            return;
        }
        self.perks.event(ui, content, event, d, out);
        let mut set = |s: LobbySetting| out.push(LobbyAction::Setting(s));
        match *event {
            UiEvent::Toggled(id, on) => {
                if let Some((key, _)) = self.ticks.iter().find(|x| x.1 == id) {
                    set(key.setting(on));
                }
            }
            UiEvent::Clicked(id) if id == self.danger_buttons[0] => {
                set(LobbySetting::TraitorDangerStep(-1));
            }
            UiEvent::Clicked(id) if id == self.danger_buttons[1] => {
                set(LobbySetting::TraitorDangerStep(1));
            }
            UiEvent::Submitted(id) if id == self.seed => ui.release_focus(),
            UiEvent::FocusLost(id) if id == self.seed => {
                let seed = ui.text_box_text(id);
                if seed != d.settings.level_seed {
                    set(LobbySetting::LevelSeed(seed));
                }
            }
            UiEvent::Chosen(id, index) => {
                let Some(drop) = self.drops.iter().find(|x| x.drop == id) else {
                    return;
                };
                let Some(entry) = drop.entries.get(index) else {
                    return;
                };
                let id = entry.identifier.clone();
                match drop.key {
                    DropKey::Outpost => set(LobbySetting::Outpost(id)),
                    DropKey::Biome => set(LobbySetting::Biome(id)),
                    DropKey::Shuttle => {
                        let sub = d.subs.iter().filter(|s| s.shuttle).nth(index);
                        out.extend(sub.map(|s| LobbyAction::SelectShuttle(s.key.clone())));
                    }
                }
            }
            _ => {}
        }
    }

    pub fn update(&mut self, ui: &mut Ui, out: &mut Vec<LobbyAction>) {
        self.fit(ui);
        for (key, s) in &mut self.sliders {
            if s.released(ui) {
                out.push(LobbyAction::Setting(key.setting(s.value(ui))));
            }
        }
    }

    /// Parts of the lists (tests).
    #[cfg(test)]
    pub fn slider(&self, key: SliderKey) -> &Slider {
        let found = self.sliders.iter().find(|x| x.0 == key);
        &found.expect("every slider is built").1
    }

    #[cfg(test)]
    pub fn tick(&self, key: TickKey) -> NodeId {
        let found = self.ticks.iter().find(|x| x.0 == key);
        found.expect("every tick box is built").1
    }

    #[cfg(test)]
    pub fn carousel(&self, key: CarouselKey) -> &Carousel {
        let found = self.carousels.iter().find(|x| x.0 == key);
        &found.expect("every carousel is built").1
    }

    #[cfg(test)]
    pub fn drop(&self, key: DropKey) -> NodeId {
        let found = self.drops.iter().find(|x| x.key == key);
        found.expect("every dropdown is built").drop
    }

    #[cfg(test)]
    pub fn seed(&self) -> NodeId {
        self.seed
    }

    #[cfg(test)]
    pub fn perks(&self) -> (&PerksPage, NodeId) {
        (&self.perks, self.pages[1])
    }

    #[cfg(test)]
    pub fn danger(&self) -> ([NodeId; 2], &[NodeId]) {
        (self.danger_buttons, &self.marks)
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view (phase 3): a loaded submarine drawn with lighting and
//! water, looked at with the free camera.

pub mod audio;
pub mod background_creatures;
pub mod ballast_flora;
pub mod biome;
pub mod blueprint;
pub mod body_particles;
pub mod camera;
pub mod camera_link;
pub mod campaign;
pub mod campaign_map;
pub mod casters;
pub mod characters;
pub mod cheating;
pub mod cinematics;
pub mod console;
mod corner;
#[cfg(test)]
pub mod cpu_paint;
pub mod crew;
mod death;
pub mod debug_draw;
pub mod decals;
pub mod deform;
pub mod door_shake;
mod dotnet;
pub mod end_scene;
pub mod events;
pub mod glow;
#[cfg(test)]
mod held_glow_tests;
pub mod hints;
pub mod hitch_tour;
pub mod hud;
pub mod ice_fragments;
pub mod ice_impacts;
pub mod interaction;
pub mod inventory;
pub mod items;
pub mod labels;
pub mod level;
pub mod level_effects;
pub mod level_objects;
pub mod light_limit;
pub mod link_tool;
pub mod machine_particles;
pub mod machines;
pub mod misc_items;
mod mod_hud;
mod mod_windows;
pub mod music;
pub mod nests;
pub mod npcs;
#[cfg(test)]
mod outpost_tests;
pub mod pacing;
pub mod particles;
pub mod pause;
#[cfg(test)]
mod pets_tests;
pub mod placing;
pub mod plant_info;
#[cfg(test)]
mod prosthesis_tests;
pub mod ready;
mod repair_tools;
pub mod repair_visuals;
pub mod round_lines;
pub mod scene;
pub mod screen_effects;
pub mod screen_flash;
pub mod scripts;
pub mod services;
pub mod singularities;
pub mod status_hud;
pub mod store;
pub mod sub_frames;
pub mod sub_preview;
pub mod tab_campaign;
pub mod tab_menu;
#[cfg(test)]
mod talents_tests;
pub mod tiling;
pub mod turret_lines;
pub mod turrets;
pub mod viewer;
pub mod vision;
pub mod voices;
mod votes;
pub mod wall_effects;
pub mod weapons;

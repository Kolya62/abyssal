// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Content packages: discovery, manifests, loading of the files they list,
//! package hashes, the enabled set and the mod list logic of the mod menu
//! (applying, markers, presets).
//!
//! The behaviour follows `docs/specs/content-packages.md`,
//! `docs/specs/content-hash.md` and `docs/specs/workshop-menu.md`.

pub mod afflictions;
mod apply;
mod assess;
pub mod background_creatures;
pub mod campaign_map;
pub mod characters;
pub mod container_tags;
pub mod conversations;
pub mod crew;
pub mod damage_modifier;
mod discovery;
mod enabled;
pub mod events;
pub mod factions;
pub mod hash;
pub mod hints;
pub mod home_harbor;
pub mod jobs;
pub mod level_objects;
pub mod level_subs;
pub mod levels;
mod libraries;
mod load;
mod markers;
pub mod missions;
pub mod mod_list;
mod order;
pub mod orders;
pub mod outposts;
mod package;
mod path;
pub mod perks;
mod plugins;
pub mod prefab_files;
pub mod prefabs;
pub mod presets;
pub mod round_sound;
pub mod slideshows;
pub mod sounds;
pub mod status_effects;
pub mod talents;

pub use apply::{
    AppliedList, EnablingAttempt, RefusedPackage, apply_mod_list, dependency_display_name,
};
pub use assess::{Assessment, KNOWN_CONTENT_TYPES, assess, fatal_load_errors, is_known_type};
pub use discovery::{Discovery, DiscoveryProblem, LOCAL_MODS, discover};
pub use enabled::{EnabledSet, PLAYER_CONFIG, PackageRef, StoredList};
pub use hash::Md5Hash;
pub use libraries::libraries;
pub use load::{
    FileLoadResult, LoadedFile, PackageLoadReport, load_package_files,
    load_package_files_with_progress, package_hash_of,
};
pub use markers::{
    CodeNote, Marker, MarkerColor, MarkerLine, ModCode, RUST_MANIFEST, code_allowed, code_key,
    has_code, markers,
};
pub use order::{OrderCycle, auto_order};
pub use package::{
    ContentFileEntry, ContentPackage, DEFAULT_MOD_VERSION, Dependency, DependencyOrder, FileGroup,
    ManifestError, PackageOrigin, parse_workshop_id,
};
pub use path::{ContentPath, PathError, expand_folders, satisfies};
pub use plugins::{PluginFiles, plugin_files};

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Content packages: discovery, manifests, loading of the files they list and
//! package hashes.
//!
//! The behaviour follows `docs/specs/content-packages.md` and
//! `docs/specs/content-hash.md`.

mod assess;
pub mod crew;
mod discovery;
mod enabled;
pub mod hash;
mod load;
mod order;
mod package;
mod path;

pub use assess::{Assessment, KNOWN_CONTENT_TYPES, assess, is_known_type};
pub use discovery::{Discovery, DiscoveryProblem, discover};
pub use enabled::{EnabledSet, PLAYER_CONFIG};
pub use hash::Md5Hash;
pub use load::{FileLoadResult, LoadedFile, PackageLoadReport, load_package_files};
pub use order::{OrderCycle, auto_order};
pub use package::{
    ContentFileEntry, ContentPackage, DEFAULT_MOD_VERSION, Dependency, DependencyOrder, FileGroup,
    ManifestError, PackageOrigin, parse_workshop_id,
};
pub use path::{ContentPath, PathError};

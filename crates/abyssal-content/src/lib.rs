//! Content packages: discovery, manifests, loading of the files they list and
//! package hashes.
//!
//! The behaviour follows `docs/specs/content-packages.md` and
//! `docs/specs/content-hash.md`.

mod discovery;
pub mod hash;
mod load;
mod package;
mod path;

pub use discovery::{Discovery, DiscoveryProblem, discover};
pub use hash::Md5Hash;
pub use load::{FileLoadResult, LoadedFile, PackageLoadReport, load_package_files};
pub use package::{
    ContentFileEntry, ContentPackage, DEFAULT_MOD_VERSION, Dependency, DependencyOrder, FileGroup,
    ManifestError, PackageOrigin, parse_workshop_id,
};
pub use path::{ContentPath, PathError};

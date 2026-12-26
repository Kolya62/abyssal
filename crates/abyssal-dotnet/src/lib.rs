// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Runs .NET inside this program, for C# mods (ADR 0019, ADR 0037).
//!
//! Both sides ask each other with one block of bytes and get one back. What is in them is the business
//! of `abyssal-modding` and of `compat/`. A runtime cannot be ended: there is one for the whole life of the
//! program, and it is used by the thread that has started it.

mod find;
mod host;

use std::path::PathBuf;

pub use find::{Found, core_library, find};
pub use host::{Runtime, with_answers};

/// Why .NET cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum DotnetError {
    /// The library of the runtime cannot be loaded.
    #[error("{0}: {1}")]
    Library(PathBuf, libloading::Error),
    /// The runtime has not started; its number for the reason.
    #[error("the .NET runtime does not start ({0:#010x})")]
    Start(u32),
    /// Our own assemblies are missing or broken.
    #[error("`{0}` is not in Abyssal's assemblies ({1:#010x})")]
    Bridge(&'static str, u32),
    /// A folder cannot be read.
    #[error("{0}: {1}")]
    Folder(PathBuf, std::io::Error),
    /// A path that cannot be passed on.
    #[error("the path {0} cannot be passed to .NET")]
    Path(PathBuf),
}

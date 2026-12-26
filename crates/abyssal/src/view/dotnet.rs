// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The .NET runtime for C# mods (ADR 0019, ADR 0037). It starts when a round has such mods for the
//! first time, and stays.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use abyssal_dotnet::{Runtime, with_answers};
use abyssal_modding::csharp::{Answers, Dotnet};

/// Names the folder with the assemblies of `compat/`, for development.
const COMPAT_ENV: &str = "ABYSSAL_COMPAT_DIR";

struct Net(Runtime);

impl Dotnet for Net {
    fn request(&self, bytes: &[u8], answers: Answers) -> Vec<u8> {
        with_answers(answers, || self.0.request(bytes))
    }
}

/// The runtime of this program. It is global because .NET is: it cannot be started twice in one program, and
/// a hosted server and the player's own game share it.
static RUNTIME: OnceLock<Option<Arc<Net>>> = OnceLock::new();

/// The folder with our assemblies: beside the program, or where the environment says.
fn compat() -> Option<PathBuf> {
    let named = std::env::var_os(COMPAT_ENV).map(PathBuf::from);
    let beside = || Some(std::env::current_exe().ok()?.parent()?.join("compat"));
    named.or_else(beside).filter(|d| d.is_dir())
}

fn begin(install: &Path) -> Option<Arc<Net>> {
    let Some(ours) = compat() else {
        tracing::warn!("Abyssal's assemblies for C# mods are missing: C# mods do not run");
        return None;
    };
    let beside = std::env::current_exe().ok();
    let beside = beside.as_deref().and_then(Path::parent);
    let Some(found) = abyssal_dotnet::find(install, beside) else {
        tracing::warn!("there is no .NET 8 runtime for this system: C# mods do not run");
        return None;
    };
    match Runtime::start(&found, &ours) {
        Ok(runtime) => {
            tracing::info!(".NET for C# mods: {}", found.folder.display());
            Some(Arc::new(Net(runtime)))
        }
        Err(e) => {
            tracing::error!("C# mods do not run: {e}");
            None
        }
    }
}

/// The runtime; `None` when there is none, which is said once.
pub fn runtime(install: &Path) -> Option<Arc<dyn Dotnet>> {
    let runtime = RUNTIME.get_or_init(|| begin(install)).clone()?;
    Some(runtime)
}

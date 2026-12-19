//! Tests against the user's real game install. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-content -- --ignored`.

use abyssal_platform::{CaseInsensitiveResolver, GameInstall, OriginalUserData};

fn install() -> GameInstall {
    GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install")
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_vanilla_and_dlc_file_loads_without_errors() {
    let install = install();
    let discovery = abyssal_content::discover(&install, OriginalUserData::locate().as_ref());
    assert!(
        discovery.problems.is_empty(),
        "unreadable packages: {:?}",
        discovery.problems
    );
    assert_eq!(
        discovery.core_packages().count(),
        1,
        "exactly one core package"
    );

    let shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
        .cloned()
        .collect();
    for pkg in &shipped {
        assert!(
            pkg.fatal_errors.is_empty(),
            "{}: {:?}",
            pkg.name,
            pkg.fatal_errors
        );
    }
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &CaseInsensitiveResolver::new(),
    );
    let errors: Vec<String> = reports
        .iter()
        .flat_map(|r| &r.files)
        .filter_map(|(entry, result)| match result {
            Err(e) => Some(format!("{}: {e}", entry.path.raw())),
            Ok(file) => file
                .xml_error
                .as_ref()
                .map(|e| format!("{}: {e}", entry.path.raw())),
        })
        .collect();
    assert!(errors.is_empty(), "load errors: {errors:#?}");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_targets_the_supported_version() {
    let install = install();
    let discovery = abyssal_content::discover(&install, None);
    let vanilla = discovery.core_packages().next().expect("vanilla package");
    assert!(vanilla.game_version.is_some_and(|v| v.is_supported()));
}

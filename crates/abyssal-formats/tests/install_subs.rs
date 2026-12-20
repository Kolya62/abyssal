// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reads the vanilla submarine headers of the install
//! (`docs/specs/campaign-setup.md` §2.1 table).

use abyssal_formats::sub_info::{SubClass, SubInfo};

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn vanilla_sub_headers() {
    let Some(dir) = std::env::var_os("ABYSSAL_GAME_DIR") else {
        return;
    };
    let folder = std::path::Path::new(&dir).join("Content/Submarines");
    let read = |name: &str| SubInfo::read(&folder.join(format!("{name}.sub"))).expect(name);
    let barsuk = read("Barsuk");
    assert_eq!(
        (barsuk.price, barsuk.tier, barsuk.class),
        (3999, 1, SubClass::Attack)
    );
    assert!(barsuk.campaign_compatible());
    assert!(
        barsuk
            .preview_png
            .as_ref()
            .is_some_and(|p| p.starts_with(b"\x89PNG"))
    );
    let azimuth = read("Azimuth");
    assert_eq!(
        (azimuth.price, azimuth.tier, azimuth.class),
        (12000, 2, SubClass::Scout)
    );
    assert_eq!(azimuth.required_packages, ["Vanilla"]);
    assert!(azimuth.crew_size[1] > 0 && azimuth.experience.is_some());
    let hemulen = read("Hemulen");
    assert!(hemulen.shuttle && !hemulen.campaign_listable());
    let drone = read("RemoraDrone");
    assert!(drone.shuttle && drone.hide_in_menus);
}

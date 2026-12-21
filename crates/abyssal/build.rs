// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Build script: on Windows targets, embeds Abyssal's icon
//! (`assets/icon/abyssal.ico`) into the executable so Explorer and the taskbar
//! show it. Other targets need nothing here (window icons are set at run time).

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/abyssal.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("../../assets/icon/abyssal.ico");
    if let Err(e) = resource.compile() {
        // A missing resource compiler only loses the file icon; the build
        // goes on.
        println!("cargo:warning=executable icon not embedded: {e}");
    }
}

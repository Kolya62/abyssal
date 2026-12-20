// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reads the saves in a real save folder (read-only). Run with
//! `ABYSSAL_SAVE_DIR=<folder> cargo test -p abyssal-formats -- --ignored`.

use abyssal_formats::save::{SaveRecord, find_backups, format_save_time, list_saves};

#[test]
#[ignore = "needs ABYSSAL_SAVE_DIR"]
fn real_saves_have_headers() {
    let Some(dir) = std::env::var_os("ABYSSAL_SAVE_DIR") else {
        eprintln!("ABYSSAL_SAVE_DIR not set; skipped");
        return;
    };
    let saves = list_saves(&[dir.into()]);
    assert!(!saves.is_empty(), "no saves found");
    for path in saves {
        let record = SaveRecord::read(&path).expect("save has a session root");
        assert!(record.compatible, "{}: no version", record.name);
        assert!(record.time.is_some());
        assert!(!record.packages.is_empty());
        println!(
            "{} | {} | {} | {:?} | backups {:?}",
            record.name,
            record.submarine,
            format_save_time(record.time.unwrap_or(0), 0),
            record.packages,
            find_backups(&path)
                .iter()
                .map(|b| b.index)
                .collect::<Vec<_>>()
        );
    }
}

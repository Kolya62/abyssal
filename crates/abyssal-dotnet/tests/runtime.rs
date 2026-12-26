// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A real runtime with our bridge. Needs .NET 8 (`DOTNET_ROOT`, or that of the system) and the built assemblies in
//! `ABYSSAL_COMPAT_DIR`.
//!
//! Rules: `docs/adr/0037-how-csharp-mods-run.md`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::time::Instant;

use abyssal_dotnet::{Runtime, find, with_answers};

/// A text the way the bridge writes it.
fn text(of: &str) -> Vec<u8> {
    let mut bytes = vec![4];
    bytes.extend((of.len() as i32).to_le_bytes());
    bytes.extend(of.as_bytes());
    bytes
}

fn list(of: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![7];
    bytes.extend((of.len() as i32).to_le_bytes());
    bytes.extend(of.concat());
    bytes
}

const NOTHING: u8 = 0;
const FALSE: u8 = 1;
const TRUE: u8 = 2;

// All in one test: a program has one runtime, for one thread.
#[test]
#[ignore = "needs .NET 8 and ABYSSAL_COMPAT_DIR"]
fn there_and_back() {
    let ours = PathBuf::from(std::env::var_os("ABYSSAL_COMPAT_DIR").expect("ABYSSAL_COMPAT_DIR"));
    let found = find(Path::new("/nowhere"), None).expect("a .NET 8 runtime");
    let started = Instant::now();
    let runtime = Runtime::start(&found, &ours).unwrap();
    eprintln!(
        "{} started in {:?}",
        found.folder.display(),
        started.elapsed()
    );

    // Nobody has said how to answer: nothing, but it went well.
    let request = [text("unknown"), list(&[])].concat();
    let well = |value: Vec<u8>| list(&[vec![TRUE], value]);
    assert_eq!(runtime.request(&request), well(vec![NOTHING]));

    // Rust asks C#, which asks Rust, whose answer comes back.
    let values = list(&[
        text("Привет"),
        vec![TRUE],
        vec![3, 0, 0, 0, 0, 0, 0, 248, 63],
    ]);
    let request = [text("bridge.echo"), values.clone()].concat();
    let sent = request.clone();
    let answer = with_answers(
        Box::new(move |asked| {
            assert_eq!(asked, sent);
            asked[text("bridge.echo").len()..].to_vec()
        }),
        || runtime.request(&request),
    );
    assert_eq!(answer, well(values));

    // What goes wrong on either side is an answer like any other.
    let failed = |answer: &[u8]| answer[5] == FALSE;
    let broken = runtime.request(&[9, 9]);
    assert!(failed(&broken), "{}", String::from_utf8_lossy(&broken));
    let quiet = |_: &std::panic::PanicHookInfo<'_>| {};
    std::panic::set_hook(Box::new(quiet));
    let answer = with_answers(Box::new(|_| panic!("on purpose")), || {
        runtime.request(&[text("bridge.echo"), list(&[])].concat())
    });
    let _ = std::panic::take_hook();
    assert!(failed(&answer));

    let request = [text("bridge.echo"), list(&[vec![TRUE]])].concat();
    let started = Instant::now();
    let rounds = 20_000;
    with_answers(Box::new(|_| vec![TRUE]), || {
        for _ in 0..rounds {
            assert_eq!(runtime.request(&request), well(vec![TRUE]));
        }
    });
    eprintln!(
        "a question and its counter-question: {:?}",
        started.elapsed() / rounds
    );
}

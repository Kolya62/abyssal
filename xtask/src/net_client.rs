// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask net-client`: connect to a real Barotrauma server with abyssal-net's `ClientPeer`
//! over a real UDP socket, for the first live interop / byte-parity test (ADR 0032,
//! `docs/specs/net-connection.md`). Point `--server` at the recording relay
//! (`cargo xtask net-relay`) in front of an original server hosted with authentication off.
//!
//! It drives the `AuthInfoAndVersion → ContentPackageOrder → Success` handshake (no auth ticket),
//! then logs the lobby messages the server sends, and exits after `--seconds`. The raw wire bytes
//! are captured by the relay; this driver's event log shows how far the handshake got.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use abyssal_net::client_peer::{ClientConfig, ClientEvent, ClientPeer};
use abyssal_net::transport::UdpTransport;
use anyhow::{Context, Result, bail};

/// `cargo xtask net-client --server <addr> [--name N] [--version V] [--language L]
/// [--local <bind>] [--seconds S]`.
pub fn run(args: &[&str]) -> Result<()> {
    let mut server: Option<SocketAddr> = None;
    let mut local: SocketAddr = "127.0.0.1:0".parse().expect("valid bind addr");
    let mut cfg = ClientConfig::default();
    let mut seconds = 30u64;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i];
        let value = args.get(i + 1).copied();
        let need = || value.with_context(|| format!("{flag} needs a value"));
        match flag {
            "--server" => server = Some(need()?.parse().context("--server must be host:port")?),
            "--local" => local = need()?.parse().context("--local must be host:port")?,
            "--name" => cfg.name = need()?.to_owned(),
            "--version" => cfg.game_version = need()?.to_owned(),
            "--language" => cfg.language = need()?.to_owned(),
            "--seconds" => seconds = need()?.parse().context("--seconds must be a number")?,
            other => bail!("unknown argument {other}"),
        }
        i += 2;
    }
    let server = server.context("--server is required (e.g. 127.0.0.1:27016, the relay)")?;

    let socket = UdpTransport::bind(local).with_context(|| format!("binding {local}"))?;
    report(&format!(
        "net-client: connecting to {server} as \"{}\" (version {}, language {}), authentication off, for {seconds}s",
        cfg.name, cfg.game_version, cfg.language
    ));

    let mut client = ClientPeer::new(socket, server, cfg);
    client.start();

    // Monotonic seconds, offset so `now` is never exactly 0 (the reliable sender treats 0 as
    // "unsent"; see HANDOFF).
    let start = Instant::now();
    let base = 1.0f64;
    let mut connected = false;
    let mut messages = 0u64;
    let mut disconnected = false;

    while start.elapsed() < Duration::from_secs(seconds) {
        let now = base + start.elapsed().as_secs_f64();
        client.update(now);
        while let Some(ev) = client.poll_event() {
            match ev {
                ClientEvent::InitializationComplete => {
                    connected = true;
                    let rtt = client
                        .average_rtt()
                        .map(|r| format!("{:.0} ms", r * 1000.0))
                        .unwrap_or_else(|| "?".to_owned());
                    report(&format!("handshake complete — connected (rtt {rtt})"));
                    let packages = client.server_content_packages();
                    report(&format!(
                        "server reported {} content package(s){}",
                        packages.len(),
                        packages
                            .iter()
                            .take(6)
                            .map(|p| format!("\n    - {} {}", p.name, p.version))
                            .collect::<String>()
                    ));
                }
                ClientEvent::MessageReceived { payload } => {
                    messages += 1;
                    report(&format!(
                        "server message #{messages}: {} bytes, first: {}",
                        payload.len(),
                        hex_head(&payload, 16)
                    ));
                }
                ClientEvent::PasswordRequired { retries } => {
                    report(&format!(
                        "server requires a password ({retries} retries used) — none configured; host with no password. Stopping."
                    ));
                    disconnected = true;
                }
                ClientEvent::Disconnected(d) => {
                    report(&format!(
                        "disconnected: {} {}",
                        d.reason.name(),
                        d.additional_information
                    ));
                    disconnected = true;
                }
            }
        }
        if disconnected {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    report(&format!(
        "net-client: done — {}connected, {messages} server message(s) received",
        if connected { "" } else { "NOT " }
    ));
    if !connected {
        report(
            "hint: ensure an original server is hosted on the relay's --forward port with authentication off and no password.",
        );
    }
    Ok(())
}

fn hex_head(bytes: &[u8], n: usize) -> String {
    let mut s = String::new();
    for b in bytes.iter().take(n) {
        s.push_str(&format!("{b:02x}"));
    }
    if bytes.len() > n {
        s.push('…');
    }
    s
}

#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn report(message: &str) {
    eprintln!("{message}");
}

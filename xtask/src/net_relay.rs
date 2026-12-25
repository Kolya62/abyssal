// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask net-relay`: a userspace UDP relay that records the original game's multiplayer
//! traffic for byte-parity work (ADR 0032, `docs/specs/net-ingame-framing.md` test plan).
//!
//! It forwards datagrams between one client and one server and logs every datagram (direction,
//! time, bytes) to a text file. No packet sniffer and no root are needed: the client connects to
//! the relay's `--listen` address instead of the server, and the relay forwards to `--forward`.
//! Decode the log with `cargo xtask net-decode`.
//!
//! Lidgren keys a connection by the remote endpoint, which for both peers is the relay, so a
//! transparent forward does not disturb the handshake (direct-IP, authentication-off path).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

/// How the relay is set up.
pub struct RelayConfig {
    /// Address the client connects to (the relay listens here).
    pub listen: SocketAddr,
    /// Address of the real server the relay forwards to.
    pub forward: SocketAddr,
    /// Where to write the capture log.
    pub log_path: std::path::PathBuf,
    /// Stop after this long with no traffic (after the first datagram). `None` = never.
    pub idle: Option<Duration>,
    /// Stop after this long in total. `None` = never.
    pub max: Option<Duration>,
}

/// What a relay run moved.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RelayStats {
    /// Datagrams client → server.
    pub c2s_count: u64,
    /// Bytes client → server.
    pub c2s_bytes: u64,
    /// Datagrams server → client.
    pub s2c_count: u64,
    /// Bytes server → client.
    pub s2c_bytes: u64,
}

/// Direction of a datagram, as written in the log.
const DIR_C2S: &str = "C2S";
const DIR_S2C: &str = "S2C";

/// Runs the relay until `stop` is set or an idle/total timeout elapses. Returns what it moved.
///
/// Single-threaded and non-blocking: it drains both sockets each pass and sleeps briefly when
/// idle, so no lock or background thread is involved (the capture rate is low — a human-driven
/// session).
pub fn run_relay(cfg: &RelayConfig, stop: Arc<AtomicBool>) -> Result<RelayStats> {
    let client_sock = UdpSocket::bind(cfg.listen)
        .with_context(|| format!("binding the relay listen socket {}", cfg.listen))?;
    // Bind the server-facing socket in the same address family as the forward address.
    let bind_any: SocketAddr = if cfg.forward.is_ipv6() {
        "[::]:0".parse().expect("valid any-v6 address")
    } else {
        "0.0.0.0:0".parse().expect("valid any-v4 address")
    };
    let server_sock =
        UdpSocket::bind(bind_any).context("binding the relay server-facing socket")?;
    server_sock
        .connect(cfg.forward)
        .with_context(|| format!("connecting the relay to the server {}", cfg.forward))?;
    client_sock.set_nonblocking(true)?;
    server_sock.set_nonblocking(true)?;

    let file = File::create(&cfg.log_path)
        .with_context(|| format!("creating the capture log {}", cfg.log_path.display()))?;
    let mut log = BufWriter::new(file);
    let started_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    writeln!(
        log,
        "# abyssal parity capture\n# listen={}\n# forward={}\n# started_unix={started_unix}\n# format: <DIR> <t_ms> <hex>",
        cfg.listen, cfg.forward
    )?;

    let mut stats = RelayStats::default();
    let mut client_addr: Option<SocketAddr> = None;
    let start = Instant::now();
    let mut last_activity = Instant::now();
    let mut buf = [0u8; 65536];

    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let mut moved = false;

        // Client -> server.
        loop {
            match client_sock.recv_from(&mut buf) {
                Ok((n, src)) => {
                    client_addr = Some(src);
                    log_datagram(&mut log, DIR_C2S, start, &buf[..n])?;
                    server_sock.send(&buf[..n]).ok();
                    stats.c2s_count += 1;
                    stats.c2s_bytes += n as u64;
                    moved = true;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e).context("reading from the client socket"),
            }
        }

        // Server -> client.
        loop {
            match server_sock.recv(&mut buf) {
                Ok(n) => {
                    log_datagram(&mut log, DIR_S2C, start, &buf[..n])?;
                    if let Some(addr) = client_addr {
                        client_sock.send_to(&buf[..n], addr).ok();
                    }
                    stats.s2c_count += 1;
                    stats.s2c_bytes += n as u64;
                    moved = true;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e).context("reading from the server socket"),
            }
        }

        let now = Instant::now();
        if moved {
            last_activity = now;
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
        if let Some(max) = cfg.max
            && now.duration_since(start) >= max
        {
            break;
        }
        if let Some(idle) = cfg.idle
            && (stats.c2s_count + stats.s2c_count) > 0
            && now.duration_since(last_activity) >= idle
        {
            break;
        }
    }

    log.flush()?;
    Ok(stats)
}

fn log_datagram(log: &mut impl Write, dir: &str, start: Instant, bytes: &[u8]) -> Result<()> {
    let t_ms = start.elapsed().as_millis();
    let mut hex = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        hex.push(nibble(b >> 4));
        hex.push(nibble(b & 0x0f));
    }
    writeln!(log, "{dir} {t_ms} {hex}")?;
    // Flush each datagram so the capture survives an abrupt stop (kill), not just a clean exit.
    log.flush()?;
    Ok(())
}

fn nibble(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        _ => (b'a' + (n - 10)) as char,
    }
}

/// `cargo xtask net-relay --listen <addr> --forward <addr> --log <file> [--idle <s>] [--max <s>]`.
pub fn run(args: &[&str]) -> Result<()> {
    let mut listen: Option<SocketAddr> = None;
    let mut forward: Option<SocketAddr> = None;
    let mut log_path: Option<std::path::PathBuf> = None;
    let mut idle = Some(Duration::from_secs(30));
    let mut max = Some(Duration::from_secs(300));

    let mut i = 0;
    while i < args.len() {
        let flag = args[i];
        let value = args.get(i + 1).copied();
        let need = || value.with_context(|| format!("{flag} needs a value"));
        match flag {
            "--listen" => listen = Some(need()?.parse().context("--listen must be host:port")?),
            "--forward" => forward = Some(need()?.parse().context("--forward must be host:port")?),
            "--log" => log_path = Some(need()?.into()),
            "--idle" => idle = parse_secs(need()?)?,
            "--max" => max = parse_secs(need()?)?,
            other => bail!("unknown argument {other}"),
        }
        i += 2;
    }

    let cfg = RelayConfig {
        listen: listen.context("--listen is required (e.g. 127.0.0.1:27016)")?,
        forward: forward.context("--forward is required (e.g. 127.0.0.1:27015)")?,
        log_path: log_path.context("--log is required (the capture file)")?,
        idle,
        max,
    };
    report(&format!(
        "net-relay: client -> {} -> server {} ; log {} ; idle {:?} max {:?}",
        cfg.listen,
        cfg.forward,
        cfg.log_path.display(),
        cfg.idle,
        cfg.max
    ));

    let stats = run_relay(&cfg, Arc::new(AtomicBool::new(false)))?;
    report(&format!(
        "net-relay: done. client->server {} datagrams / {} bytes; server->client {} datagrams / {} bytes",
        stats.c2s_count, stats.c2s_bytes, stats.s2c_count, stats.s2c_bytes
    ));
    Ok(())
}

#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn report(message: &str) {
    eprintln!("{message}");
}

/// Parses a seconds value; `0` means "no limit" (`None`).
fn parse_secs(s: &str) -> Result<Option<Duration>> {
    let secs: u64 = s
        .parse()
        .context("a timeout must be a whole number of seconds")?;
    Ok(if secs == 0 {
        None
    } else {
        Some(Duration::from_secs(secs))
    })
}

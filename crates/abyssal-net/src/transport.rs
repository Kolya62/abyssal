// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The datagram socket the Lidgren transport sends and receives UDP packets through.
//!
//! The transport (channels, acks, handshake) is written against the [`Datagram`] trait, not a
//! concrete socket, so it can be driven by an in-memory [`Loopback`] network in tests and by a
//! real [`UdpTransport`] in the game. This keeps the whole state machine unit-testable without
//! opening real sockets. Rules: `docs/specs/net-lidgren.md`.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};

/// A connectionless datagram socket: send and receive whole UDP packets, addressed by
/// [`SocketAddr`]. Receives are non-blocking — [`Datagram::recv_from`] returns `Ok(None)` when no
/// packet is waiting.
pub trait Datagram {
    /// Sends `buf` as one datagram to `addr`. Returns the number of bytes accepted.
    fn send_to(&self, buf: &[u8], addr: SocketAddr) -> io::Result<usize>;

    /// Receives one waiting datagram into `buf`, or `Ok(None)` if none is ready. Returns the
    /// number of bytes written and the sender's address.
    fn recv_from(&self, buf: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>>;

    /// This socket's local address.
    fn local_addr(&self) -> io::Result<SocketAddr>;
}

/// A real UDP socket, set to non-blocking.
#[derive(Debug)]
pub struct UdpTransport {
    socket: UdpSocket,
}

impl UdpTransport {
    /// Binds a non-blocking UDP socket to `addr`.
    pub fn bind(addr: SocketAddr) -> io::Result<Self> {
        let socket = UdpSocket::bind(addr)?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket })
    }
}

impl Datagram for UdpTransport {
    fn send_to(&self, buf: &[u8], addr: SocketAddr) -> io::Result<usize> {
        self.socket.send_to(buf, addr)
    }

    fn recv_from(&self, buf: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        match self.socket.recv_from(buf) {
            Ok((n, addr)) => Ok(Some((n, addr))),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }
}

/// An in-memory network that routes datagrams between [`LoopbackEndpoint`]s by address, with no
/// real sockets. Used to drive a client peer and a server peer in one process (tests, and
/// same-machine play). Delivery is immediate and lossless unless a test drops packets itself.
#[derive(Debug, Clone, Default)]
pub struct Loopback {
    inner: Arc<Mutex<LoopbackInner>>,
}

#[derive(Debug, Default)]
struct LoopbackInner {
    /// Per-address inbox of (sender, bytes).
    inboxes: HashMap<SocketAddr, VecDeque<(SocketAddr, Vec<u8>)>>,
}

impl Loopback {
    /// A new, empty loopback network.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an endpoint bound to `addr` on this network.
    #[must_use]
    pub fn endpoint(&self, addr: SocketAddr) -> LoopbackEndpoint {
        // Mutex, not a hot path: the loopback is a test / same-process switch, never per-frame
        // rendering or simulation work.
        self.inner
            .lock()
            .expect("loopback mutex poisoned")
            .inboxes
            .entry(addr)
            .or_default();
        LoopbackEndpoint {
            net: self.inner.clone(),
            addr,
        }
    }
}

/// One address's view of a [`Loopback`] network; implements [`Datagram`].
#[derive(Debug, Clone)]
pub struct LoopbackEndpoint {
    net: Arc<Mutex<LoopbackInner>>,
    addr: SocketAddr,
}

impl Datagram for LoopbackEndpoint {
    fn send_to(&self, buf: &[u8], addr: SocketAddr) -> io::Result<usize> {
        let mut net = self.net.lock().expect("loopback mutex poisoned");
        net.inboxes
            .entry(addr)
            .or_default()
            .push_back((self.addr, buf.to_vec()));
        Ok(buf.len())
    }

    fn recv_from(&self, buf: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        let mut net = self.net.lock().expect("loopback mutex poisoned");
        let Some((from, bytes)) = net
            .inboxes
            .get_mut(&self.addr)
            .and_then(VecDeque::pop_front)
        else {
            return Ok(None);
        };
        let n = bytes.len().min(buf.len());
        buf[..n].copy_from_slice(&bytes[..n]);
        Ok(Some((n, from)))
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.addr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], port))
    }

    #[test]
    fn loopback_delivers_to_the_right_inbox() {
        let net = Loopback::new();
        let a = net.endpoint(addr(1));
        let b = net.endpoint(addr(2));

        a.send_to(&[1, 2, 3], addr(2)).unwrap();
        let mut buf = [0u8; 16];
        // a's inbox is empty.
        assert!(a.recv_from(&mut buf).unwrap().is_none());
        // b received from a.
        let (n, from) = b.recv_from(&mut buf).unwrap().unwrap();
        assert_eq!(&buf[..n], &[1, 2, 3]);
        assert_eq!(from, addr(1));
        // nothing left.
        assert!(b.recv_from(&mut buf).unwrap().is_none());
    }

    #[test]
    fn real_udp_round_trips_non_blocking() {
        let server = UdpTransport::bind(addr(0)).unwrap();
        let client = UdpTransport::bind(addr(0)).unwrap();
        let server_addr = server.local_addr().unwrap();

        // Nothing to read yet.
        let mut buf = [0u8; 32];
        assert!(server.recv_from(&mut buf).unwrap().is_none());

        client.send_to(b"hello", server_addr).unwrap();
        // Give the OS a moment; loopback UDP is usually immediate but may need a retry.
        let mut got = None;
        for _ in 0..1000 {
            if let Some(v) = server.recv_from(&mut buf).unwrap() {
                got = Some(v);
                break;
            }
            std::thread::yield_now();
        }
        let (n, _from) = got.expect("datagram not received");
        assert_eq!(&buf[..n], b"hello");
    }
}

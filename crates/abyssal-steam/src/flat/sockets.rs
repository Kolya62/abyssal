// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Relay connections, and how far away a place on the relay network is.
//!
//! Rules: `docs/specs/net-steam.md` §3, §9.2. All connections share one group from which their
//! messages are read.

#![allow(unsafe_code)]

use std::ffi::{c_char, c_void};

use super::layout::{IDENTITY, c_text, identity, text};
use super::symbols::{Loaded, This, functions};
use super::user::Identity;
use crate::types::{LinkId, SteamId, TicketFor};
use crate::{SteamError, SteamResult};

/// The most messages that are read at once.
const BATCH: usize = 64;
/// The most batches read in one go, so that a flood cannot hold up the thread.
const BATCHES: usize = 50;
/// `k_nSteamNetworkingSend_Reliable`; 0 is unreliable.
const RELIABLE: i32 = 8;
/// The size of a place on the relay network.
const PLACE: usize = 512;

functions! {
    struct SocketFunctions {
        listen = "SteamAPI_ISteamNetworkingSockets_CreateListenSocketP2P":
            fn(This, i32, i32, *const c_void) -> u32;
        connect = "SteamAPI_ISteamNetworkingSockets_ConnectP2P":
            fn(This, *const Identity, i32, i32, *const c_void) -> u32;
        accept = "SteamAPI_ISteamNetworkingSockets_AcceptConnection": fn(This, u32) -> i32;
        close = "SteamAPI_ISteamNetworkingSockets_CloseConnection":
            fn(This, u32, i32, *const c_char, u8) -> u8;
        close_listener = "SteamAPI_ISteamNetworkingSockets_CloseListenSocket": fn(This, u32) -> u8;
        send = "SteamAPI_ISteamNetworkingSockets_SendMessageToConnection":
            fn(This, u32, *const u8, u32, i32, *mut i64) -> i32;
        create_group = "SteamAPI_ISteamNetworkingSockets_CreatePollGroup": fn(This) -> u32;
        join_group = "SteamAPI_ISteamNetworkingSockets_SetConnectionPollGroup":
            fn(This, u32, u32) -> u8;
        receive = "SteamAPI_ISteamNetworkingSockets_ReceiveMessagesOnPollGroup":
            fn(This, u32, *mut *mut Received, i32) -> i32;
        release = "SteamAPI_SteamNetworkingMessage_t_Release": fn(*mut Received);
    }
}

functions! {
    struct NetworkFunctions {
        start_relay = "SteamAPI_ISteamNetworkingUtils_InitRelayNetworkAccess": fn(This);
        place = "SteamAPI_ISteamNetworkingUtils_GetLocalPingLocation": fn(This, *mut Place) -> f32;
        ping_to = "SteamAPI_ISteamNetworkingUtils_EstimatePingTimeFromLocalHost":
            fn(This, *const Place) -> i32;
        write = "SteamAPI_ISteamNetworkingUtils_ConvertPingLocationToString":
            fn(This, *const Place, *mut c_char, i32);
        read = "SteamAPI_ISteamNetworkingUtils_ParsePingLocationString":
            fn(This, *const c_char, *mut Place) -> u8;
    }
}

/// The beginning of a message the library hands over; the rest is not looked at.
#[repr(C)]
#[derive(Debug)]
struct Received {
    data: *const u8,
    size: i32,
    link: u32,
}

/// A place on the relay network, which only the library can read.
#[repr(C, align(8))]
struct Place([u8; PLACE]);

#[derive(Debug)]
pub(super) struct Sockets {
    this: This,
    functions: SocketFunctions,
    group: u32,
    listener: Option<u32>,
    /// Without it connections work, but nobody knows how far away they are.
    network: SteamResult<(This, NetworkFunctions)>,
}

pub(super) fn missing(library: Loaded) -> Option<SteamError> {
    let sockets = SocketFunctions::find(library).err();
    sockets.or_else(|| NetworkFunctions::find(library).err())
}

fn network(library: Loaded) -> SteamResult<(This, NetworkFunctions)> {
    let functions = NetworkFunctions::find(library)?;
    let this = library.interface("SteamAPI_SteamNetworkingUtils_SteamAPI_v004")?;
    // SAFETY: the interface belongs to these functions and lives as long as the library runs.
    unsafe { (functions.start_relay)(this) };
    Ok((this, functions))
}

impl Sockets {
    pub fn open(library: Loaded) -> SteamResult<Self> {
        let functions = SocketFunctions::find(library)?;
        let this = library.interface("SteamAPI_SteamNetworkingSockets_SteamAPI_v012")?;
        // SAFETY: the interface belongs to these functions and lives as long as the library runs.
        let group = unsafe { (functions.create_group)(this) };
        Ok(Self {
            this,
            functions,
            group,
            listener: None,
            network: network(library),
        })
    }

    pub fn listen(&mut self) -> SteamResult<()> {
        if self.listener.is_some() {
            return Ok(());
        }
        // SAFETY: as in `open`; there are no options.
        let listener = unsafe { (self.functions.listen)(self.this, 0, 0, std::ptr::null()) };
        if listener == 0 {
            return Err(SteamError::Refused("to listen on the relay".to_owned()));
        }
        self.listener = Some(listener);
        Ok(())
    }

    pub fn stop_listening(&mut self) {
        if let Some(listener) = self.listener.take() {
            // SAFETY: as in `open`; the listener is ours and forgotten here.
            unsafe { (self.functions.close_listener)(self.this, listener) };
        }
    }

    pub fn connect(&self, player: SteamId) -> SteamResult<LinkId> {
        let identity: [u8; IDENTITY] = identity(TicketFor::Player(player));
        let identity = Identity(identity);
        // SAFETY: as in `open`; the library copies the identity, and there are no options.
        let link = unsafe {
            (self.functions.connect)(self.this, &raw const identity, 0, 0, std::ptr::null())
        };
        if link == 0 {
            return Err(SteamError::Refused("the connection".to_owned()));
        }
        self.join_group(link);
        Ok(LinkId(link))
    }

    fn join_group(&self, link: u32) {
        // SAFETY: as in `open`.
        unsafe { (self.functions.join_group)(self.this, link, self.group) };
    }

    pub fn accept(&self, link: LinkId) -> bool {
        // SAFETY: as in `open`; a connection that is gone is refused.
        let accepted = unsafe { (self.functions.accept)(self.this, link.0) } == 1;
        if accepted {
            self.join_group(link.0);
        }
        accepted
    }

    pub fn close(&self, link: LinkId) {
        // SAFETY: as in `open`; a connection that is gone is ignored. The last argument lets what
        // was sent reliably arrive first.
        unsafe { (self.functions.close)(self.this, link.0, 0, std::ptr::null(), 1) };
    }

    pub fn send(&self, link: LinkId, bytes: &[u8], reliable: bool) -> bool {
        let Ok(size) = u32::try_from(bytes.len()) else {
            return false;
        };
        let how = if reliable { RELIABLE } else { 0 };
        // SAFETY: as in `open`; the library copies the bytes, and the number of the message may be
        // left out.
        let sent = unsafe {
            (self.functions.send)(
                self.this,
                link.0,
                bytes.as_ptr(),
                size,
                how,
                std::ptr::null_mut(),
            )
        };
        sent == 1
    }

    pub fn receive(&self) -> Vec<(LinkId, Vec<u8>)> {
        let mut out = Vec::new();
        for _ in 0..BATCHES {
            let mut batch = [std::ptr::null_mut::<Received>(); BATCH];
            // SAFETY: as in `open`; the array holds as many pointers as is said. The messages are
            // ours until they are released, which happens once for each, after copying.
            let count = unsafe {
                let count = (self.functions.receive)(
                    self.this,
                    self.group,
                    batch.as_mut_ptr(),
                    BATCH as i32,
                );
                let count = usize::try_from(count).unwrap_or(0).min(BATCH);
                for &message in batch[..count].iter().filter(|m| !m.is_null()) {
                    let Received { data, size, link } = message.read_unaligned();
                    let size = usize::try_from(size).unwrap_or(0);
                    if !data.is_null() && size > 0 {
                        let bytes = std::slice::from_raw_parts(data, size).to_vec();
                        out.push((LinkId(link), bytes));
                    }
                    (self.functions.release)(message);
                }
                count
            };
            if count < BATCH {
                break;
            }
        }
        out
    }

    pub fn ping_location(&self) -> Option<String> {
        let (this, functions) = self.network.as_ref().ok()?;
        let mut place = Place([0; PLACE]);
        let mut written = [0u8; 1024];
        // SAFETY: the interface belongs to these functions; both buffers have the sizes the library
        // expects or is told.
        unsafe {
            if (functions.place)(*this, &raw mut place) < 0.0 {
                return None;
            }
            (functions.write)(
                *this,
                &raw const place,
                written.as_mut_ptr().cast(),
                written.len() as i32,
            );
        }
        Some(text(&written)).filter(|t| !t.is_empty())
    }

    pub fn ping_to(&self, location: &str) -> Option<u32> {
        let (this, functions) = self.network.as_ref().ok()?;
        let location = c_text(location);
        let mut place = Place([0; PLACE]);
        // SAFETY: as in `ping_location`; the text ends with a zero.
        let ping = unsafe {
            if (functions.read)(*this, location.as_ptr(), &raw mut place) == 0 {
                return None;
            }
            (functions.ping_to)(*this, &raw const place)
        };
        // Less than nothing: Steam cannot say.
        u32::try_from(ping).ok()
    }
}

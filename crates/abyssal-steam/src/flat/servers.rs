// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The list of internet servers and the values each of them tells.
//!
//! Rules: `docs/specs/net-steam.md` §9.2. The list is looked at again and again while it fills. The
//! values of a server come through an object with three methods that the library calls.

#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::net::SocketAddrV4;
use std::rc::Rc;

use super::layout::{SERVER_ITEM, listed_server};
use super::symbols::{Loaded, This, copied, functions};
use crate::backend::Event;
use crate::types::APP_ID;
use crate::{SteamError, SteamResult};

functions! {
    struct ServerFunctions {
        find = "SteamAPI_ISteamMatchmakingServers_RequestInternetServerList":
            fn(This, u32, *const c_void, u32, *mut c_void) -> *mut c_void;
        release = "SteamAPI_ISteamMatchmakingServers_ReleaseRequest": fn(This, *mut c_void);
        cancel = "SteamAPI_ISteamMatchmakingServers_CancelQuery": fn(This, *mut c_void);
        details = "SteamAPI_ISteamMatchmakingServers_GetServerDetails":
            fn(This, *mut c_void, i32) -> *const u8;
        count = "SteamAPI_ISteamMatchmakingServers_GetServerCount": fn(This, *mut c_void) -> i32;
        refreshing = "SteamAPI_ISteamMatchmakingServers_IsRefreshing": fn(This, *mut c_void) -> u8;
        ask = "SteamAPI_ISteamMatchmakingServers_ServerRules":
            fn(This, u32, u16, *const Listener) -> i32;
        cancel_ask = "SteamAPI_ISteamMatchmakingServers_CancelServerQuery": fn(This, i32);
    }
}

/// The methods the library calls, in the order of their declaration.
#[repr(C)]
#[derive(Debug)]
struct Methods {
    value: unsafe extern "C" fn(*const Listener, *const c_char, *const c_char),
    failed: unsafe extern "C" fn(*const Listener),
    done: unsafe extern "C" fn(*const Listener),
}

static METHODS: Methods = Methods {
    value: on_value,
    failed: on_failed,
    done: on_done,
};

/// The object the library tells the values of one server. It begins with the pointer to its methods.
#[repr(C)]
#[derive(Debug)]
struct Listener {
    methods: &'static Methods,
    heard: RefCell<Heard>,
}

#[derive(Debug, Default)]
struct Heard {
    values: HashMap<String, String>,
    /// Whether it is over, and whether well.
    end: Option<bool>,
}

/// # Safety
///
/// As for the two below: the library passes the listener it was given, on the thread that reads
/// callbacks. The listener lives until its query is over or cancelled.
unsafe extern "C" fn on_value(this: *const Listener, key: *const c_char, value: *const c_char) {
    // SAFETY: see above; the texts end with zeros and are copied.
    let (listener, key, value) = unsafe { (&*this, copied(key), copied(value)) };
    if let Ok(mut heard) = listener.heard.try_borrow_mut() {
        heard.values.entry(key).or_insert(value);
    }
}

unsafe extern "C" fn on_failed(this: *const Listener) {
    // SAFETY: see `on_value`.
    if let Ok(mut heard) = unsafe { &*this }.heard.try_borrow_mut() {
        heard.end.get_or_insert(false);
    }
}

unsafe extern "C" fn on_done(this: *const Listener) {
    // SAFETY: see `on_value`.
    if let Ok(mut heard) = unsafe { &*this }.heard.try_borrow_mut() {
        heard.end.get_or_insert(true);
    }
}

/// A server that has been asked for its values.
#[derive(Debug)]
struct Asked {
    server: SocketAddrV4,
    query: i32,
    listener: Rc<Listener>,
}

/// The list that is being filled.
#[derive(Debug)]
struct List {
    request: *mut c_void,
    /// How many entries it had when it was looked at.
    count: i32,
    /// Entries that have not answered yet.
    open: Vec<i32>,
}

#[derive(Debug)]
pub(super) struct Servers {
    this: This,
    functions: ServerFunctions,
    list: Option<List>,
    asked: Vec<Asked>,
}

pub(super) fn missing(library: Loaded) -> Option<SteamError> {
    ServerFunctions::find(library).err()
}

impl Servers {
    pub fn open(library: Loaded) -> SteamResult<Self> {
        Ok(Self {
            functions: ServerFunctions::find(library)?,
            this: library.interface("SteamAPI_SteamMatchmakingServers_v002")?,
            list: None,
            asked: Vec::new(),
        })
    }

    pub fn find(&mut self) -> SteamResult<()> {
        self.stop();
        // SAFETY: the interface belongs to these functions and lives as long as the library runs.
        // There are no filters, and nobody is told: the list is looked at instead.
        let request = unsafe {
            (self.functions.find)(self.this, APP_ID, std::ptr::null(), 0, std::ptr::null_mut())
        };
        if request.is_null() {
            return Err(SteamError::Refused("the list of servers".to_owned()));
        }
        self.list = Some(List {
            request,
            count: 0,
            open: Vec::new(),
        });
        Ok(())
    }

    /// Ends the search for the list; servers that have been asked still answer.
    pub fn stop(&mut self) {
        if let Some(list) = self.list.take() {
            // SAFETY: as in `find`; the request is ours and forgotten here.
            unsafe {
                (self.functions.cancel)(self.this, list.request);
                (self.functions.release)(self.this, list.request);
            }
        }
    }

    pub fn close(&mut self) {
        self.stop();
        for asked in self.asked.drain(..) {
            // SAFETY: as in `find`; the listener goes only after its query.
            unsafe { (self.functions.cancel_ask)(self.this, asked.query) };
        }
    }

    pub fn ask(&mut self, server: SocketAddrV4) -> SteamResult<()> {
        let listener = Rc::new(Listener {
            methods: &METHODS,
            heard: RefCell::default(),
        });
        let ip = u32::from(*server.ip());
        // SAFETY: as in `find`; the listener stays at its place until the query is over
        // or cancelled.
        let query =
            unsafe { (self.functions.ask)(self.this, ip, server.port(), Rc::as_ptr(&listener)) };
        // The library may have answered at once; then it is found below like the others.
        self.asked.push(Asked {
            server,
            query,
            listener,
        });
        Ok(())
    }

    /// Looks at what has come.
    pub fn step(&mut self, out: &mut Vec<Event>) {
        self.look_at_list(out);
        let (this, cancel) = (self.this, self.functions.cancel_ask);
        self.asked.retain(|asked| {
            let (end, values) = {
                let mut heard = asked.listener.heard.borrow_mut();
                (heard.end, std::mem::take(&mut heard.values))
            };
            let Some(well) = end else {
                // Not all of them are there yet.
                asked.listener.heard.borrow_mut().values = values;
                return true;
            };
            out.push(Event::ServerValues {
                server: asked.server,
                values: well.then_some(values),
            });
            // SAFETY: as in `find`.
            unsafe { cancel(this, asked.query) };
            false
        });
    }

    fn look_at_list(&mut self, out: &mut Vec<Event>) {
        let Some(list) = &mut self.list else {
            return;
        };
        let f = &self.functions;
        // SAFETY: as in `find`; entries below the count exist and are copied at once.
        let refreshing = unsafe {
            let refreshing = (f.refreshing)(self.this, list.request) != 0;
            let count = (f.count)(self.this, list.request);
            list.open.extend(list.count..count);
            list.count = list.count.max(count);
            list.open.retain(|&k| {
                let details = (f.details)(self.this, list.request, k);
                if details.is_null() {
                    return false;
                }
                let bytes = std::slice::from_raw_parts(details, SERVER_ITEM);
                match listed_server(bytes) {
                    Some(server) if server.responded => {
                        out.push(Event::Server(server));
                        false
                    }
                    Some(_) => true,
                    None => false,
                }
            });
            refreshing
        };
        if !refreshing {
            out.push(Event::ServersDone);
            self.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listener_hears_values_like_an_object_of_the_library() {
        let listener = Rc::new(Listener {
            methods: &METHODS,
            heard: RefCell::default(),
        });
        let this = Rc::as_ptr(&listener);
        // SAFETY: this is what a library does: it reads the pointer at the beginning of the object
        // and calls the methods behind it, the object first.
        unsafe {
            let methods = *this.cast::<*const Methods>();
            ((*methods).value)(this, c"version".as_ptr(), c"1.15.41.0".as_ptr());
            ((*methods).value)(this, c"version".as_ptr(), c"later".as_ptr());
            ((*methods).value)(this, std::ptr::null(), c"x".as_ptr());
            ((*methods).done)(this);
            ((*methods).failed)(this);
        }
        let heard = listener.heard.borrow();
        assert_eq!(heard.values["version"], "1.15.41.0");
        assert_eq!(heard.end, Some(true));
    }
}

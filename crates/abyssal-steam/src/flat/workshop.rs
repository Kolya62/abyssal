// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Workshop: looking for items, subscribing to them and where they are on the disk.
//!
//! Rules: `docs/specs/workshop-menu.md` §16. Nothing is ever published from here.

#![allow(unsafe_code)]

use std::ffi::c_char;
use std::path::PathBuf;

use super::layout::{ITEM, PACK, c_text, text, workshop_item};
use super::symbols::{Loaded, This, functions};
use crate::types::{APP_ID, ItemPage, ItemState, WorkshopItem};
use crate::{SteamError, SteamResult};

/// Orders of a search: the popular ones, and those that suit a text.
const BY_TREND: i32 = 3;
const BY_TEXT: i32 = 11;
/// Items of any kind that can be subscribed to.
const ITEMS: i32 = 0;
/// The days popularity is counted over.
// Matches original behaviour: the last week.
const TREND_DAYS: u32 = 7;
/// The number of subscribers among the numbers of an item.
const SUBSCRIBERS: i32 = 0;
/// The most items in an answer.
const MOST: u32 = 50;
/// Room for an address or a path.
const LONG: usize = 1024;

/// What [`ItemState`] is made of.
mod state {
    pub const SUBSCRIBED: u32 = 1;
    pub const INSTALLED: u32 = 4;
    pub const OUTDATED: u32 = 8;
    pub const DOWNLOADING: u32 = 16;
    pub const WAITING: u32 = 32;
}

functions! {
    struct WorkshopFunctions {
        search = "SteamAPI_ISteamUGC_CreateQueryAllUGCRequestPage":
            fn(This, i32, i32, u32, u32, u32) -> u64;
        days = "SteamAPI_ISteamUGC_SetRankedByTrendDays": fn(This, u64, u32) -> u8;
        words = "SteamAPI_ISteamUGC_SetSearchText": fn(This, u64, *const c_char) -> u8;
        long = "SteamAPI_ISteamUGC_SetReturnLongDescription": fn(This, u64, u8) -> u8;
        send = "SteamAPI_ISteamUGC_SendQueryUGCRequest": fn(This, u64) -> u64;
        release = "SteamAPI_ISteamUGC_ReleaseQueryUGCRequest": fn(This, u64) -> u8;
        item = "SteamAPI_ISteamUGC_GetQueryUGCResult": fn(This, u64, u32, *mut u64) -> u8;
        preview = "SteamAPI_ISteamUGC_GetQueryUGCPreviewURL":
            fn(This, u64, u32, *mut c_char, u32) -> u8;
        number = "SteamAPI_ISteamUGC_GetQueryUGCStatistic":
            fn(This, u64, u32, i32, *mut u64) -> u8;
        state = "SteamAPI_ISteamUGC_GetItemState": fn(This, u64) -> u32;
        progress = "SteamAPI_ISteamUGC_GetItemDownloadInfo":
            fn(This, u64, *mut u64, *mut u64) -> u8;
        folder = "SteamAPI_ISteamUGC_GetItemInstallInfo":
            fn(This, u64, *mut u64, *mut c_char, u32, *mut u32) -> u8;
        subscribe = "SteamAPI_ISteamUGC_SubscribeItem": fn(This, u64) -> u64;
        unsubscribe = "SteamAPI_ISteamUGC_UnsubscribeItem": fn(This, u64) -> u64;
        download = "SteamAPI_ISteamUGC_DownloadItem": fn(This, u64, u8) -> u8;
    }
}

#[derive(Debug)]
pub(super) struct Workshop {
    this: This,
    functions: WorkshopFunctions,
}

pub(super) fn missing(library: Loaded) -> Option<SteamError> {
    WorkshopFunctions::find(library).err()
}

impl Workshop {
    pub fn open(library: Loaded) -> SteamResult<Self> {
        Ok(Self {
            functions: WorkshopFunctions::find(library)?,
            this: library.interface("SteamAPI_SteamUGC_v020")?,
        })
    }

    /// Asks for a page of items: the popular ones, or those that suit a text. Pages count from 1.
    pub fn find(&self, words: &str, page: u32) -> u64 {
        let f = &self.functions;
        let order = if words.is_empty() { BY_TREND } else { BY_TEXT };
        let words = c_text(words);
        // SAFETY: the interface belongs to these functions and lives as long as the library runs;
        // the text ends with a zero and is copied by the library.
        unsafe {
            let search = (f.search)(self.this, order, ITEMS, APP_ID, APP_ID, page.max(1));
            if order == BY_TREND {
                (f.days)(self.this, search, TREND_DAYS);
            } else {
                (f.words)(self.this, search, words.as_ptr());
            }
            (f.long)(self.this, search, 1);
            (f.send)(self.this, search)
        }
    }

    /// The items of a search that is done; it is forgotten.
    pub fn found(&self, search: u64, count: u32, total: u32) -> ItemPage {
        let items = (0..count.min(MOST))
            .filter_map(|i| self.item(search, i))
            .collect();
        // SAFETY: as in `find`.
        unsafe { (self.functions.release)(self.this, search) };
        ItemPage { items, total }
    }

    fn item(&self, search: u64, i: u32) -> Option<WorkshopItem> {
        let f = &self.functions;
        // Numbers of 8 bytes, so that the struct is aligned; larger than any version of it.
        let mut bytes = vec![0u64; ITEM / 8];
        let mut preview = [0u8; LONG];
        let mut subscribers = 0;
        // SAFETY: as in `find`; the buffers have at least the sizes the library writes, and are
        // filled with zeros before.
        unsafe {
            if (f.item)(self.this, search, i, bytes.as_mut_ptr()) == 0 {
                return None;
            }
            let room = LONG as u32 - 1;
            (f.preview)(self.this, search, i, preview.as_mut_ptr().cast(), room);
            (f.number)(self.this, search, i, SUBSCRIBERS, &raw mut subscribers);
        }
        let bytes: Vec<u8> = bytes.iter().flat_map(|n| n.to_ne_bytes()).collect();
        let mut item = workshop_item(&bytes, PACK)?;
        item.preview = text(&preview);
        item.subscribers = subscribers;
        Some(item)
    }

    pub fn state(&self, item: u64) -> ItemState {
        let f = &self.functions;
        let (mut done, mut whole, mut size, mut time) = (0, 0, 0, 0);
        let mut folder = [0u8; LONG];
        // SAFETY: as in `find`; the library writes one number each and at most the size it is told.
        let (flags, installed) = unsafe {
            let flags = (f.state)(self.this, item);
            (f.progress)(self.this, item, &raw mut done, &raw mut whole);
            let room = LONG as u32 - 1;
            let path = folder.as_mut_ptr().cast();
            let there = (f.folder)(self.this, item, &raw mut size, path, room, &raw mut time);
            (flags, there != 0)
        };
        let is = |flag: u32| flags & flag != 0;
        let busy = is(state::DOWNLOADING) || is(state::WAITING);
        ItemState {
            item,
            subscribed: is(state::SUBSCRIBED),
            outdated: is(state::OUTDATED),
            progress: busy.then_some((done, whole)),
            folder: (installed && is(state::INSTALLED)).then(|| PathBuf::from(text(&folder))),
        }
    }

    /// Subscribes the player to an item, or ends that. Steam downloads or deletes it.
    pub fn subscribe(&self, item: u64, on: bool) -> u64 {
        let f = &self.functions;
        let change = if on { f.subscribe } else { f.unsubscribe };
        // SAFETY: as in `find`.
        unsafe { change(self.this, item) }
    }

    /// Downloads an item before others.
    pub fn download(&self, item: u64) -> bool {
        // SAFETY: as in `find`.
        unsafe { (self.functions.download)(self.this, item, 1) != 0 }
    }
}

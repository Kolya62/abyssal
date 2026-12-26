// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The only place that talks to the runtime. Its interface is that of `coreclrhost.h` (.NET, MIT), which every
//! runtime has, also the one in the game's folder.

// There is no safe way to call a library of another language.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::path::{Path, PathBuf};
use std::ptr;

use libloading::Library;

use crate::DotnetError;
use crate::find::{Found, core_library};

type Initialize = unsafe extern "C" fn(
    exe_path: *const c_char,
    domain_name: *const c_char,
    property_count: c_int,
    keys: *const *const c_char,
    values: *const *const c_char,
    host: *mut *mut c_void,
    domain: *mut c_uint,
) -> c_int;
type CreateDelegate = unsafe extern "C" fn(
    host: *mut c_void,
    domain: c_uint,
    assembly: *const c_char,
    class: *const c_char,
    method: *const c_char,
    delegate: *mut *mut c_void,
) -> c_int;

/// How C# asks: its bytes, how many, where to put the address of the answer; how long the answer is.
type Ask = extern "C" fn(*const u8, c_int, *mut *const u8) -> c_int;
type Connect = unsafe extern "C" fn(Ask);
type Request = unsafe extern "C" fn(*const u8, c_int, *mut *const u8) -> c_int;

/// Answers a request of C#.
type Answers = Box<dyn FnMut(&[u8]) -> Vec<u8>>;

thread_local! {
    /// Who answers C# at the moment. The runtime calls a plain function, which has no other way to know; the runtime
    /// and all mods run on one thread.
    static ANSWERS: RefCell<Option<Answers>> = const { RefCell::new(None) };
    /// The last answer. C# copies it before it asks again.
    static GIVEN: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Calls `act`, during which `answers` replies to what C# asks. Who answered before does so again
/// afterwards.
pub fn with_answers<R>(answers: Answers, act: impl FnOnce() -> R) -> R {
    struct Back(Option<Answers>);
    impl Drop for Back {
        fn drop(&mut self) {
            ANSWERS.set(self.0.take());
        }
    }
    let _back = Back(ANSWERS.replace(Some(answers)));
    act()
}

extern "C" fn ask(bytes: *const u8, length: c_int, answer: *mut *const u8) -> c_int {
    let request = match usize::try_from(length) {
        // SAFETY: C# passes the address of a pinned array and its length, and waits for this call to end.
        Ok(length) if !bytes.is_null() => unsafe { std::slice::from_raw_parts(bytes, length) },
        _ => &[],
    };
    // The one who answers is taken out for the time: while answering, the simulation may call C#, which asks
    // again and finds the one that call has set.
    let replied = ANSWERS.take().map(|mut answers| {
        let call = std::panic::AssertUnwindSafe(|| answers(request));
        // A panic must not run through the frames of C#.
        let reply = std::panic::catch_unwind(call);
        ANSWERS.set(Some(answers));
        reply
    });
    let reply = match replied {
        Some(Ok(reply)) => reply,
        // One byte that is no value: C# reports it.
        _ => vec![u8::MAX],
    };
    GIVEN.with_borrow_mut(|given| {
        *given = reply;
        // SAFETY: C# passes the address of a local variable; the bytes stay where they are until the
        // next answer.
        unsafe { answer.write(given.as_ptr()) };
        given.len() as c_int
    })
}

/// A runtime with our assemblies.
#[derive(Debug)]
pub struct Runtime {
    request: Request,
    /// The library must stay loaded as long as the program runs: the runtime has threads of its own.
    _library: &'static Library,
}

/// The assemblies the runtime may load by their names: those of the framework and ours.
fn trusted(runtime: &Path, ours: &Path) -> Result<Vec<PathBuf>, DotnetError> {
    let framework = |name: &str| {
        let begins = [
            "System.",
            "Microsoft.Win32.",
            "Microsoft.CSharp",
            "Microsoft.VisualBasic",
        ];
        begins.iter().any(|b| name.starts_with(b))
            || [
                "mscorlib.dll",
                "netstandard.dll",
                "WindowsBase.dll",
                "System.dll",
            ]
            .contains(&name)
    };
    let mut all = Vec::new();
    for (folder, every) in [(ours, true), (runtime, false)] {
        let entries =
            std::fs::read_dir(folder).map_err(|e| DotnetError::Folder(folder.to_owned(), e))?;
        for path in entries.flatten().map(|e| e.path()) {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.ends_with(".dll") && (every || framework(name)) {
                all.push(path);
            }
        }
    }
    all.sort();
    Ok(all)
}

fn text(path: &Path) -> Result<CString, DotnetError> {
    let wrong = || DotnetError::Path(path.to_owned());
    CString::new(path.to_str().ok_or_else(wrong)?).map_err(|_| wrong())
}

impl Runtime {
    /// Starts the runtime. `ours` is the folder with Abyssal's assemblies. Only once in a program.
    pub fn start(found: &Found, ours: &Path) -> Result<Self, DotnetError> {
        let path = found.folder.join(core_library());
        // SAFETY: this is the .NET runtime of the game or the system (ADR 0019); loading it runs only its own
        // start.
        let library =
            unsafe { Library::new(&path) }.map_err(|e| DotnetError::Library(path.clone(), e))?;
        let library: &'static Library = Box::leak(Box::new(library));
        let named = |e| DotnetError::Library(path.clone(), e);
        // SAFETY: the types are those of `coreclrhost.h`.
        let (initialize, create) = unsafe {
            (
                *library
                    .get::<Initialize>(b"coreclr_initialize\0")
                    .map_err(named)?,
                *library
                    .get::<CreateDelegate>(b"coreclr_create_delegate\0")
                    .map_err(named)?,
            )
        };
        let trusted = trusted(&found.folder, ours)?;
        let joined =
            std::env::join_paths(&trusted).map_err(|_| DotnetError::Path(found.folder.clone()))?;
        let folders = std::env::join_paths([ours, &found.folder])
            .map_err(|_| DotnetError::Path(ours.to_owned()))?;
        let properties = [
            (c"TRUSTED_PLATFORM_ASSEMBLIES", text(Path::new(&joined))?),
            (c"NATIVE_DLL_SEARCH_DIRECTORIES", text(Path::new(&folders))?),
            (c"System.Globalization.Invariant", c"true".to_owned()),
            // One collector on one thread: the game needs the others.
            (c"System.GC.Server", c"false".to_owned()),
            (c"System.GC.Concurrent", c"false".to_owned()),
        ];
        let keys: Vec<_> = properties.iter().map(|(k, _)| k.as_ptr()).collect();
        let values: Vec<_> = properties.iter().map(|(_, v)| v.as_ptr()).collect();
        let program = std::env::current_exe().unwrap_or_default();
        let program = text(&program)?;
        let (mut host, mut domain) = (ptr::null_mut(), 0);
        // SAFETY: all pointers are to texts that end with 0 and live until the call is over; the two arrays
        // have as many elements as is said.
        let state = unsafe {
            initialize(
                program.as_ptr(),
                c"abyssal".as_ptr(),
                properties.len() as c_int,
                keys.as_ptr(),
                values.as_ptr(),
                &raw mut host,
                &raw mut domain,
            )
        };
        if state < 0 {
            return Err(DotnetError::Start(state as u32));
        }
        let method = |name: &'static str| {
            let owned = CString::new(name).unwrap_or_default();
            let mut found = ptr::null_mut();
            // SAFETY: as above; the runtime has started.
            let state = unsafe {
                create(
                    host,
                    domain,
                    c"Abyssal.Bridge".as_ptr(),
                    c"Abyssal.Bridge.Game".as_ptr(),
                    owned.as_ptr(),
                    &raw mut found,
                )
            };
            if state < 0 || found.is_null() {
                return Err(DotnetError::Bridge(name, state as u32));
            }
            Ok(found)
        };
        // SAFETY: `Game.Connect` and `Game.Request` in `compat/src/Abyssal.Bridge/Game.cs` have these types.
        let (connect, request) = unsafe {
            (
                std::mem::transmute::<*mut c_void, Connect>(method("Connect")?),
                std::mem::transmute::<*mut c_void, Request>(method("Request")?),
            )
        };
        // SAFETY: it only stores the function, which lives as long as the program.
        unsafe { connect(ask) };
        Ok(Self {
            request,
            _library: library,
        })
    }

    /// Asks C#; returns its answer.
    #[must_use]
    pub fn request(&self, bytes: &[u8]) -> Vec<u8> {
        let mut answer = ptr::null();
        // SAFETY: C# reads the bytes during the call only, and writes the address of an array that stays pinned
        // until the next request.
        let length =
            unsafe { (self.request)(bytes.as_ptr(), bytes.len() as c_int, &raw mut answer) };
        match usize::try_from(length) {
            // SAFETY: as above: nothing was asked since.
            Ok(length) if !answer.is_null() => unsafe {
                std::slice::from_raw_parts(answer, length).to_vec()
            },
            _ => Vec::new(),
        }
    }
}

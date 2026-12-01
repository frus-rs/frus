// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A plugin side written in C, C++ or C#, behind a C interface (milestone 863).

use std::collections::HashMap;
use std::ffi::{c_char, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use super::{codec, next_id, wire, Call, EventSink, Handler, PluginError, Reply};

/// What a C side calls to answer call number `call`: `ok` non-zero with an encoded value, zero
/// with an encoded error (see [`codec`]). Any thread, once per call; the bytes are copied
/// before it returns.
pub type CReplyFn = extern "C" fn(call: u64, ok: i32, data: *const u8, len: usize);

/// What a C side calls to send event stream `stream` an item: `kind` 0 an encoded value, 1 an
/// encoded error, 2 the end (no bytes). Any thread; the bytes are copied before it returns.
pub type CEmitFn = extern "C" fn(stream: u64, kind: i32, data: *const u8, len: usize);

/// `<prefix>_call`: one call, `args` the encoded arguments.
pub type CCallFn = unsafe extern "C" fn(
    method: *const c_char,
    args: *const u8,
    len: usize,
    call: u64,
    reply: CReplyFn,
);
/// `<prefix>_listen`: start sending `event` to `stream` through `emit`.
pub type CListenFn = unsafe extern "C" fn(event: *const c_char, stream: u64, emit: CEmitFn);
/// `<prefix>_cancel`: stop sending `event`.
pub type CCancelFn = unsafe extern "C" fn(event: *const c_char);

/// A plugin's side behind a **C interface**: a library in C, C++, C# (Native AOT `UnmanagedCallersOnly`)
/// or anything that exports C functions, linked into the program or loaded from a file shipped
/// beside it (the plugin's `files`, milestone 862).
///
/// The library exports, for a prefix of its choosing (`acme_battery`):
///
/// ```c
/// typedef void (*frus_reply_fn)(uint64_t call, int32_t ok, const uint8_t *data, size_t len);
/// typedef void (*frus_emit_fn)(uint64_t stream, int32_t kind, const uint8_t *data, size_t len);
///
/// // Required: answer `call` once, now or later, from any thread.
/// void acme_battery_call(const char *method, const uint8_t *args, size_t len,
///                        uint64_t call, frus_reply_fn reply);
/// // Optional: events. `kind` 0 a value, 1 an error, 2 the end.
/// void acme_battery_listen(const char *event, uint64_t stream, frus_emit_fn emit);
/// void acme_battery_cancel(const char *event);
/// ```
///
/// Arguments, answers and events are messages in the plugin wire format ([`codec`]): a version
/// byte, then tagged values. The strings and buffers handed to the library are valid for the
/// duration of the call; the library's are copied before `reply` and `emit` return.
///
/// ```no_run
/// use frus_shell::plugin::{CHandler, Plugin};
///
/// // `acme.dll` (or `libacme.so`) shipped beside the program.
/// static ACME: Plugin = Plugin::new("acme-plugin").with_handler(|| {
///     Box::new(CHandler::load("acme.dll", "acme_battery").expect("the library is there"))
/// });
/// ```
pub struct CHandler {
    call: CCallFn,
    listen: Option<CListenFn>,
    cancel: Option<CCancelFn>,
    /// The stream this side was handed for each event it listens to: what `cancel` forgets,
    /// and only that (another plugin's stream of the same event name is not this side's).
    streams: Mutex<HashMap<String, u64>>,
}

/// The event streams handed to C sides, by number: `(plugin, event)`.
static STREAMS: Mutex<Option<HashMap<u64, (String, String)>>> = Mutex::new(None);

impl CHandler {
    /// A side from functions linked into the program.
    ///
    /// # Safety
    ///
    /// The functions must follow the contract above: read only the lengths given, call
    /// `reply` at most once per call, and stop emitting to a stream once `cancel` returns.
    pub unsafe fn from_fns(
        call: CCallFn,
        listen: Option<CListenFn>,
        cancel: Option<CCancelFn>,
    ) -> CHandler {
        CHandler {
            call,
            listen,
            cancel,
            streams: Mutex::default(),
        }
    }

    /// A side from the library `file`, its functions named `<prefix>_call`, `<prefix>_listen`,
    /// `<prefix>_cancel` (the last two optional). A relative `file` is looked for beside the
    /// program, where `frus build` and `frus run` put a plugin's `files`, then in the
    /// program's `../lib/<program>/` folder, where a Linux package installs them; else the
    /// system's search path has it.
    ///
    /// Windows, macOS and Linux; elsewhere `unsupported`. The library stays loaded for the
    /// process's life: a side's functions may still be running when the last call returns.
    pub fn load(file: impl AsRef<std::path::Path>, prefix: &str) -> Result<CHandler, PluginError> {
        let path = beside_program(file.as_ref());
        let library = dynamic::open(&path)?;
        let symbol = |name: &str| dynamic::symbol(library, &format!("{prefix}_{name}"));
        let call = symbol("call").ok_or_else(|| {
            PluginError::unavailable(format!(
                "{} has no function `{prefix}_call`",
                path.display()
            ))
        })?;
        // SAFETY: the library's exports under the documented names and signatures; the
        // contract is the library's.
        unsafe {
            Ok(CHandler {
                call: std::mem::transmute::<*const (), CCallFn>(call),
                listen: symbol("listen").map(|f| std::mem::transmute::<*const (), CListenFn>(f)),
                cancel: symbol("cancel").map(|f| std::mem::transmute::<*const (), CCancelFn>(f)),
                streams: Mutex::default(),
            })
        }
    }
}

/// Where a relative library path is: beside the program, or in `../lib/<program>/`.
fn beside_program(file: &std::path::Path) -> std::path::PathBuf {
    if file.is_absolute() {
        return file.to_path_buf();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join(file);
            if beside.exists() {
                return beside;
            }
            if let Some(stem) = exe.file_stem() {
                let installed = dir.join("..").join("lib").join(stem).join(file);
                if installed.exists() {
                    return installed;
                }
            }
        }
    }
    file.to_path_buf()
}

fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

extern "C" fn c_reply(call: u64, ok: i32, data: *const u8, len: usize) {
    let bytes = if data.is_null() || len == 0 {
        &[][..]
    } else {
        // SAFETY: the C side hands `len` readable bytes, valid until this returns.
        unsafe { std::slice::from_raw_parts(data, len) }
    };
    // Nothing unwinds into C.
    let _ = catch_unwind(AssertUnwindSafe(|| wire::complete(call, ok != 0, bytes)));
}

extern "C" fn c_emit(stream: u64, kind: i32, data: *const u8, len: usize) {
    let bytes = if data.is_null() || len == 0 {
        &[][..]
    } else {
        // SAFETY: as in `c_reply`.
        unsafe { std::slice::from_raw_parts(data, len) }
    };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let topic = {
            let mut streams = STREAMS.lock().unwrap_or_else(|e| e.into_inner());
            let streams = streams.get_or_insert_with(HashMap::new);
            if kind == 2 {
                // The side ended the stream: its number is done with.
                streams.remove(&stream)
            } else {
                streams.get(&stream).cloned()
            }
        };
        if let Some((plugin, event)) = topic {
            wire::event(&plugin, &event, kind, bytes);
        }
    }));
}

impl Handler for CHandler {
    fn call(&self, call: Call, reply: Reply) {
        let args = codec::encode(call.value());
        let method = c_text(call.method());
        let id = wire::hold(reply);
        // SAFETY: the contract of `from_fns` / `load`.
        unsafe { (self.call)(method.as_ptr(), args.as_ptr(), args.len(), id, c_reply) };
    }

    fn listen(&self, event: &str, sink: EventSink) {
        let Some(listen) = self.listen else {
            sink.error(PluginError::unimplemented(format!("no event `{event}`")));
            sink.end();
            return;
        };
        let stream = next_id();
        STREAMS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(stream, (sink.plugin.to_string(), event.to_owned()));
        let replaced = self
            .streams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(event.to_owned(), stream);
        if let Some(old) = replaced {
            forget_stream(old);
        }
        let name = c_text(event);
        // SAFETY: as above.
        unsafe { listen(name.as_ptr(), stream, c_emit) };
    }

    fn cancel(&self, event: &str) {
        if let Some(cancel) = self.cancel {
            let name = c_text(event);
            // SAFETY: as above.
            unsafe { cancel(name.as_ptr()) };
        }
        // Its stream forgotten: a late emit finds nothing.
        let stream = self
            .streams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(event);
        if let Some(stream) = stream {
            forget_stream(stream);
        }
    }
}

fn forget_stream(stream: u64) {
    if let Some(streams) = STREAMS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        streams.remove(&stream);
    }
}

/// Whether stream `stream` is still known (tests).
#[cfg(test)]
pub(super) fn stream_known(stream: u64) -> bool {
    STREAMS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|streams| streams.contains_key(&stream))
}

impl std::fmt::Debug for CHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CHandler")
            .field("listen", &self.listen.is_some())
            .finish()
    }
}

/// Loading a library at run time: `LoadLibraryW` on Windows, `dlopen` on macOS and Linux.
mod dynamic {
    use super::PluginError;
    use std::path::Path;

    /// A loaded library's handle.
    pub(super) type Library = usize;

    #[cfg(windows)]
    pub(super) fn open(path: &Path) -> Result<Library, PluginError> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated wide path.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            return Err(PluginError::unavailable(format!(
                "could not load {} ({})",
                path.display(),
                std::io::Error::last_os_error()
            )));
        }
        Ok(module as Library)
    }

    #[cfg(windows)]
    pub(super) fn symbol(library: Library, name: &str) -> Option<*const ()> {
        use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
        let name = std::ffi::CString::new(name).ok()?;
        // SAFETY: a module handle `open` returned, a NUL-terminated name.
        let f = unsafe { GetProcAddress(library as _, name.as_ptr().cast()) }?;
        Some(f as *const ())
    }

    #[cfg(all(
        unix,
        not(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))
    ))]
    mod sys {
        use std::ffi::{c_char, c_int, c_void};
        pub(super) const RTLD_NOW: c_int = 2;
        extern "C" {
            pub(super) fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
            pub(super) fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
            pub(super) fn dlerror() -> *mut c_char;
        }
    }

    #[cfg(all(
        unix,
        not(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))
    ))]
    pub(super) fn open(path: &Path) -> Result<Library, PluginError> {
        use std::os::unix::ffi::OsStrExt;
        let file = std::ffi::CString::new(path.as_os_str().as_bytes())
            .map_err(|_| PluginError::unavailable("a library path with a NUL"))?;
        // SAFETY: a NUL-terminated path.
        let handle = unsafe { sys::dlopen(file.as_ptr(), sys::RTLD_NOW) };
        if handle.is_null() {
            // SAFETY: dlerror's text is valid until the next dl call on this thread.
            let why = unsafe {
                let text = sys::dlerror();
                if text.is_null() {
                    "unknown".to_string()
                } else {
                    std::ffi::CStr::from_ptr(text)
                        .to_string_lossy()
                        .into_owned()
                }
            };
            return Err(PluginError::unavailable(format!(
                "could not load {} ({why})",
                path.display()
            )));
        }
        Ok(handle as Library)
    }

    #[cfg(all(
        unix,
        not(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))
    ))]
    pub(super) fn symbol(library: Library, name: &str) -> Option<*const ()> {
        let name = std::ffi::CString::new(name).ok()?;
        // SAFETY: a handle `open` returned, a NUL-terminated name.
        let f = unsafe { sys::dlsym(library as *mut _, name.as_ptr()) };
        (!f.is_null()).then_some(f as *const ())
    }

    #[cfg(not(any(
        windows,
        all(
            unix,
            not(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))
        )
    )))]
    pub(super) fn open(path: &Path) -> Result<Library, PluginError> {
        Err(PluginError::unsupported(format!(
            "loading {} at run time works on Windows, macOS and Linux; link the library and use \
             CHandler::from_fns here",
            path.display()
        )))
    }

    #[cfg(not(any(
        windows,
        all(
            unix,
            not(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))
        )
    )))]
    pub(super) fn symbol(_library: Library, _name: &str) -> Option<*const ()> {
        None
    }
}

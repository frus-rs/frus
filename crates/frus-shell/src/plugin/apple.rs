// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The iOS and macOS side of the connector (milestone 863): `FrusPluginRuntime`, a Swift
//! class `frus build` compiles with the plugins' Swift and links into the program, reached
//! through the Objective-C runtime. It is found by name at run time, so a program built
//! without it (no plugin with a Swift side, or a plain `cargo build`) still links, and its
//! calls answer `unavailable`.
//!
//! Calls cross as the wire format's bytes in an `NSData`. The runtime answers through two C
//! functions of this module, handed to it once as addresses, so neither side needs the
//! other's symbols at link time.

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Once;

use objc2::msg_send;
use objc2::runtime::{AnyClass, Bool};
use objc2_foundation::{NSData, NSString};

use super::{codec, wire, Call, EventSink, Handler, PluginError, Reply};

/// What the Swift runtime calls to answer: `(call, ok, bytes, length)`.
extern "C" fn reply(call: u64, ok: bool, data: *const u8, len: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let bytes = if data.is_null() {
            &[][..]
        } else {
            // SAFETY: the runtime hands `len` bytes, valid until this returns.
            unsafe { std::slice::from_raw_parts(data, len) }
        };
        wire::complete(call, ok, bytes);
    }));
}

/// What the Swift runtime calls to emit: `(plugin, event, kind, bytes, length)`.
extern "C" fn event(
    plugin: *const c_char,
    event: *const c_char,
    kind: i32,
    data: *const u8,
    len: usize,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if plugin.is_null() || event.is_null() {
            return;
        }
        // SAFETY: NUL-terminated strings and `len` bytes, valid until this returns.
        let (plugin, event, bytes) = unsafe {
            (
                CStr::from_ptr(plugin).to_string_lossy(),
                CStr::from_ptr(event).to_string_lossy(),
                if data.is_null() {
                    &[][..]
                } else {
                    std::slice::from_raw_parts(data, len)
                },
            )
        };
        wire::event(&plugin, &event, kind, bytes);
    }));
}

/// The runtime class, told where to answer the first time.
fn runtime(plugin: &str) -> Result<&'static AnyClass, PluginError> {
    let class = AnyClass::get(c"FrusPluginRuntime").ok_or_else(|| {
        PluginError::unavailable(format!(
            "no side answers the plugin `{plugin}` here: the Swift plugin runtime is not in \
             the program (`frus build` and `frus run` link it, with the plugins' Swift, on a Mac)"
        ))
    })?;
    static SETUP: Once = Once::new();
    SETUP.call_once(|| {
        let reply_fn: extern "C" fn(u64, bool, *const u8, usize) = reply;
        let event_fn: extern "C" fn(*const c_char, *const c_char, i32, *const u8, usize) = event;
        // SAFETY: `+[FrusPluginRuntime setupReply:event:]`, two function addresses.
        unsafe {
            let _: () = msg_send![class, setupReply: reply_fn as usize, event: event_fn as usize];
        }
    });
    Ok(class)
}

/// A plugin answered by its Swift class.
pub(super) struct SwiftSide {
    plugin: String,
}

impl SwiftSide {
    pub(super) fn new(plugin: &str) -> Self {
        SwiftSide {
            plugin: plugin.to_owned(),
        }
    }

    fn listen_call(&self, event: &str, on: bool) -> Result<(), PluginError> {
        let class = runtime(&self.plugin)?;
        let plugin = NSString::from_str(&self.plugin);
        let event = NSString::from_str(event);
        // SAFETY: `+[FrusPluginRuntime listenPlugin:event:on:]`.
        unsafe {
            let _: () = msg_send![class, listenPlugin: &*plugin, event: &*event, on: Bool::new(on)];
        }
        Ok(())
    }
}

impl Handler for SwiftSide {
    fn call(&self, call: Call, reply: Reply) {
        let class = match runtime(&self.plugin) {
            Ok(class) => class,
            Err(error) => return reply.error(error),
        };
        let args = NSData::with_bytes(&codec::encode(call.value()));
        let plugin = NSString::from_str(&self.plugin);
        let method = NSString::from_str(call.method());
        let id = wire::hold(reply);
        // SAFETY: `+[FrusPluginRuntime invokePlugin:method:call:args:]`; the runtime answers
        // `id` once, through `reply`.
        unsafe {
            let _: () = msg_send![
                class,
                invokePlugin: &*plugin,
                method: &*method,
                call: id,
                args: &*args
            ];
        }
    }

    fn listen(&self, event: &str, sink: EventSink) {
        if let Err(error) = self.listen_call(event, true) {
            sink.error(error);
            sink.end();
        }
    }

    fn cancel(&self, event: &str) {
        let _ = self.listen_call(event, false);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Linux** (and the BSDs): the desktop's API, from Rust (milestone 863).
//!
//! The desktop's services are reached over D-Bus (the `zbus` crate: notifications, the
//! portals, UPower, NetworkManager) or read from the kernel's files (`/sys`, `/proc`), from any
//! thread; a blocking call goes to a thread of its own and hands its answer back through
//! [`channel`](super::channel). What frus adds is the window: [`display`] tells an API that
//! wants the display connection or the window (a portal's parent window, an X11 grab) which
//! one this is.

use std::ffi::c_void;

/// The application's window and the display it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Display {
    /// X11: the `Display*` connection (when the window was made through Xlib, else null) and
    /// the window's id.
    X11 {
        /// The Xlib connection, or null when winit used XCB.
        display: *mut c_void,
        /// The window's X id: a portal's parent is `x11:<id in hex>`.
        window: u64,
    },
    /// Wayland: the `wl_display*` and the window's `wl_surface*`.
    Wayland {
        /// The `wl_display*`.
        display: *mut c_void,
        /// The window's `wl_surface*`.
        surface: *mut c_void,
    },
}

/// The application's window and display, once the window exists.
// An Xlib window is a `c_ulong`: already `u64` on 64-bit targets, `u32` on 32-bit ones.
#[allow(clippy::useless_conversion)]
pub fn display() -> Option<Display> {
    use winit::raw_window_handle::{
        HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
    };
    let window = super::main_window()?;
    let raw_window = window.window_handle().ok()?.as_raw();
    let raw_display = window.display_handle().ok()?.as_raw();
    match (raw_display, raw_window) {
        (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) => Some(Display::Wayland {
            display: d.display.as_ptr(),
            surface: w.surface.as_ptr(),
        }),
        (RawDisplayHandle::Xlib(d), RawWindowHandle::Xlib(w)) => Some(Display::X11 {
            display: d.display.map_or(std::ptr::null_mut(), |p| p.as_ptr()),
            window: u64::from(w.window),
        }),
        (_, RawWindowHandle::Xcb(w)) => Some(Display::X11 {
            display: std::ptr::null_mut(),
            window: u64::from(w.window.get()),
        }),
        _ => None,
    }
}

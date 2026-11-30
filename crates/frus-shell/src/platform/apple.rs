// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **iOS and macOS**: the system's Objective-C API, from Rust (milestone 863).
//!
//! The system is called through `objc2` and `objc2-foundation`, re-exported here at the
//! versions frus is built with. A framework's bindings (`objc2-ui-kit`, `objc2-core-location`...)
//! are the crate's own dependencies, at the `objc2` version re-exported here.
//!
//! - [`run_on_main_thread`] runs a closure on the main thread (UIKit and AppKit want most of
//!   their calls there); frus's interface runs on it already, so code there calls directly.
//! - [`key_window`] (macOS: the `NSWindow`) and [`root_view_controller`] (iOS: the
//!   `UIViewController` to present from) give what a system sheet needs.
//! - **Delegates**: an Objective-C protocol is implemented in Rust with `objc2::define_class!`,
//!   and its callbacks hand what they learn to the interface's thread through
//!   [`channel`](super::channel):
//!
//! ```ignore
//! use frus_shell::platform::apple::objc2::{define_class, msg_send, rc::Retained, AllocAnyThread};
//! use frus_shell::platform::apple::objc2_foundation::{NSObject, NSObjectProtocol};
//!
//! define_class!(
//!     #[unsafe(super(NSObject))]
//!     #[name = "AcmeLocationDelegate"]
//!     #[ivars = frus_shell::platform::Sender<f64>]
//!     struct Delegate;
//!
//!     unsafe impl NSObjectProtocol for Delegate {}
//!
//!     impl Delegate {
//!         #[unsafe(method(locationManager:didUpdateHeading:))]
//!         fn heading(&self, _manager: &NSObject, heading: &NSObject) {
//!             let degrees: f64 = unsafe { msg_send![heading, magneticHeading] };
//!             self.ivars().send(degrees);
//!         }
//!     }
//! );
//! ```
//!
//! The plugin connector (`frus::plugin`) reaches a plugin's Swift side without any of this;
//! these are for what a plugin's Rust calls directly.

pub use objc2;
pub use objc2_foundation;

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use std::ffi::c_void;

#[allow(non_upper_case_globals)]
extern "C" {
    /// The main queue (`dispatch_get_main_queue()` is a macro over it).
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *const c_void,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
    fn pthread_main_np() -> i32;
}

/// Whether this is the main thread: the one UIKit and AppKit want, and frus's interface's.
pub fn is_main_thread() -> bool {
    // SAFETY: a plain query.
    unsafe { pthread_main_np() != 0 }
}

/// Runs `f` on the main thread: now when this is it, otherwise queued on the main queue,
/// returning at once.
pub fn run_on_main_thread(f: impl FnOnce() + Send + 'static) {
    if is_main_thread() {
        return f();
    }
    extern "C" fn trampoline(context: *mut c_void) {
        // SAFETY: the box `run_on_main_thread` leaked, run once.
        let f: Box<Box<dyn FnOnce() + Send>> = unsafe { Box::from_raw(context.cast()) };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    }
    let boxed: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(f));
    // SAFETY: the main queue lives for the process; the context is the leaked box.
    unsafe {
        dispatch_async_f(
            std::ptr::addr_of!(_dispatch_main_q),
            Box::into_raw(boxed).cast(),
            trampoline,
        )
    };
}

fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

/// The application's window on macOS: `NSApp.keyWindow`, or its main window. `None` off the
/// main thread, before the window exists, and on iOS.
pub fn key_window() -> Option<Retained<AnyObject>> {
    if !cfg!(target_os = "macos") || !is_main_thread() {
        return None;
    }
    let app_class = class(c"NSApplication")?;
    // SAFETY: AppKit's class methods, on the main thread.
    unsafe {
        let app: Option<Retained<AnyObject>> = msg_send![app_class, sharedApplication];
        let app = app?;
        let key: Option<Retained<AnyObject>> = msg_send![&*app, keyWindow];
        key.or_else(|| msg_send![&*app, mainWindow])
    }
}

/// The view controller to present from on iOS: the key window's root, followed through what
/// it presents. `None` off the main thread, before the window exists, and on macOS.
pub fn root_view_controller() -> Option<Retained<AnyObject>> {
    if !cfg!(target_os = "ios") || !is_main_thread() {
        return None;
    }
    let app_class = class(c"UIApplication")?;
    // SAFETY: UIKit's methods, on the main thread.
    unsafe {
        let app: Option<Retained<AnyObject>> = msg_send![app_class, sharedApplication];
        let app = app?;
        let window: Option<Retained<AnyObject>> = msg_send![&*app, keyWindow];
        let window = window.or_else(|| {
            let windows: Option<Retained<AnyObject>> = msg_send![&*app, windows];
            windows.and_then(|w| msg_send![&*w, firstObject])
        })?;
        // A window may have no root controller yet: nil, not a panic.
        let root: Option<Retained<AnyObject>> = msg_send![&*window, rootViewController];
        let mut controller = root?;
        loop {
            let presented: Option<Retained<AnyObject>> =
                msg_send![&*controller, presentedViewController];
            match presented {
                Some(next) => controller = next,
                None => return Some(controller),
            }
        }
    }
}

/// The application's view: an `NSView` on macOS, a `UIView` on iOS, once the window exists.
pub fn view() -> Option<*mut c_void> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let window = super::main_window()?;
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        RawWindowHandle::UiKit(handle) => Some(handle.ui_view.as_ptr()),
        _ => None,
    }
}

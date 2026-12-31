// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Asking every window for a frame, from any thread** (milestone 1063): what
//! `frus::request_frame` and an external texture's new frame wake.

use std::sync::{Arc, Mutex, Weak};

use winit::window::Window;

/// The windows to ask, the main one and the others, and whether each was asked since its last
/// frame. Not kept open by being listed here.
static WINDOWS: Mutex<Vec<(Weak<Window>, bool)>> = Mutex::new(Vec::new());

/// Adds a window that was just made, and lets go of those that are gone.
pub(crate) fn add(window: &Arc<Window>) {
    if let Ok(mut windows) = WINDOWS.lock() {
        windows.retain(|(w, _)| w.strong_count() > 0);
        windows.push((Arc::downgrade(window), false));
    }
}

/// Makes this the way the widget layer asks for frames.
pub(crate) fn install() {
    frus_widgets::__set_frame_wake(ask);
    // A producer's new frame asks for the frame that shows it (milestone 793): one frame however
    // many pushes, none while idle.
    frus_widgets::textures().set_wake(ask);
}

fn ask() {
    // Asked outside the lock: a window may answer at once.
    let windows: Vec<Arc<Window>> = match WINDOWS.lock() {
        Ok(mut windows) => windows
            .iter_mut()
            .filter_map(|(window, asked)| {
                *asked = true;
                window.upgrade()
            })
            .collect(),
        Err(_) => return,
    };
    for window in windows {
        window.request_redraw();
    }
}

/// Whether the frame `window` starts was asked for here (milestone 1065): the window may have
/// nothing new to show, and is then not drawn.
pub(crate) fn take(window: &Window) -> bool {
    let Ok(mut windows) = WINDOWS.lock() else {
        return false;
    };
    let asked = windows
        .iter_mut()
        .find(|(listed, _)| std::ptr::eq(listed.as_ptr(), window))
        .is_some_and(|(_, asked)| std::mem::take(asked));
    asked && keeps_its_picture(window)
}

/// Whether what a window shows stays there until it is drawn again. An X server forgets what
/// another window covered, and asks for it as it asks for any frame.
#[cfg(target_os = "linux")]
fn keeps_its_picture(window: &Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window_handle().map(|handle| handle.as_raw());
    matches!(handle, Ok(RawWindowHandle::Wayland(_)))
}

#[cfg(not(target_os = "linux"))]
fn keeps_its_picture(_window: &Window) -> bool {
    true
}

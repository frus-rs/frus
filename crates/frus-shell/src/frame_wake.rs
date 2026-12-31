// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Asking every window for a frame, from any thread** (milestone 1063): what
//! `frus::request_frame` and an external texture's new frame wake.

use std::sync::{Arc, Mutex, Weak};

use winit::window::Window;

/// The windows to ask, the main one and the others. Not kept open by being listed here.
static WINDOWS: Mutex<Vec<Weak<Window>>> = Mutex::new(Vec::new());

/// Adds a window that was just made, and lets go of those that are gone.
pub(crate) fn add(window: &Arc<Window>) {
    if let Ok(mut windows) = WINDOWS.lock() {
        windows.retain(|w| w.strong_count() > 0);
        windows.push(Arc::downgrade(window));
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
        Ok(windows) => windows.iter().filter_map(Weak::upgrade).collect(),
        Err(_) => return,
    };
    for window in windows {
        window.request_redraw();
    }
}

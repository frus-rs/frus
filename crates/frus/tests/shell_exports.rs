// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What an application names through the `frus` facade alone. An application depends on
//! `frus` only, so a shell type its methods take and the facade does not export cannot be
//! written: `FrusApp::windows` has taken `Window` since milestone 827, and only an example
//! found the facade without it.

use frus::{Callback, FrusApp, Window};

#[test]
fn a_second_window_is_declared_through_the_facade() {
    let window: Window<Callback> = Window::new("inspector", Callback::new(|| {}))
        .title("Inspector")
        .size(320.0, 240.0);
    assert_eq!(window.id(), "inspector");
    let _app = FrusApp::from_fn(|_| Box::new(frus::Column::new()))
        .windows(|| vec![Window::new("inspector", Callback::new(|| {}))]);
}

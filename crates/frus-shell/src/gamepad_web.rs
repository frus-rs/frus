// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The game controllers on the web (milestone 933): the browser's Gamepad API.
//!
//! The browser gives the pads' state, not their events: `navigator.getGamepads()` is read
//! [`PACE`](crate::gamepad::PACE) apart while a watch lives, from a `setInterval` that is
//! cleared once none does.

use std::cell::RefCell;

use wasm_bindgen::prelude::Closure;
use wasm_bindgen::JsCast;

use crate::gamepad::{Axis, Button, GamepadState, Sample, Source, PACE};

pub(crate) const SUPPORTED: bool = true;

pub(crate) struct Platform;

impl Platform {
    pub(crate) fn new() -> Self {
        Platform
    }
}

impl Source for Platform {
    fn sample(&mut self) -> Vec<Sample> {
        let Some(navigator) = web_sys::window().map(|window| window.navigator()) else {
            return Vec::new();
        };
        // Outside a secure origin, or in a browser without the API, there is nothing to read.
        let Ok(pads) = navigator.get_gamepads() else {
            return Vec::new();
        };
        let mut samples = Vec::new();
        for pad in pads.iter() {
            let Ok(pad) = pad.dyn_into::<web_sys::Gamepad>() else {
                continue;
            };
            if !pad.connected() {
                continue;
            }
            let buttons: Vec<(bool, f64)> = pad
                .buttons()
                .iter()
                .filter_map(|button| button.dyn_into::<web_sys::GamepadButton>().ok())
                .map(|button| (button.pressed(), button.value()))
                .collect();
            let axes: Vec<f64> = pad.axes().iter().filter_map(|axis| axis.as_f64()).collect();
            samples.push(Sample {
                key: format!("{}:{}", pad.index(), pad.id()),
                name: pad.id(),
                state: state(&buttons, &axes),
            });
        }
        samples
    }
}

/// The browser's buttons and axes in frus's layout. The standard layout's buttons are in
/// [`Button::ALL`]'s order and its sticks are x, y, x, y with y pointing down; a pad the
/// browser has no layout for is read the same way, as the best guess there is.
fn state(buttons: &[(bool, f64)], axes: &[f64]) -> GamepadState {
    let mut state = GamepadState::default();
    for (button, &(pressed, value)) in Button::ALL.into_iter().zip(buttons) {
        // A digital button some browsers report pressed with a value of 0.
        let value = if pressed { value.max(1.0) } else { value };
        let value = if button.is_analog() {
            value
        } else {
            value.round()
        };
        state = state.with_button(button, value as f32);
    }
    for (axis, &value) in Axis::ALL.into_iter().zip(axes) {
        let value = match axis {
            Axis::LeftY | Axis::RightY => -value,
            _ => value,
        };
        state = state.with_axis(axis, value as f32);
    }
    state
}

/// The interval reading the pads, and the closure it calls.
type Timer = Option<(i32, Closure<dyn FnMut()>)>;

thread_local! {
    static TIMER: RefCell<Timer> = const { RefCell::new(None) };
}

#[inline(never)]
pub(crate) fn drive() {
    let Some(window) = web_sys::window() else {
        crate::gamepad::stopped();
        return;
    };
    let closure = Closure::wrap(Box::new(|| {
        if !crate::gamepad::tick() {
            stop();
        }
    }) as Box<dyn FnMut()>);
    let id = window.set_interval_with_callback_and_timeout_and_arguments_0(
        closure.as_ref().unchecked_ref(),
        PACE.as_millis() as i32,
    );
    match id {
        Ok(id) => TIMER.with(|timer| *timer.borrow_mut() = Some((id, closure))),
        Err(_) => crate::gamepad::stopped(),
    }
}

/// Clears the interval. The closure is let go of later: it is the one running now.
#[inline(never)]
fn stop() {
    let Some((id, closure)) = TIMER.with(|timer| timer.borrow_mut().take()) else {
        return;
    };
    if let Some(window) = web_sys::window() {
        window.clear_interval_with_handle(id);
    }
    // Dropping a closure while it runs is undefined in wasm-bindgen: hand it to a later task.
    wasm_bindgen_futures::spawn_local(async move {
        drop(closure);
    });
}

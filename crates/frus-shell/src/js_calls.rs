// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Browser classes called by name, where `web-sys` would need a feature for each: the recorders
//! (milestones 903 and 1035).

use js_sys::{Array, Function, Reflect};
use wasm_bindgen::{JsCast, JsValue};

pub(crate) fn get(target: &JsValue, key: &str) -> Option<JsValue> {
    Reflect::get(target, &JsValue::from_str(key))
        .ok()
        .filter(|value| !value.is_undefined() && !value.is_null())
}

pub(crate) fn call(target: &JsValue, method: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let function: Function = get(target, method)
        .ok_or_else(|| JsValue::from_str(method))?
        .dyn_into()?;
    function.apply(target, &args.iter().cloned().collect::<Array>())
}

pub(crate) fn construct(class: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let class: Function = get(&js_sys::global(), class)
        .ok_or_else(|| JsValue::from_str(class))?
        .dyn_into()?;
    Reflect::construct(&class, &args.iter().cloned().collect::<Array>())
}

/// The formats asked of `MediaRecorder`, in order: with sound, then without.
#[cfg(any(feature = "video-recording", feature = "video-reduction"))]
const FORMATS: [(&str, &str); 5] = [
    (
        "video/mp4;codecs=avc1.42E01F,mp4a.40.2",
        "video/mp4;codecs=avc1.42E01F",
    ),
    ("video/mp4", "video/mp4"),
    ("video/webm;codecs=vp9,opus", "video/webm;codecs=vp9"),
    ("video/webm;codecs=vp8,opus", "video/webm;codecs=vp8"),
    ("video/webm", "video/webm"),
];

/// The first of them this browser writes.
#[cfg(any(feature = "video-recording", feature = "video-reduction"))]
pub(crate) fn recorded_format(audio: bool) -> Option<&'static str> {
    let class = get(&js_sys::global(), "MediaRecorder")?;
    FORMATS
        .into_iter()
        .map(|(with, without)| if audio { with } else { without })
        .find(|kind| {
            call(&class, "isTypeSupported", &[JsValue::from_str(kind)])
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
}

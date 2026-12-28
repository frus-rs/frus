// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The Web**: WebOTP (milestone 1024), `navigator.credentials.get({ otp })`. The browser waits
//! for an SMS that names the page's own site, asks the person, and answers the code alone.

use std::cell::RefCell;
use std::collections::HashMap;

use frus_widgets::WidgetId;
use js_sys::{Array, Function, Object, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::AbortController;

use super::{Answer, SmsCodeError, SmsMessage};

/// What puts a text into a field.
pub(crate) type Filler = Box<dyn Fn(String)>;

thread_local! {
    /// What stops each request the browser still waits on.
    static CONTROLLERS: RefCell<HashMap<u64, AbortController>> = RefCell::default();
    /// The focused field with the one-time-code hint, and what puts a code into it.
    static FIELD: RefCell<Option<(u64, Filler)>> = const { RefCell::new(None) };
}

fn prop(target: &JsValue, key: &str) -> JsValue {
    Reflect::get(target, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

/// Whether this browser has WebOTP: Chromium's on Android, on a page served over HTTPS (or from
/// `localhost`).
pub(super) fn is_supported() -> bool {
    web_sys::window().is_some_and(|window| {
        window.is_secure_context()
            && !prop(&window, "OTPCredential").is_undefined()
            && !prop(&window.navigator(), "credentials").is_undefined()
    })
}

/// Asks the browser for request `request`.
#[inline(never)]
pub(super) fn start(request: u64) -> Result<(), SmsCodeError> {
    if !is_supported() {
        return Err(SmsCodeError::Unsupported);
    }
    let controller = AbortController::new().map_err(failed)?;
    let promise = ask(&controller).map_err(failed)?;
    CONTROLLERS.with_borrow_mut(|all| all.insert(request, controller));
    wasm_bindgen_futures::spawn_local(async move {
        let answer: Answer = match JsFuture::from(promise).await {
            Ok(credential) => match prop(&credential, "code").as_string() {
                Some(code) => Ok(SmsMessage::holding(code)),
                None => Err(SmsCodeError::Failed("the browser gave no code".into())),
            },
            Err(error) => Err(failed(error)),
        };
        CONTROLLERS.with_borrow_mut(|all| all.remove(&request));
        super::answered(request, answer);
    });
    Ok(())
}

/// `navigator.credentials.get({ otp: { transport: ["sms"] }, signal })`.
fn ask(controller: &AbortController) -> Result<Promise, JsValue> {
    let window = web_sys::window().ok_or(JsValue::UNDEFINED)?;
    let credentials = prop(&window.navigator(), "credentials");
    let otp = Object::new();
    Reflect::set(&otp, &"transport".into(), &Array::of1(&"sms".into()))?;
    let options = Object::new();
    Reflect::set(&options, &"otp".into(), &otp)?;
    Reflect::set(&options, &"signal".into(), &controller.signal())?;
    prop(&credentials, "get")
        .dyn_into::<Function>()?
        .call1(&credentials, &options)?
        .dyn_into()
}

fn failed(error: JsValue) -> SmsCodeError {
    let text = |key| prop(&error, key).as_string();
    let message = text("message").unwrap_or_else(|| format!("{error:?}"));
    super::web_error(&text("name").unwrap_or_default(), message)
}

/// Stops request `request`.
#[inline(never)]
pub(super) fn cancel(request: u64) {
    // Taken out before it is aborted: aborting may run the page's own code.
    let controller = CONTROLLERS.with_borrow_mut(|all| all.remove(&request));
    if let Some(controller) = controller {
        controller.abort();
    }
}

/// Puts `code` into field `field`, if it is still the one with the focus.
#[inline(never)]
pub(super) fn fill(field: u64, code: String) {
    FIELD.with_borrow(|focused| match focused {
        Some((id, filler)) if *id == field => filler(code),
        _ => log::debug!("sms code: the field a code came for has lost the focus"),
    });
}

/// The field with the one-time-code hint that has the focus this frame, if one has. The wait
/// starts when it takes the focus and stops when it loses it; `filler` makes what puts a code
/// into it.
#[inline(never)]
pub(crate) fn field_focused(field: Option<WidgetId>, filler: &dyn Fn(WidgetId) -> Filler) {
    let now = field.map(WidgetId::as_u64);
    let before = FIELD.with_borrow(|focused| focused.as_ref().map(|(id, _)| *id));
    if now == before {
        return;
    }
    FIELD.set(field.map(|id| (id.as_u64(), filler(id))));
    if before.is_some() {
        super::form_left();
    }
    if let Some(id) = now {
        super::start_for_field(id);
    }
}

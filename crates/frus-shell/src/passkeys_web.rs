// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Passkeys on the Web** (milestone 938): `navigator.credentials`, with the page's own origin.
//!
//! The options' JSON becomes WebAuthn's objects through `PublicKeyCredential`'s own
//! `parse…FromJSON` where the browser has it, and by turning the base64url fields into bytes
//! where it does not. The credential answers through its own `toJSON`, or is written out field by
//! field in older browsers.

use js_sys::{Array, Function, Object, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::passkeys::PasskeyError;

pub(crate) fn is_supported() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    !prop(&window, "PublicKeyCredential").is_undefined()
        && !prop(&window.navigator(), "credentials").is_undefined()
}

pub(crate) async fn create(options: &str) -> Result<String, PasskeyError> {
    call(Kind::Create, options).await
}

pub(crate) async fn get(options: &str) -> Result<String, PasskeyError> {
    call(Kind::Get, options).await
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Create,
    Get,
}

fn prop(target: &JsValue, key: &str) -> JsValue {
    Reflect::get(target, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

fn set_prop(target: &JsValue, key: &str, value: &JsValue) {
    let _ = Reflect::set(target, &JsValue::from_str(key), value);
}

/// `target[key](args…)`, when it is a function.
fn invoke(target: &JsValue, key: &str, args: &[JsValue]) -> Option<Result<JsValue, JsValue>> {
    let function = prop(target, key).dyn_into::<Function>().ok()?;
    Some(function.apply(target, &args.iter().collect::<Array>()))
}

/// What a DOMException's name means here.
pub(crate) fn from_error_name(name: &str, message: String) -> PasskeyError {
    match name {
        "NotAllowedError" | "AbortError" => PasskeyError::Cancelled,
        "InvalidStateError" => PasskeyError::AlreadyRegistered,
        "NotSupportedError" => PasskeyError::Unsupported,
        _ => PasskeyError::Failed(format!("{name}: {message}")),
    }
}

fn failed(error: JsValue) -> PasskeyError {
    let name = prop(&error, "name").as_string().unwrap_or_default();
    let message = prop(&error, "message")
        .as_string()
        .unwrap_or_else(|| format!("{error:?}"));
    from_error_name(&name, message)
}

async fn call(kind: Kind, json: &str) -> Result<String, PasskeyError> {
    let window = web_sys::window().ok_or(PasskeyError::Unsupported)?;
    let class = prop(&window, "PublicKeyCredential");
    let credentials = prop(&window.navigator(), "credentials");
    if class.is_undefined() || credentials.is_undefined() {
        return Err(PasskeyError::Unsupported);
    }
    let parsed =
        js_sys::JSON::parse(json).map_err(|_| PasskeyError::InvalidOptions("not JSON".into()))?;
    let parser = match kind {
        Kind::Create => "parseCreationOptionsFromJSON",
        Kind::Get => "parseRequestOptionsFromJSON",
    };
    let public_key = match invoke(&class, parser, std::slice::from_ref(&parsed)) {
        Some(result) => result.map_err(|error| {
            PasskeyError::InvalidOptions(
                prop(&error, "message")
                    .as_string()
                    .unwrap_or_else(|| format!("{error:?}")),
            )
        })?,
        None => {
            to_bytes_in_place(kind, &parsed)?;
            parsed
        }
    };
    let argument = Object::new();
    set_prop(&argument, "publicKey", &public_key);
    let method = match kind {
        Kind::Create => "create",
        Kind::Get => "get",
    };
    let promise = invoke(&credentials, method, &[argument.into()])
        .ok_or(PasskeyError::Unsupported)?
        .map_err(failed)?;
    let credential = JsFuture::from(js_sys::Promise::from(promise))
        .await
        .map_err(failed)?;
    if credential.is_null() || credential.is_undefined() {
        return Err(PasskeyError::Cancelled);
    }
    if !prop(&credential, "toJSON").is_undefined() {
        return js_sys::JSON::stringify(&credential)
            .map(String::from)
            .map_err(failed);
    }
    Ok(written_out(kind, &credential))
}

/// The options' base64url fields as bytes, for a browser without `parse…FromJSON`.
fn to_bytes_in_place(kind: Kind, options: &JsValue) -> Result<(), PasskeyError> {
    let bytes = |target: &JsValue, key: &str| -> Result<(), PasskeyError> {
        let text = prop(target, key);
        let Some(text) = text.as_string() else {
            return Ok(());
        };
        let decoded = crate::base64url::decode(&text)
            .ok_or_else(|| PasskeyError::InvalidOptions(format!("{key} is not base64url")))?;
        set_prop(target, key, &Uint8Array::from(decoded.as_slice()).into());
        Ok(())
    };
    bytes(options, "challenge")?;
    let list = match kind {
        Kind::Create => {
            bytes(&prop(options, "user"), "id")?;
            "excludeCredentials"
        }
        Kind::Get => "allowCredentials",
    };
    if let Ok(list) = prop(options, list).dyn_into::<Array>() {
        for descriptor in list.iter() {
            bytes(&descriptor, "id")?;
        }
    }
    Ok(())
}

/// An `ArrayBuffer` in base64url.
fn buffer(value: &JsValue) -> Option<String> {
    value
        .is_instance_of::<js_sys::ArrayBuffer>()
        .then(|| crate::base64url::encode(&Uint8Array::new(value).to_vec()))
}

/// The credential's JSON written out, for a browser whose credentials have no `toJSON`.
fn written_out(kind: Kind, credential: &JsValue) -> String {
    let response = prop(credential, "response");
    let field = |key: &str| buffer(&prop(&response, key));
    let called = |key: &str| invoke(&response, key, &[]).and_then(Result::ok);
    let mut body = serde_json::json!({
        "clientDataJSON": field("clientDataJSON"),
    });
    match kind {
        Kind::Create => {
            body["attestationObject"] = field("attestationObject").into();
            if let Some(data) = called("getAuthenticatorData").and_then(|d| buffer(&d)) {
                body["authenticatorData"] = data.into();
            }
            if let Some(key) = called("getPublicKey").and_then(|k| buffer(&k)) {
                body["publicKey"] = key.into();
            }
            if let Some(alg) = called("getPublicKeyAlgorithm").and_then(|a| a.as_f64()) {
                body["publicKeyAlgorithm"] = (alg as i64).into();
            }
            let transports: Vec<String> = called("getTransports")
                .and_then(|t| t.dyn_into::<Array>().ok())
                .map(|t| t.iter().filter_map(|t| t.as_string()).collect())
                .unwrap_or_default();
            body["transports"] = transports.into();
        }
        Kind::Get => {
            body["authenticatorData"] = field("authenticatorData").into();
            body["signature"] = field("signature").into();
            if let Some(handle) = field("userHandle") {
                body["userHandle"] = handle.into();
            }
        }
    }
    let id = prop(credential, "id").as_string().unwrap_or_default();
    let extensions = invoke(credential, "getClientExtensionResults", &[])
        .and_then(Result::ok)
        .and_then(|results| js_sys::JSON::stringify(&results).ok())
        .and_then(|text| serde_json::from_str(&String::from(text)).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    let mut json = serde_json::json!({
        "id": id.clone(),
        "rawId": buffer(&prop(credential, "rawId")).unwrap_or(id),
        "type": "public-key",
        "response": body,
        "clientExtensionResults": extensions,
    });
    if let Some(attachment) = prop(credential, "authenticatorAttachment").as_string() {
        json["authenticatorAttachment"] = attachment.into();
    }
    json.to_string()
}

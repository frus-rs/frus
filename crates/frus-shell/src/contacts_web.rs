// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The contact picker on the web** (milestone 935): the Contact Picker API's
//! `navigator.contacts.select`, reached through `js_sys::Reflect` because `web-sys` keeps it
//! behind its unstable-API flag. Only Chrome on Android has it, and only from a tap.

use js_sys::{Array, Function, Object, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::contacts::{Contact, ContactsError, Field};

fn get(target: &JsValue, key: &str) -> JsValue {
    Reflect::get(target, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

/// `navigator.contacts`, when the browser has it.
fn manager() -> Option<JsValue> {
    let navigator = get(&js_sys::global(), "navigator");
    let contacts = get(&navigator, "contacts");
    (!contacts.is_undefined() && !contacts.is_null()).then_some(contacts)
}

pub(crate) fn is_supported() -> bool {
    manager().is_some()
}

/// The browser's name for `field`.
fn property(field: Field) -> &'static str {
    match field {
        Field::Name => "name",
        Field::Phone => "tel",
        Field::Email => "email",
        Field::Address => "address",
    }
}

/// The strings of a JS array of strings.
fn strings(value: &JsValue) -> Vec<String> {
    Array::from(value)
        .iter()
        .filter_map(|item| item.as_string())
        .filter(|text| !text.trim().is_empty())
        .collect()
}

/// A `ContactAddress` as one text: its lines, then city, region, code and country.
fn address_text(address: &JsValue) -> Option<String> {
    let mut parts = strings(&get(address, "addressLine"));
    let place: Vec<String> = ["city", "region", "postalCode", "country"]
        .into_iter()
        .filter_map(|key| get(address, key).as_string())
        .filter(|text| !text.trim().is_empty())
        .collect();
    if !place.is_empty() {
        parts.push(place.join(" "));
    }
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn contact_of(info: &JsValue) -> Contact {
    Contact {
        name: strings(&get(info, "name")).into_iter().next(),
        phones: strings(&get(info, "tel")),
        emails: strings(&get(info, "email")),
        addresses: Array::from(&get(info, "address"))
            .iter()
            .filter_map(|address| address_text(&address))
            .collect(),
    }
}

fn failure(error: JsValue) -> ContactsError {
    let name = get(&error, "name").as_string().unwrap_or_default();
    let message = get(&error, "message")
        .as_string()
        .or_else(|| error.as_string())
        .unwrap_or_else(|| "unknown error".into());
    match name.as_str() {
        "InvalidStateError" => ContactsError::Busy,
        _ => ContactsError::Failed(format!("{name}: {message}")),
    }
}

pub(crate) async fn pick(fields: &[Field]) -> Result<Option<Contact>, ContactsError> {
    let manager = manager().ok_or(ContactsError::Unsupported)?;
    // Only the properties this browser offers: asking for another one throws.
    let offered = match get(&manager, "getProperties").dyn_into::<Function>() {
        Ok(function) => match function.call0(&manager).map(Promise::from) {
            Ok(promise) => JsFuture::from(promise)
                .await
                .map(|list| strings(&list))
                .unwrap_or_default(),
            Err(_) => Vec::new(),
        },
        Err(_) => Vec::new(),
    };
    let asked: Array = fields
        .iter()
        .map(|field| property(*field))
        .filter(|name| offered.is_empty() || offered.iter().any(|known| known == name))
        .map(JsValue::from_str)
        .collect();
    if asked.length() == 0 {
        return Err(ContactsError::Unsupported);
    }
    let options = Object::new();
    let _ = Reflect::set(&options, &"multiple".into(), &JsValue::FALSE);
    let select: Function = get(&manager, "select")
        .dyn_into()
        .map_err(|_| ContactsError::Unsupported)?;
    let promise = select
        .call2(&manager, &asked, &options)
        .map_err(failure)?
        .dyn_into::<Promise>()
        .map_err(failure)?;
    let picked = JsFuture::from(promise).await.map_err(failure)?;
    Ok(Array::from(&picked)
        .iter()
        .next()
        .map(|info| contact_of(&info)))
}

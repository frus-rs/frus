// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **NFC on the web** (milestone 934): Web NFC's `NDEFReader`, reached through `js_sys::Reflect`
//! because `web-sys` keeps it behind its unstable-API flag, which every application would then
//! have to build with.
//!
//! The browser hands records already parsed (a text's words, an address whole), so each is put
//! back into the NDEF record it came from, and a message to write is taken apart the same way.

use std::cell::RefCell;
use std::sync::Arc;

use js_sys::{Array, Function, Object, Reflect, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

use crate::nfc::{self, Availability, NdefMessage, NdefRecord, NfcError, Tag, Tnf, WriteSlot};

/// A scan in progress: what stops it, and the closures the reader calls.
struct Scan {
    abort: JsValue,
    _reading: Closure<dyn FnMut(JsValue)>,
}

thread_local! {
    static SCAN: RefCell<Option<Scan>> = const { RefCell::new(None) };
    static WRITE: RefCell<Option<JsValue>> = const { RefCell::new(None) };
}

fn global(name: &str) -> Option<Function> {
    Reflect::get(&js_sys::global(), &JsValue::from_str(name))
        .ok()?
        .dyn_into()
        .ok()
}

fn new(name: &str) -> Option<JsValue> {
    Reflect::construct(&global(name)?, &Array::new()).ok()
}

fn set(target: &JsValue, key: &str, value: &JsValue) {
    let _ = Reflect::set(target, &JsValue::from_str(key), value);
}

fn get(target: &JsValue, key: &str) -> JsValue {
    Reflect::get(target, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

fn call(target: &JsValue, method: &str, args: &[&JsValue]) -> Result<JsValue, JsValue> {
    let function: Function = get(target, method).dyn_into()?;
    let args: Array = args.iter().copied().collect();
    function.apply(target, &args)
}

/// An `AbortController`'s `{ signal }`, the options both `scan` and `write` take.
fn signal_of(controller: &JsValue) -> JsValue {
    let options = Object::new();
    set(&options, "signal", &get(controller, "signal"));
    options.into()
}

/// What a refused promise means.
fn error_of(error: &JsValue) -> NfcError {
    let name = get(error, "name").as_string().unwrap_or_default();
    match name.as_str() {
        "NotAllowedError" => NfcError::PermissionDenied,
        "NotSupportedError" => NfcError::Unsupported,
        "NotReadableError" => NfcError::Disabled,
        "NetworkError" => NfcError::Lost,
        _ => NfcError::Failed(
            get(error, "message")
                .as_string()
                .unwrap_or_else(|| format!("{error:?}")),
        ),
    }
}

pub(crate) fn availability() -> Availability {
    if global("NDEFReader").is_some() {
        Availability::Enabled
    } else {
        Availability::Unsupported
    }
}

pub(crate) fn open_settings() -> bool {
    false
}

#[inline(never)]
pub(crate) fn listen(on: bool) {
    let previous = SCAN.with(|scan| scan.borrow_mut().take());
    if let Some(previous) = previous {
        let _ = call(&previous.abort, "abort", &[]);
    }
    if !on {
        return;
    }
    let (Some(reader), Some(abort)) = (new("NDEFReader"), new("AbortController")) else {
        nfc::fail(NfcError::Unsupported);
        return;
    };
    let reading = Closure::wrap(Box::new(|event: JsValue| {
        nfc::deliver(tag_of(&event));
    }) as Box<dyn FnMut(JsValue)>);
    set(&reader, "onreading", reading.as_ref());
    let started = call(&reader, "scan", &[&signal_of(&abort)]);
    SCAN.with(|scan| {
        *scan.borrow_mut() = Some(Scan {
            abort,
            _reading: reading,
        })
    });
    match started.and_then(|promise| promise.dyn_into::<js_sys::Promise>()) {
        Ok(promise) => wasm_bindgen_futures::spawn_local(async move {
            if let Err(error) = wasm_bindgen_futures::JsFuture::from(promise).await {
                if get(&error, "name").as_string().as_deref() != Some("AbortError") {
                    nfc::fail(error_of(&error));
                }
            }
        }),
        Err(error) => nfc::fail(error_of(&error)),
    }
}

#[inline(never)]
pub(crate) fn write(message: &NdefMessage, slot: Arc<WriteSlot>) {
    let records = match records_of(message) {
        Ok(records) => records,
        Err(error) => {
            slot.answer(Err(error));
            return;
        }
    };
    let (Some(reader), Some(abort)) = (new("NDEFReader"), new("AbortController")) else {
        slot.answer(Err(NfcError::Unsupported));
        return;
    };
    let content = Object::new();
    set(&content, "records", &records);
    WRITE.with(|write| *write.borrow_mut() = Some(abort.clone()));
    let started = call(&reader, "write", &[&content, &signal_of(&abort)])
        .and_then(|promise| promise.dyn_into::<js_sys::Promise>());
    match started {
        Ok(promise) => wasm_bindgen_futures::spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(_) => nfc::written(Ok(())),
                Err(error) if get(&error, "name").as_string().as_deref() == Some("AbortError") => {}
                Err(error) => nfc::written(Err(error_of(&error))),
            }
        }),
        Err(error) => slot.answer(Err(error_of(&error))),
    }
}

#[inline(never)]
pub(crate) fn cancel_write() {
    if let Some(abort) = WRITE.with(|write| write.borrow_mut().take()) {
        let _ = call(&abort, "abort", &[]);
    }
}

/// A reading event's tag: its serial number and its records.
fn tag_of(event: &JsValue) -> Tag {
    let serial = get(event, "serialNumber").as_string().unwrap_or_default();
    let records = get(&get(event, "message"), "records");
    let message = records
        .dyn_ref::<Array>()
        .map(|records| NdefMessage::new(records.iter().filter_map(|r| record_of(&r)).collect()))
        .filter(|message| !message.records.is_empty());
    Tag {
        id: serial_bytes(&serial),
        technologies: Vec::new(),
        message,
        ndef: None,
    }
}

/// `"04:a2:2b"` as bytes; nothing for what is not hexadecimal.
fn serial_bytes(serial: &str) -> Vec<u8> {
    serial
        .split(':')
        .filter(|part| !part.is_empty())
        .map(|part| u8::from_str_radix(part, 16))
        .collect::<Result<_, _>>()
        .unwrap_or_default()
}

/// A record's data, as bytes.
fn data_of(record: &JsValue) -> Vec<u8> {
    let data = get(record, "data");
    if data.is_null() || data.is_undefined() {
        return Vec::new();
    }
    let buffer = get(&data, "buffer");
    let offset = get(&data, "byteOffset").as_f64().unwrap_or(0.0) as u32;
    let length = get(&data, "byteLength").as_f64().unwrap_or(0.0) as u32;
    Uint8Array::new_with_byte_offset_and_length(&buffer, offset, length).to_vec()
}

/// A record the browser parsed, as the NDEF record it came from.
fn record_of(record: &JsValue) -> Option<NdefRecord> {
    let kind = get(record, "recordType").as_string()?;
    let data = data_of(record);
    let nested = || -> Vec<u8> {
        call(record, "toRecords", &[])
            .ok()
            .and_then(|records| records.dyn_into::<Array>().ok())
            .map(|records| {
                NdefMessage::new(records.iter().filter_map(|r| record_of(&r)).collect()).to_bytes()
            })
            .unwrap_or_default()
    };
    let mut out = match kind.as_str() {
        "empty" => NdefRecord::new(Tnf::Empty, Vec::new(), Vec::new()),
        "text" => {
            let lang = get(record, "lang").as_string().unwrap_or_default();
            let lang = &lang.as_bytes()[..lang.len().min(63)];
            let utf16 = get(record, "encoding")
                .as_string()
                .is_some_and(|encoding| encoding.starts_with("utf-16"));
            let mut payload = vec![lang.len() as u8 | if utf16 { 0x80 } else { 0 }];
            payload.extend_from_slice(lang);
            payload.extend_from_slice(&data);
            NdefRecord::new(Tnf::WellKnown, b"T".to_vec(), payload)
        }
        "url" => NdefRecord::uri(&String::from_utf8_lossy(&data)),
        "absolute-url" => NdefRecord::new(Tnf::AbsoluteUri, data, Vec::new()),
        "mime" => NdefRecord::new(
            Tnf::Media,
            get(record, "mediaType").as_string().unwrap_or_default(),
            data,
        ),
        "unknown" => NdefRecord::new(Tnf::Unknown, Vec::new(), data),
        "smart-poster" => NdefRecord::new(Tnf::WellKnown, b"Sp".to_vec(), nested()),
        local if local.starts_with(':') => {
            NdefRecord::new(Tnf::WellKnown, local.as_bytes()[1..].to_vec(), data)
        }
        external => {
            let payload = if data.is_empty() { nested() } else { data };
            NdefRecord::new(Tnf::External, external.as_bytes().to_vec(), payload)
        }
    };
    out.id = get(record, "id")
        .as_string()
        .unwrap_or_default()
        .into_bytes();
    Some(out)
}

/// A message as the browser writes it: an array of record descriptions.
fn records_of(message: &NdefMessage) -> Result<JsValue, NfcError> {
    let records = Array::new();
    for record in &message.records {
        records.push(&record_init(record)?);
    }
    Ok(records.into())
}

/// One record as the browser writes it.
fn record_init(record: &NdefRecord) -> Result<JsValue, NfcError> {
    let init = Object::new();
    let text = |s: &str| JsValue::from_str(s);
    let bytes = |b: &[u8]| -> JsValue { Uint8Array::from(b).into() };
    let kind = String::from_utf8_lossy(&record.record_type).into_owned();
    match record.tnf {
        Tnf::Empty => set(&init, "recordType", &text("empty")),
        Tnf::WellKnown if record.record_type == b"T" => {
            let (words, lang) = record.text_and_lang().ok_or(NfcError::Failed(
                "a text record without its language".into(),
            ))?;
            set(&init, "recordType", &text("text"));
            set(&init, "lang", &text(&lang));
            set(&init, "encoding", &text("utf-8"));
            set(&init, "data", &text(&words));
        }
        Tnf::WellKnown if record.record_type == b"U" => {
            set(&init, "recordType", &text("url"));
            set(&init, "data", &text(&record.as_uri().unwrap_or_default()));
        }
        Tnf::WellKnown if record.record_type == b"Sp" => {
            let inner = NdefMessage::from_bytes(&record.payload)
                .map_err(|err| NfcError::Failed(format!("a smart poster's records: {err}")))?;
            let nested = Object::new();
            set(&nested, "records", &records_of(&inner)?);
            set(&init, "recordType", &text("smart-poster"));
            set(&init, "data", &nested);
        }
        Tnf::WellKnown => {
            set(&init, "recordType", &text(&format!(":{kind}")));
            set(&init, "data", &bytes(&record.payload));
        }
        Tnf::Media => {
            set(&init, "recordType", &text("mime"));
            set(&init, "mediaType", &text(&kind));
            set(&init, "data", &bytes(&record.payload));
        }
        Tnf::AbsoluteUri => {
            set(&init, "recordType", &text("absolute-url"));
            set(&init, "data", &text(&kind));
        }
        Tnf::External => {
            set(&init, "recordType", &text(&kind));
            set(&init, "data", &bytes(&record.payload));
        }
        Tnf::Unknown => {
            set(&init, "recordType", &text("unknown"));
            set(&init, "data", &bytes(&record.payload));
        }
        Tnf::Unchanged => {
            return Err(NfcError::Failed(
                "a chunk of a record cannot be written alone".into(),
            ))
        }
    }
    if !record.id.is_empty() {
        set(&init, "id", &text(&String::from_utf8_lossy(&record.id)));
    }
    Ok(init.into())
}

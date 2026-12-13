// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Bluetooth Low Energy on the web** (milestone 940): Web Bluetooth, `navigator.bluetooth`.
//!
//! A page cannot scan freely: `requestDevice` opens the browser's chooser, which lists the
//! devices the filter keeps, and answers the one the person picks. So each scan's next device
//! is one chooser. The device objects the chooser gave are kept here by their identifier, as
//! the browser only connects to those.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use js_sys::{Array, Function, Object, Reflect, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::ble::{
    Advertisement, Availability, BleError, Characteristic, DeviceId, Feed, Properties, ScanFilter,
    Service, Uuid,
};

/// Each next device of a scan is a chooser of its own.
pub(crate) const ONE_DEVICE_PER_SCAN: bool = true;

thread_local! {
    /// The devices the chooser gave, by identifier.
    static DEVICES: RefCell<HashMap<String, JsValue>> = RefCell::new(HashMap::new());
}

fn prop(target: &JsValue, key: &str) -> JsValue {
    Reflect::get(target, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

fn set_prop(target: &JsValue, key: &str, value: &JsValue) {
    let _ = Reflect::set(target, &JsValue::from_str(key), value);
}

/// `target[key](args…)`'s promise, awaited.
async fn call(target: &JsValue, key: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let function = prop(target, key)
        .dyn_into::<Function>()
        .map_err(|_| JsValue::from_str(&format!("no {key}")))?;
    let promise = function.apply(target, &args.iter().collect::<Array>())?;
    JsFuture::from(js_sys::Promise::resolve(&promise)).await
}

fn bluetooth() -> Option<JsValue> {
    let navigator = web_sys::window()?.navigator();
    let bluetooth = prop(&navigator, "bluetooth");
    (!bluetooth.is_undefined()).then_some(bluetooth)
}

pub(crate) fn availability() -> Availability {
    if bluetooth().is_some() {
        Availability::Enabled
    } else {
        Availability::Unsupported
    }
}

/// A DOMException's name, as an error of `request`: a device request, or an operation.
pub(crate) fn from_error_name(name: &str, message: &str, request: bool) -> BleError {
    match name {
        // The person closed the chooser, or nothing was in reach to pick.
        "NotFoundError" if request => BleError::Cancelled,
        "NotFoundError" => BleError::NotFound,
        "SecurityError" | "NotAllowedError" => BleError::PermissionDenied,
        "NotSupportedError" => BleError::Unsupported,
        "NetworkError" => BleError::Disconnected,
        "InvalidStateError" => BleError::Disconnected,
        _ => BleError::Failed(format!("{name}: {message}")),
    }
}

fn failed(error: &JsValue, request: bool) -> BleError {
    let name = prop(error, "name").as_string().unwrap_or_default();
    let message = prop(error, "message")
        .as_string()
        .unwrap_or_else(|| format!("{error:?}"));
    from_error_name(&name, &message, request)
}

fn uuid_text(uuid: Uuid) -> JsValue {
    JsValue::from_str(&uuid.to_string())
}

fn uuid_of(target: &JsValue) -> Option<Uuid> {
    prop(target, "uuid")
        .as_string()
        .as_deref()
        .and_then(Uuid::parse)
}

/// The options of `requestDevice` for `filter`: one filter per service, each with the name
/// prefix if any; a name prefix alone; or every device.
pub(crate) fn request_options(filter: &ScanFilter) -> JsValue {
    let options = Object::new();
    let filters = Array::new();
    let prefix = filter.name_prefix.as_deref().map(JsValue::from_str);
    for &service in &filter.services {
        let one = Object::new();
        set_prop(&one, "services", &Array::of1(&uuid_text(service)));
        if let Some(prefix) = &prefix {
            set_prop(&one, "namePrefix", prefix);
        }
        filters.push(&one);
    }
    if filter.services.is_empty() {
        if let Some(prefix) = &prefix {
            let one = Object::new();
            set_prop(&one, "namePrefix", prefix);
            filters.push(&one);
        }
    }
    if filters.length() == 0 {
        set_prop(&options, "acceptAllDevices", &JsValue::TRUE);
    } else {
        set_prop(&options, "filters", &filters);
    }
    let optional: Array = filter
        .optional_services
        .iter()
        .chain(&filter.services)
        .map(|&uuid| uuid_text(uuid))
        .collect();
    set_prop(&options, "optionalServices", &optional);
    options.into()
}

/// A chooser open; nothing to stop when dropped: the browser closes it with the page.
pub(crate) struct Scanning;

#[inline(never)]
pub(crate) fn scan(
    filter: &ScanFilter,
    feed: Arc<Feed<Advertisement>>,
) -> Result<Scanning, BleError> {
    let bluetooth = bluetooth().ok_or(BleError::Unsupported)?;
    let options = request_options(filter);
    wasm_bindgen_futures::spawn_local(async move {
        match call(&bluetooth, "requestDevice", &[options]).await {
            Ok(device) => {
                let id = prop(&device, "id").as_string().unwrap_or_default();
                let mut ad = Advertisement::new(DeviceId(id.clone()));
                ad.name = prop(&device, "name").as_string();
                DEVICES.with(|devices| devices.borrow_mut().insert(id, device));
                feed.push(ad);
            }
            Err(error) => feed.end(failed(&error, true)),
        }
    });
    Ok(Scanning)
}

pub(crate) struct Connection {
    device: JsValue,
    server: JsValue,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Ok(disconnect) = prop(&self.server, "disconnect").dyn_into::<Function>() {
            let _ = disconnect.call0(&self.server);
        }
    }
}

pub(crate) async fn connect(device: &DeviceId) -> Result<Connection, BleError> {
    let device = DEVICES
        .with(|devices| devices.borrow().get(device.as_str()).cloned())
        .ok_or(BleError::NotFound)?;
    let gatt = prop(&device, "gatt");
    if gatt.is_undefined() {
        return Err(BleError::Unsupported);
    }
    let server = call(&gatt, "connect", &[])
        .await
        .map_err(|e| failed(&e, false))?;
    Ok(Connection { device, server })
}

/// The bytes of a `DataView`.
fn view_bytes(view: &JsValue) -> Vec<u8> {
    let buffer = prop(view, "buffer");
    let offset = prop(view, "byteOffset").as_f64().unwrap_or(0.0) as u32;
    let length = prop(view, "byteLength").as_f64().unwrap_or(0.0) as u32;
    if buffer.is_undefined() {
        return Vec::new();
    }
    Uint8Array::new_with_byte_offset_and_length(&buffer, offset, length).to_vec()
}

pub(crate) fn properties_of(characteristic: &JsValue) -> Properties {
    let p = prop(characteristic, "properties");
    let flag = |key: &str| prop(&p, key).as_bool().unwrap_or(false);
    let mut bits = 0;
    for (key, bit) in [
        ("read", 0x02),
        ("writeWithoutResponse", 0x04),
        ("write", 0x08),
        ("notify", 0x10),
        ("indicate", 0x20),
    ] {
        if flag(key) {
            bits |= bit;
        }
    }
    Properties::from_bits(bits)
}

impl Connection {
    async fn service(&self, uuid: Uuid) -> Result<JsValue, BleError> {
        call(&self.server, "getPrimaryService", &[uuid_text(uuid)])
            .await
            .map_err(|e| match failed(&e, false) {
                // Not on the device, or not named in the filter: either way not this page's.
                BleError::NotFound | BleError::PermissionDenied => BleError::NoService(uuid),
                other => other,
            })
    }

    async fn characteristic(
        &self,
        service: Uuid,
        characteristic: Uuid,
    ) -> Result<JsValue, BleError> {
        let service = self.service(service).await?;
        call(&service, "getCharacteristic", &[uuid_text(characteristic)])
            .await
            .map_err(|e| match failed(&e, false) {
                BleError::NotFound => BleError::NoCharacteristic(characteristic),
                other => other,
            })
    }

    pub(crate) async fn services(&self) -> Result<Vec<Service>, BleError> {
        let services = call(&self.server, "getPrimaryServices", &[])
            .await
            .map_err(|e| failed(&e, false))?;
        let mut out = Vec::new();
        for service in Array::from(&services).iter() {
            let Some(uuid) = uuid_of(&service) else {
                continue;
            };
            let mut characteristics = Vec::new();
            // A service with none answers NotFoundError.
            if let Ok(found) = call(&service, "getCharacteristics", &[]).await {
                for c in Array::from(&found).iter() {
                    if let Some(c_uuid) = uuid_of(&c) {
                        characteristics.push(Characteristic {
                            uuid: c_uuid,
                            properties: properties_of(&c),
                        });
                    }
                }
            }
            out.push(Service {
                uuid,
                characteristics,
            });
        }
        Ok(out)
    }

    pub(crate) async fn read(
        &self,
        service: Uuid,
        characteristic: Uuid,
    ) -> Result<Vec<u8>, BleError> {
        let c = self.characteristic(service, characteristic).await?;
        if !properties_of(&c).read {
            return Err(BleError::NotPermitted);
        }
        let view = call(&c, "readValue", &[])
            .await
            .map_err(|e| failed(&e, false))?;
        Ok(view_bytes(&view))
    }

    pub(crate) async fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        value: &[u8],
        with_response: bool,
    ) -> Result<(), BleError> {
        let c = self.characteristic(service, characteristic).await?;
        let allowed = properties_of(&c);
        if !(if with_response {
            allowed.write
        } else {
            allowed.write_without_response
        }) {
            return Err(BleError::NotPermitted);
        }
        let data: JsValue = Uint8Array::from(value).into();
        let method = if with_response {
            "writeValueWithResponse"
        } else {
            "writeValueWithoutResponse"
        };
        // Browsers older than those two methods only have `writeValue`.
        let method = if prop(&c, method).is_function() {
            method
        } else {
            "writeValue"
        };
        call(&c, method, &[data])
            .await
            .map(|_| ())
            .map_err(|e| failed(&e, false))
    }

    pub(crate) async fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
        feed: Arc<Feed<Vec<u8>>>,
    ) -> Result<Subscription, BleError> {
        let c = self.characteristic(service, characteristic).await?;
        let allowed = properties_of(&c);
        if !(allowed.notify || allowed.indicate) {
            return Err(BleError::NotPermitted);
        }
        let values = {
            let feed = feed.clone();
            Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
                let target = prop(&event, "target");
                feed.push(view_bytes(&prop(&target, "value")));
            })
        };
        let lost = Closure::<dyn FnMut(JsValue)>::new(move |_| feed.end(BleError::Disconnected));
        let add = |target: &JsValue, name: &str, f: &Closure<dyn FnMut(JsValue)>| {
            if let Ok(add) = prop(target, "addEventListener").dyn_into::<Function>() {
                let _ = add.call2(target, &JsValue::from_str(name), f.as_ref());
            }
        };
        add(&c, "characteristicvaluechanged", &values);
        add(&self.device, "gattserverdisconnected", &lost);
        let subscription = Subscription {
            characteristic: c.clone(),
            device: self.device.clone(),
            values,
            lost,
        };
        call(&c, "startNotifications", &[])
            .await
            .map_err(|e| failed(&e, false))?;
        Ok(subscription)
    }
}

/// A characteristic followed; dropped, its listeners go and notifications stop.
pub(crate) struct Subscription {
    characteristic: JsValue,
    device: JsValue,
    values: Closure<dyn FnMut(JsValue)>,
    lost: Closure<dyn FnMut(JsValue)>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let remove = |target: &JsValue, name: &str, f: &Closure<dyn FnMut(JsValue)>| {
            if let Ok(remove) = prop(target, "removeEventListener").dyn_into::<Function>() {
                let _ = remove.call2(target, &JsValue::from_str(name), f.as_ref());
            }
        };
        remove(
            &self.characteristic,
            "characteristicvaluechanged",
            &self.values,
        );
        remove(&self.device, "gattserverdisconnected", &self.lost);
        if let Ok(stop) = prop(&self.characteristic, "stopNotifications").dyn_into::<Function>() {
            let _ = stop.call0(&self.characteristic);
        }
    }
}

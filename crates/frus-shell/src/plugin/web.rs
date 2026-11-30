// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The web side of the connector (milestone 863): a JavaScript object of the plugin's.
//!
//! The plugin's `[package.metadata.frus.plugin.web]` names it (`handler = "batteryPlugin"`)
//! and ships the script defining it (`scripts`); `frus build web` and `frus run -d web` add the
//! scripts to the page and record the name in `globalThis.__frusPlugins`, keyed by the
//! plugin's name. A call runs the object's method of the same name with the arguments as
//! JavaScript values; what it returns, or what its promise resolves to, is the answer. Values
//! are converted directly, with no encoding: the page has one thread and one heap.
//!
//! ```js
//! globalThis.batteryPlugin = {
//!   async level() { return (await navigator.getBattery()).level; },
//!   // Events: called at the first subscriber; returns what stops it.
//!   listen(event, sink) {
//!     const id = setInterval(() => sink.success(Date.now()), 1000);
//!     return () => clearInterval(id);
//!   },
//! };
//! ```
//!
//! A thrown `{code, message, details}` (or an `Error`, whose name becomes the details) is the
//! caller's `PluginError`.

use std::cell::RefCell;
use std::collections::HashMap;

use js_sys::{Array, Function, Object, Reflect, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

use super::{Call, EventSink, Handler, PluginError, Reply, Value};

/// A plugin answered by its script's object.
pub(super) struct ScriptSide {
    plugin: String,
}

impl ScriptSide {
    pub(super) fn new(plugin: &str) -> Self {
        ScriptSide {
            plugin: plugin.to_owned(),
        }
    }

    /// The plugin's object: `globalThis[name]`, `name` being what the page recorded for it
    /// (a dotted path is followed).
    fn object(&self) -> Result<Object, PluginError> {
        let global = js_sys::global();
        let names = Reflect::get(&global, &"__frusPlugins".into()).unwrap_or(JsValue::UNDEFINED);
        let name = Reflect::get(&names, &self.plugin.as_str().into())
            .ok()
            .and_then(|n| n.as_string())
            .ok_or_else(|| {
                PluginError::unavailable(format!(
                    "the page names no script object for the plugin `{}` (its \
                     [package.metadata.frus.plugin.web] handler, added by `frus build web` and \
                     `frus run -d web`)",
                    self.plugin
                ))
            })?;
        let mut object: JsValue = global.into();
        for part in name.split('.') {
            object = Reflect::get(&object, &part.into()).unwrap_or(JsValue::UNDEFINED);
        }
        object.dyn_into::<Object>().map_err(|_| {
            PluginError::unavailable(format!(
                "`{name}`, the plugin `{}`'s script object, is not defined: did its script load?",
                self.plugin
            ))
        })
    }
}

/// What a page's object answers with when it throws.
fn thrown(value: JsValue) -> PluginError {
    let field = |name: &str| {
        Reflect::get(&value, &name.into())
            .ok()
            .filter(|v| !v.is_undefined())
    };
    if let Some(code) = field("code").and_then(|c| c.as_string()) {
        return PluginError {
            code,
            message: field("message")
                .and_then(|m| m.as_string())
                .unwrap_or_default(),
            details: field("details").map(from_js).unwrap_or_default(),
        };
    }
    if let Some(error) = value.dyn_ref::<js_sys::Error>() {
        return PluginError::exception(String::from(error.to_string()))
            .with_details(Value::String(String::from(error.name())));
    }
    PluginError::exception(value.as_string().unwrap_or_else(|| format!("{value:?}")))
}

impl Handler for ScriptSide {
    fn call(&self, call: Call, reply: Reply) {
        let object = match self.object() {
            Ok(object) => object,
            Err(error) => return reply.error(error),
        };
        let method = Reflect::get(&object, &call.method().into()).unwrap_or(JsValue::UNDEFINED);
        let Some(method) = method.dyn_ref::<Function>() else {
            return reply.error(PluginError::unimplemented(format!(
                "the plugin `{}`'s script object has no method `{}`",
                self.plugin,
                call.method()
            )));
        };
        let answer = match method.call1(&object, &to_js(call.value())) {
            Ok(answer) => answer,
            Err(error) => return reply.error(thrown(error)),
        };
        if answer.has_type::<js_sys::Promise>()
            || Reflect::has(&answer, &"then".into()).unwrap_or(false)
        {
            let promise = js_sys::Promise::resolve(&answer);
            wasm_bindgen_futures::spawn_local(async move {
                match wasm_bindgen_futures::JsFuture::from(promise).await {
                    Ok(value) => reply.value(from_js(value)),
                    Err(error) => reply.error(thrown(error)),
                }
            });
        } else {
            reply.value(from_js(answer));
        }
    }

    fn listen(&self, event: &str, sink: EventSink) {
        let fail = |error: PluginError| {
            sink.error(error);
            sink.end();
        };
        let object = match self.object() {
            Ok(object) => object,
            Err(error) => return fail(error),
        };
        let listen = Reflect::get(&object, &"listen".into()).unwrap_or(JsValue::UNDEFINED);
        let Some(listen) = listen.dyn_ref::<Function>() else {
            return fail(PluginError::unimplemented(format!(
                "the plugin `{}`'s script object has no `listen`",
                self.plugin
            )));
        };
        let js_sink = Object::new();
        let s = sink.clone();
        let success = Closure::<dyn Fn(JsValue)>::new(move |v: JsValue| s.value(from_js(v)));
        let s = sink.clone();
        let error = Closure::<dyn Fn(JsValue, JsValue, JsValue)>::new(
            move |code: JsValue, message: JsValue, details: JsValue| {
                s.error(PluginError {
                    code: code.as_string().unwrap_or_else(|| "error".into()),
                    message: message.as_string().unwrap_or_default(),
                    details: from_js(details),
                })
            },
        );
        let s = sink.clone();
        let end = Closure::<dyn Fn()>::new(move || s.end());
        let _ = Reflect::set(&js_sink, &"success".into(), success.as_ref());
        let _ = Reflect::set(&js_sink, &"error".into(), error.as_ref());
        let _ = Reflect::set(&js_sink, &"end".into(), end.as_ref());
        let key = (self.plugin.clone(), event.to_owned());
        // Kept before the call: the object may emit at once.
        LISTENING.with(|l| {
            l.borrow_mut().insert(
                key.clone(),
                Listening {
                    _closures: (success, error, end),
                    stop: None,
                },
            )
        });
        match listen.call2(&object, &event.into(), &js_sink) {
            Ok(stop) => {
                if let Ok(stop) = stop.dyn_into::<Function>() {
                    LISTENING.with(|l| {
                        if let Some(listening) = l.borrow_mut().get_mut(&key) {
                            listening.stop = Some(stop);
                        }
                    });
                }
            }
            Err(error) => fail(thrown(error)),
        }
    }

    fn cancel(&self, event: &str) {
        let key = (self.plugin.clone(), event.to_owned());
        let listening = LISTENING.with(|l| l.borrow_mut().remove(&key));
        if let Some(Listening {
            stop: Some(stop), ..
        }) = &listening
        {
            let _ = stop.call0(&JsValue::NULL);
        }
        if let Ok(object) = self.object() {
            if let Ok(cancel) = Reflect::get(&object, &"cancel".into())
                .unwrap_or(JsValue::UNDEFINED)
                .dyn_into::<Function>()
            {
                let _ = cancel.call1(&object, &event.into());
            }
        }
        // The closures go last: a stop function may still emit while it runs.
        drop(listening);
    }
}

type SinkClosures = (
    Closure<dyn Fn(JsValue)>,
    Closure<dyn Fn(JsValue, JsValue, JsValue)>,
    Closure<dyn Fn()>,
);

struct Listening {
    _closures: SinkClosures,
    stop: Option<Function>,
}

thread_local! {
    /// The sinks handed to script objects, by `(plugin, event)`, kept while listened to.
    static LISTENING: RefCell<HashMap<(String, String), Listening>> = RefCell::new(HashMap::new());
}

/// The largest integer a JavaScript number holds exactly.
const SAFE: i64 = (1 << 53) - 1;

/// A [`Value`] as a JavaScript value: an integer past 2^53 as a `BigInt`, bytes as a
/// `Uint8Array`, a map with text keys as an object (any other as a `Map`).
pub(super) fn to_js(value: &Value) -> JsValue {
    match value {
        Value::Null => JsValue::NULL,
        Value::Bool(b) => (*b).into(),
        Value::Int(i) if (-SAFE..=SAFE).contains(i) => (*i as f64).into(),
        Value::Int(i) => js_sys::BigInt::from(*i).into(),
        Value::Float(f) => (*f).into(),
        Value::String(s) => s.into(),
        Value::Bytes(b) => Uint8Array::from(b.as_slice()).into(),
        Value::List(items) => items.iter().map(to_js).collect::<Array>().into(),
        Value::Map(entries) if entries.iter().all(|(k, _)| matches!(k, Value::String(_))) => {
            let object = Object::new();
            for (k, v) in entries {
                let _ = Reflect::set(&object, &to_js(k), &to_js(v));
            }
            object.into()
        }
        Value::Map(entries) => {
            let map = js_sys::Map::new();
            for (k, v) in entries {
                map.set(&to_js(k), &to_js(v));
            }
            map.into()
        }
    }
}

/// A JavaScript value as a [`Value`]: a whole number as an integer, other numbers as floats,
/// `undefined` as null, an object as a map of its own enumerable keys.
pub(super) fn from_js(value: JsValue) -> Value {
    if value.is_null() || value.is_undefined() {
        return Value::Null;
    }
    if let Some(b) = value.as_bool() {
        return Value::Bool(b);
    }
    if let Some(f) = value.as_f64() {
        return if f.fract() == 0.0 && f.abs() <= SAFE as f64 {
            Value::Int(f as i64)
        } else {
            Value::Float(f)
        };
    }
    if value.is_bigint() {
        let text = value
            .dyn_ref::<js_sys::BigInt>()
            .and_then(|b| b.to_string(10).ok())
            .and_then(|s| s.as_string());
        let text = text.unwrap_or_default();
        return match text.parse::<i64>() {
            Ok(i) => Value::Int(i),
            Err(_) => Value::Float(text.parse::<f64>().unwrap_or(f64::NAN)),
        };
    }
    if let Some(s) = value.as_string() {
        return Value::String(s);
    }
    if let Some(bytes) = value.dyn_ref::<Uint8Array>() {
        return Value::Bytes(bytes.to_vec());
    }
    if let Some(buffer) = value.dyn_ref::<js_sys::ArrayBuffer>() {
        return Value::Bytes(Uint8Array::new(buffer).to_vec());
    }
    if Array::is_array(&value) {
        return Value::List(Array::from(&value).iter().map(from_js).collect());
    }
    if let Some(map) = value.dyn_ref::<js_sys::Map>() {
        let mut entries = Vec::new();
        map.for_each(&mut |v, k| entries.push((from_js(k), from_js(v))));
        return Value::Map(entries);
    }
    if let Some(date) = value.dyn_ref::<js_sys::Date>() {
        return Value::Float(date.get_time());
    }
    if let Some(object) = value.dyn_ref::<Object>() {
        return Value::Map(
            Object::entries(object)
                .iter()
                .map(|entry| {
                    let pair = Array::from(&entry);
                    (from_js(pair.get(0)), from_js(pair.get(1)))
                })
                .collect(),
        );
    }
    Value::Null
}

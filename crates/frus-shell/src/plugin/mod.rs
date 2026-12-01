// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Plugins: named, typed calls between Rust and the platform's own code** (milestone 863).
//!
//! A plugin is a crate (milestone 862: it declares its platform side in its `Cargo.toml`,
//! under `[package.metadata.frus.plugin.<platform>]`). This module is how its Rust talks to
//! that side: by **name**, with **typed** arguments and answers, on every platform.
//!
//! ```no_run
//! use frus_shell::plugin::{Plugin, PluginError};
//! # #[derive(serde::Deserialize)] struct Battery { level: f64 }
//!
//! static BATTERY: Plugin = Plugin::new("battery-plugin");
//!
//! async fn level() -> Result<f64, PluginError> {
//!     // A call: answered by the plugin's native side, decoded into the type asked for.
//!     BATTERY.invoke("level", &()).await
//! }
//!
//! async fn watch() {
//!     // A stream of events from the native side, delivered on the interface's thread.
//!     let mut changes = BATTERY.events::<Battery>("changed");
//!     while let Some(Ok(battery)) = changes.next().await {
//!         println!("{}", battery.level);
//!     }
//! }
//! ```
//!
//! # Who answers
//!
//! The plugin's name is its package's name. The first call finds the side that answers it:
//!
//! 1. a [`Handler`] in Rust, given to [`Plugin::with_handler`] or [`register`]ed: the
//!    Windows and Linux sides, a C or C++ library behind [`CHandler`], or a test's stand-in;
//! 2. otherwise the platform's runtime, which finds the class or object the plugin's
//!    `handler` key names (milestone 862's table):
//!    - **Android**: a Java or Kotlin class extending `dev.frus.plugin.FrusPlugin`, which frus
//!      compiles into the package with the plugin's sources; its calls run on Android's main
//!      thread;
//!    - **iOS and macOS**: a Swift class conforming to `FrusPluginHandler`, compiled and linked
//!      by the build on a Mac; its calls run on the main thread;
//!    - **the web**: a JavaScript object, `globalThis[handler]`, from a script the plugin
//!      ships; a method of the object answers each call, its promise awaited.
//!
//! No side found is a [`PluginError`] with the code `unavailable`; a side without the method
//! answers `unimplemented`.
//!
//! # The wire
//!
//! Arguments and answers are [`Value`]s, converted from and to `serde` types. Between Rust
//! and Java, Swift or C they travel in a compact binary format ([`codec`]): a version byte, then
//! tagged values, an integer in as few bytes as it needs. In the browser they are converted to
//! JavaScript values directly, with no encoding step.
//!
//! # Threads
//!
//! - [`Plugin::invoke`] may be called on any thread; its future is usually awaited by a task of
//!   the interface's thread (`spawn_local`, `StateHandle::spawn`).
//! - The native side answers on whatever thread it likes, once; the answer reaches the awaiting
//!   task through [`platform::channel`](crate::platform::channel), whose wake asks the window
//!   for a frame.
//! - Events are delivered the same way: a native side may emit from any thread, and the
//!   [`Events`] stream yields them, in order, to the task awaiting it.
//! - A native side that drops a call without answering is answered for: the call ends with
//!   the code `cancelled`, never hangs.
//!
//! # Hot paths
//!
//! The connector costs an encoding and a thread hop. A call made thousands of times a second
//! can go straight to the platform as before: `frus::platform::android::with_env` and
//! `app_class`, `objc2` (`frus::platform::apple`), `web_sys` (`frus::platform::web`), the
//! `windows` crate (`frus::platform::windows`).

mod cabi;
pub mod codec;
mod serde_value;
mod value;

#[cfg(android)]
mod android;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
#[cfg(web)]
mod web;

pub use cabi::{CEmitFn, CHandler, CReplyFn};
pub use serde_value::{from_value, to_value};
pub use value::Value;

use std::collections::HashMap;
use std::future::Future;
use std::marker::PhantomData;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::platform::{channel, Receiver, Sender};

// --- Errors ------------------------------------------------------------------------------

/// Why a plugin call failed: a **code** to match on, a **message** for people, and
/// **details** of any shape.
///
/// The native sides raise the same three fields (`result.error(code, message, details)` in
/// Java and Swift, a thrown `{code, message, details}` in JavaScript); a native exception left
/// uncaught arrives with the code `exception`, its text as the message and its class as the
/// details. frus's own codes are the constants on this type.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginError {
    /// What failed, for code to match on: the native side's own (`"no_battery"`) or one of
    /// frus's (`"unavailable"`, `"unimplemented"`...).
    pub code: String,
    /// What failed, for a person.
    pub message: String,
    /// Anything more the native side gave; [`Value::Null`] when nothing.
    pub details: Value,
}

impl PluginError {
    /// No side answers this plugin here: no handler registered, no runtime in the build, or
    /// a platform the plugin has no side for.
    pub const UNAVAILABLE: &'static str = "unavailable";
    /// The side answers the plugin but not this method or event.
    pub const UNIMPLEMENTED: &'static str = "unimplemented";
    /// The arguments or the answer could not be encoded, decoded, or converted to the type
    /// asked for.
    pub const CODEC: &'static str = "codec";
    /// The side dropped the call without answering.
    pub const CANCELLED: &'static str = "cancelled";
    /// The side threw (or panicked) instead of answering.
    pub const EXCEPTION: &'static str = "exception";
    /// The platform has no such capability (a desktop without a battery, a browser without
    /// the API).
    pub const UNSUPPORTED: &'static str = "unsupported";

    /// An error with its code and message, and no details.
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        PluginError {
            code: code.into(),
            message: message.into(),
            details: Value::Null,
        }
    }

    /// The same error with `details`.
    pub fn with_details(mut self, details: impl Into<Value>) -> Self {
        self.details = details.into();
        self
    }

    /// The details as a `serde` type.
    pub fn details_as<T: DeserializeOwned>(&self) -> Result<T, PluginError> {
        from_value(self.details.clone())
    }

    /// `unavailable`.
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(Self::UNAVAILABLE, message)
    }

    /// `unimplemented`.
    pub fn unimplemented(message: impl Into<String>) -> Self {
        Self::new(Self::UNIMPLEMENTED, message)
    }

    /// `unsupported`.
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(Self::UNSUPPORTED, message)
    }

    /// `codec`.
    pub fn codec(message: impl Into<String>) -> Self {
        Self::new(Self::CODEC, message)
    }

    /// `exception`.
    pub fn exception(message: impl Into<String>) -> Self {
        Self::new(Self::EXCEPTION, message)
    }

    /// The error as the map that crosses the wire: `{code, message, details}`.
    pub fn to_value(&self) -> Value {
        Value::map([
            ("code", Value::String(self.code.clone())),
            ("message", Value::String(self.message.clone())),
            ("details", self.details.clone()),
        ])
    }

    /// The error a `{code, message, details}` map holds; anything else is a `codec` error
    /// saying what came instead.
    pub fn from_value(value: Value) -> Self {
        match value.get("code").and_then(Value::as_str) {
            Some(code) => PluginError {
                code: code.to_owned(),
                message: value
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                details: value.get("details").cloned().unwrap_or_default(),
            },
            None => {
                PluginError::codec(format!("an error that is not {{code, message}}: {value:?}"))
            }
        }
    }
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PluginError {}

// --- The Rust side of a handler ------------------------------------------------------------

/// A plugin's side written in Rust: what answers its calls and its event subscriptions on a
/// platform with no other runtime (Windows, Linux), or anywhere it is [`register`]ed (a
/// test's stand-in).
///
/// ```
/// use frus_shell::plugin::{Call, EventSink, Handler, PluginError, Reply};
///
/// struct Battery;
///
/// impl Handler for Battery {
///     fn call(&self, call: Call, reply: Reply) {
///         match call.method() {
///             "level" => reply.ok(&0.42),
///             other => reply.error(PluginError::unimplemented(other)),
///         }
///     }
///
///     fn listen(&self, event: &str, sink: EventSink) {
///         // Keep the sink; emit from any thread with `sink.emit(&value)`.
///         # let _ = (event, sink);
///     }
/// }
/// ```
///
/// `call` runs on the thread that made the call (usually the interface's): it must not block.
/// Long work goes to a thread of its own, which answers through the [`Reply`] it takes along.
pub trait Handler: Send + Sync + 'static {
    /// Answers one call, now or later, from any thread, through `reply`.
    fn call(&self, call: Call, reply: Reply);

    /// The first subscriber to `event` arrived: start sending what happens to `sink`.
    /// Unimplemented by default: the stream ends with an `unimplemented` error.
    fn listen(&self, event: &str, sink: EventSink) {
        sink.error(PluginError::unimplemented(format!("no event `{event}`")));
        sink.end();
    }

    /// The last subscriber to `event` left: stop.
    fn cancel(&self, event: &str) {
        let _ = event;
    }
}

impl<F> Handler for F
where
    F: Fn(Call, Reply) + Send + Sync + 'static,
{
    fn call(&self, call: Call, reply: Reply) {
        self(call, reply)
    }
}

/// One call to a [`Handler`]: the method's name and its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    method: String,
    args: Value,
}

impl Call {
    /// A call of `method` with `args`.
    pub fn new(method: impl Into<String>, args: Value) -> Self {
        Call {
            method: method.into(),
            args,
        }
    }

    /// The method's name.
    pub fn method(&self) -> &str {
        &self.method
    }

    /// The arguments as a `serde` type.
    pub fn args<T: DeserializeOwned>(&self) -> Result<T, PluginError> {
        from_value(self.args.clone())
    }

    /// The arguments as they came.
    pub fn value(&self) -> &Value {
        &self.args
    }

    /// The argument `name` as a `serde` type, when the arguments are a map keyed by name (what
    /// a declared method with parameters sends, milestone 864). A missing one reads as null, so
    /// an `Option` parameter may be left out.
    pub fn arg<T: DeserializeOwned>(&self, name: &str) -> Result<T, PluginError> {
        let value = self.args.get(name).cloned().unwrap_or(Value::Null);
        from_value(value).map_err(|error| {
            PluginError::codec(format!(
                "the argument `{name}` of `{}`: {}",
                self.method, error.message
            ))
        })
    }
}

type Outcome = Result<Value, PluginError>;

/// The answer to one call, given once, from any thread.
///
/// Dropping it unanswered answers the call with the code `cancelled`: a caller never waits
/// forever on a side that forgot it.
pub struct Reply {
    sender: Option<Sender<Outcome>>,
}

impl Reply {
    fn new(sender: Sender<Outcome>) -> Self {
        Reply {
            sender: Some(sender),
        }
    }

    /// Answers with a `serde` value.
    pub fn ok<T: Serialize + ?Sized>(self, value: &T) {
        self.send(to_value(value));
    }

    /// Answers with a [`Value`].
    pub fn value(self, value: Value) {
        self.send(Ok(value));
    }

    /// Answers with an error.
    pub fn error(self, error: PluginError) {
        self.send(Err(error));
    }

    /// Answers with either.
    pub fn send(mut self, answer: Result<Value, PluginError>) {
        if let Some(sender) = self.sender.take() {
            sender.send(answer);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(sender) = self.sender.take() {
            sender.send(Err(if std::thread::panicking() {
                PluginError::exception("the plugin's handler panicked")
            } else {
                PluginError::new(
                    PluginError::CANCELLED,
                    "the plugin dropped the call without answering",
                )
            }));
        }
    }
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reply")
            .field("answered", &self.sender.is_none())
            .finish()
    }
}

/// Where a side sends one event stream's values: cheap to clone, used from any thread.
#[derive(Clone, Debug)]
pub struct EventSink {
    plugin: Arc<str>,
    event: Arc<str>,
}

impl EventSink {
    /// The sink of `plugin`'s `event`: what a native runtime hands its side.
    pub fn new(plugin: &str, event: &str) -> Self {
        EventSink {
            plugin: plugin.into(),
            event: event.into(),
        }
    }

    /// Sends a `serde` value to every subscriber.
    pub fn emit<T: Serialize + ?Sized>(&self, value: &T) {
        match to_value(value) {
            Ok(value) => self.value(value),
            Err(error) => self.error(error),
        }
    }

    /// Sends a [`Value`] to every subscriber.
    pub fn value(&self, value: Value) {
        deliver(&self.plugin, &self.event, Item::Data(value));
    }

    /// Sends an error to every subscriber; the stream goes on.
    pub fn error(&self, error: PluginError) {
        deliver(&self.plugin, &self.event, Item::Error(error));
    }

    /// Ends the stream: every subscriber's [`Events`] ends after what was sent before.
    pub fn end(&self) {
        deliver(&self.plugin, &self.event, Item::End);
    }

    /// Whether anyone is still subscribed: a side can stop work nobody waits for.
    pub fn is_open(&self) -> bool {
        lock()
            .topics
            .get(&(self.plugin.to_string(), self.event.to_string()))
            .is_some_and(|topic| !topic.subs.is_empty())
    }
}

// --- Typed sides (milestone 864) ------------------------------------------------------------

/// The answer to one call of a declared method, typed: what a Rust side written against a
/// `#[frus::plugin]` declaration is handed. Given once, from any thread; dropped unanswered,
/// the call ends `cancelled`, as with [`Reply`].
pub struct Answer<T: ?Sized> {
    reply: Reply,
    _answer: PhantomData<fn(&T)>,
}

impl<T: Serialize + ?Sized> Answer<T> {
    /// The typed answer through `reply`.
    pub fn new(reply: Reply) -> Self {
        Answer {
            reply,
            _answer: PhantomData,
        }
    }

    /// Answers with `value`.
    pub fn ok(self, value: &T) {
        self.reply.ok(value);
    }

    /// Answers with an error.
    pub fn error(self, error: PluginError) {
        self.reply.error(error);
    }

    /// Answers with either.
    pub fn send(self, answer: Result<&T, PluginError>) {
        match answer {
            Ok(value) => self.ok(value),
            Err(error) => self.error(error),
        }
    }

    /// The untyped reply underneath.
    pub fn into_reply(self) -> Reply {
        self.reply
    }
}

impl<T: ?Sized> std::fmt::Debug for Answer<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Answer").field(&self.reply).finish()
    }
}

/// Where a Rust side sends one declared event's values, typed: cheap to clone, used from any
/// thread. The typed face of [`EventSink`].
pub struct Emitter<T: ?Sized> {
    sink: EventSink,
    _item: PhantomData<fn(&T)>,
}

impl<T: Serialize + ?Sized> Emitter<T> {
    /// The typed emitter over `sink`.
    pub fn new(sink: EventSink) -> Self {
        Emitter {
            sink,
            _item: PhantomData,
        }
    }

    /// Sends `value` to every subscriber.
    pub fn emit(&self, value: &T) {
        self.sink.emit(value);
    }

    /// Sends an error to every subscriber; the stream goes on.
    pub fn error(&self, error: PluginError) {
        self.sink.error(error);
    }

    /// Ends the stream for every subscriber.
    pub fn end(&self) {
        self.sink.end();
    }

    /// Whether anyone is still subscribed.
    pub fn is_open(&self) -> bool {
        self.sink.is_open()
    }

    /// The untyped sink underneath.
    pub fn sink(&self) -> &EventSink {
        &self.sink
    }
}

impl<T: ?Sized> Clone for Emitter<T> {
    fn clone(&self) -> Self {
        Emitter {
            sink: self.sink.clone(),
            _item: PhantomData,
        }
    }
}

impl<T: ?Sized> std::fmt::Debug for Emitter<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Emitter").field(&self.sink).finish()
    }
}

// --- The registry --------------------------------------------------------------------------

#[derive(Debug)]
enum Item {
    Data(Value),
    Error(PluginError),
    End,
}

/// One event's subscribers, and whether its side was told to listen (and not yet to stop).
#[derive(Default)]
struct Topic {
    /// Each stream's number and sender.
    subs: Vec<(u64, Sender<Item>)>,
    listening: bool,
}

#[derive(Default)]
struct Registry {
    /// The side answering each plugin, found on its first call.
    handlers: HashMap<String, Arc<dyn Handler>>,
    /// The subscribers of each `(plugin, event)`.
    topics: HashMap<(String, String), Topic>,
    /// Calls handed to a native side by number, awaiting its answer.
    pending: HashMap<u64, Reply>,
}

static REGISTRY: Mutex<Option<Registry>> = Mutex::new(None);

/// One lock per `(plugin, event)`, taken around deciding to start or stop its side and telling
/// the side: a last subscriber leaving and a first one arriving at once are told in the order
/// they happened, so the side never ends stopped with a subscriber waiting. Never the
/// registry's lock: a side may emit while it starts.
static ORDER: Mutex<Option<OrderLocks>> = Mutex::new(None);

/// The ordering lock of each `(plugin, event)`.
type OrderLocks = HashMap<(String, String), Arc<Mutex<()>>>;

fn order(key: &(String, String)) -> Arc<Mutex<()>> {
    ORDER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .entry(key.clone())
        .or_default()
        .clone()
}
static NEXT: AtomicU64 = AtomicU64::new(1);

struct Guard(MutexGuard<'static, Option<Registry>>);

impl std::ops::Deref for Guard {
    type Target = Registry;
    fn deref(&self) -> &Registry {
        self.0.as_ref().expect("made in lock()")
    }
}

impl std::ops::DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut Registry {
        self.0.as_mut().expect("made in lock()")
    }
}

fn lock() -> Guard {
    let mut guard = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(Registry::default);
    Guard(guard)
}

fn next_id() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The arguments of a call as a map keyed by name, each converted on its own: the first
/// that did not convert is the error. What the functions a `#[frus::plugin]` declaration
/// generates send (milestone 864).
pub fn args<const N: usize>(
    entries: [(&str, Result<Value, PluginError>); N],
) -> Result<Value, PluginError> {
    let mut map = Vec::with_capacity(N);
    for (name, value) in entries {
        let value = value.map_err(|error| {
            PluginError::codec(format!("the argument `{name}`: {}", error.message))
        })?;
        map.push((Value::String(name.to_owned()), value));
    }
    Ok(Value::Map(map))
}

/// Makes `handler` the side answering `plugin` from now on, in place of any other (a
/// [`Plugin::with_handler`] one, the platform's runtime): how a plugin registers its Rust side
/// at start-up, or a test stands in for the platform.
pub fn register(plugin: &str, handler: impl Handler) {
    lock().handlers.insert(plugin.to_owned(), Arc::new(handler));
}

/// Forgets the side registered or found for `plugin`: the next call looks again.
pub fn unregister(plugin: &str) {
    lock().handlers.remove(plugin);
}

/// The side answering `plugin`: the one registered or found before, the plugin's own Rust
/// one, or the platform's runtime.
fn handler_for(
    plugin: &str,
    own: Option<fn() -> Box<dyn Handler>>,
) -> Result<Arc<dyn Handler>, PluginError> {
    if let Some(handler) = lock().handlers.get(plugin) {
        return Ok(handler.clone());
    }
    // Made outside the lock: a side's constructor may call into the registry.
    let made: Option<Arc<dyn Handler>> = match own {
        Some(make) => Some(Arc::from(make())),
        None => platform_handler(plugin),
    };
    let Some(made) = made else {
        return Err(PluginError::unavailable(format!(
            "no side answers the plugin `{plugin}` on {}",
            platform_name()
        )));
    };
    Ok(lock()
        .handlers
        .entry(plugin.to_owned())
        .or_insert(made)
        .clone())
}

#[allow(unused_variables)]
fn platform_handler(plugin: &str) -> Option<Arc<dyn Handler>> {
    #[cfg(android)]
    return Some(Arc::new(android::JavaSide::new(plugin)));
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    return Some(Arc::new(apple::SwiftSide::new(plugin)));
    #[cfg(web)]
    return Some(Arc::new(web::ScriptSide::new(plugin)));
    #[allow(unreachable_code)]
    None
}

fn platform_name() -> &'static str {
    if cfg!(target_os = "android") {
        "Android"
    } else if cfg!(target_arch = "wasm32") {
        "the web"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "ios") {
        "iOS"
    } else {
        "Linux"
    }
}

/// Runs a side's method, a panic in it becoming an `exception` answer.
fn guarded(what: &str, f: impl FnOnce()) -> Result<(), PluginError> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|panic| {
        let text = panic
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "a panic".into());
        PluginError::exception(format!("{what} panicked: {text}"))
    })
}

fn deliver(plugin: &str, event: &str, item: Item) {
    let key = (plugin.to_owned(), event.to_owned());
    let senders: Vec<Sender<Item>> = {
        let mut registry = lock();
        if matches!(item, Item::End) {
            // Ended: the next subscriber starts the side again.
            registry
                .topics
                .remove(&key)
                .unwrap_or_default()
                .subs
                .into_iter()
                .map(|(_, s)| s)
                .collect()
        } else {
            registry
                .topics
                .get(&key)
                .map(|topic| topic.subs.iter().map(|(_, s)| s.clone()).collect())
                .unwrap_or_default()
        }
    };
    let mut items = senders.len();
    // Sent outside the lock: a send wakes a task.
    let mut item = Some(item);
    for sender in senders {
        items -= 1;
        let this = if items == 0 {
            item.take().expect("one per sender")
        } else {
            match item.as_ref().expect("kept for the last") {
                Item::Data(v) => Item::Data(v.clone()),
                Item::Error(e) => Item::Error(e.clone()),
                Item::End => Item::End,
            }
        };
        sender.send(this);
    }
}

/// What a byte-speaking native side (Java, Swift, a C library) is handed: a number standing
/// for the call, and the wire functions its answers come back through.
pub(crate) mod wire {
    use super::*;

    /// Keeps `reply` until the native side answers the number returned.
    pub(crate) fn hold(reply: Reply) -> u64 {
        let id = next_id();
        lock().pending.insert(id, reply);
        id
    }

    /// The reply held under `id`, taken back (the native call could not be made).
    pub(crate) fn release(id: u64) -> Option<Reply> {
        lock().pending.remove(&id)
    }

    /// The native side's answer to call `id`: the encoded value when `ok`, the encoded error
    /// otherwise. A number answered twice, or never handed out, is ignored.
    pub(crate) fn complete(id: u64, ok: bool, payload: &[u8]) {
        let Some(reply) = release(id) else {
            log::warn!("plugin: an answer to call {id}, which is not waiting (answered twice?)");
            return;
        };
        if ok {
            reply.send(codec::decode(payload));
        } else {
            reply.error(codec::decode_error(payload));
        }
    }

    /// An event from a native side: `kind` 0 a value, 1 an error, 2 the end.
    pub(crate) fn event(plugin: &str, event: &str, kind: i32, payload: &[u8]) {
        let sink = EventSink::new(plugin, event);
        match kind {
            0 => match codec::decode(payload) {
                Ok(value) => sink.value(value),
                Err(error) => sink.error(error),
            },
            1 => sink.error(codec::decode_error(payload)),
            _ => sink.end(),
        }
    }
}

// --- The Rust caller's side ------------------------------------------------------------------

/// A plugin, as its Rust code calls it: by the plugin's name, which is its package's name.
///
/// Usually a `static` of the plugin crate, behind the typed functions it offers:
///
/// ```no_run
/// use frus_shell::plugin::{Plugin, PluginError};
///
/// static PING: Plugin = Plugin::new("ping-plugin");
///
/// pub async fn ping(text: &str) -> Result<String, PluginError> {
///     PING.invoke("ping", &text).await
/// }
/// ```
#[derive(Clone, Copy)]
pub struct Plugin {
    name: &'static str,
    own: Option<fn() -> Box<dyn Handler>>,
}

impl Plugin {
    /// The plugin named `name`: its package's name, as `[package] name` writes it (what
    /// `env!("CARGO_PKG_NAME")` gives the plugin's own code).
    pub const fn new(name: &'static str) -> Plugin {
        Plugin { name, own: None }
    }

    /// The same plugin, answered by a [`Handler`] in Rust that `make` builds on the first call
    /// (unless one was [`register`]ed for it): the side of a platform with no other runtime.
    /// Gate it on the platform:
    ///
    /// ```no_run
    /// use frus_shell::plugin::{Call, Handler, Plugin, Reply};
    ///
    /// struct Windows;
    /// impl Handler for Windows {
    ///     fn call(&self, _call: Call, reply: Reply) {
    ///         reply.ok(&"answered in Rust");
    ///     }
    /// }
    ///
    /// #[cfg(windows)]
    /// static PING: Plugin = Plugin::new("ping-plugin").with_handler(|| Box::new(Windows));
    /// #[cfg(not(windows))]
    /// static PING: Plugin = Plugin::new("ping-plugin");
    /// ```
    pub const fn with_handler(self, make: fn() -> Box<dyn Handler>) -> Plugin {
        Plugin {
            name: self.name,
            own: Some(make),
        }
    }

    /// The plugin's name.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Calls `method` with `args` and decodes the answer as `T`.
    ///
    /// The call is made now; the future only waits for the answer. Any thread may call it.
    pub fn invoke<A, T>(&self, method: &str, args: &A) -> Invoke<T>
    where
        A: Serialize + ?Sized,
        T: DeserializeOwned,
    {
        self.invoke_with(method, to_value(args))
    }

    /// Calls with a [`Value`], for an answer as a [`Value`]: what [`invoke`](Self::invoke)
    /// does without `serde`.
    pub fn invoke_value(&self, method: &str, args: Value) -> Invoke<Value> {
        self.invoke(method, &args)
    }

    /// Calls `method` with arguments already converted, or the error converting them gave:
    /// what the functions a `#[frus::plugin]` declaration generates call (milestone 864), each
    /// parameter converted on its own.
    pub fn invoke_with<T: DeserializeOwned>(
        &self,
        method: &str,
        args: Result<Value, PluginError>,
    ) -> Invoke<T> {
        let (sender, receiver) = channel::<Outcome>();
        let reply = Reply::new(sender);
        match args {
            Ok(args) => self.call_value(Call::new(method, args), reply),
            Err(error) => reply.error(error),
        }
        Invoke {
            receiver,
            _answer: PhantomData,
        }
    }

    fn call_value(&self, call: Call, reply: Reply) {
        match handler_for(self.name, self.own) {
            // A panic drops the reply while unwinding, which answers `exception`.
            Ok(handler) => {
                if let Err(error) = guarded(self.name, || handler.call(call, reply)) {
                    log::warn!("plugin: {error}");
                }
            }
            Err(error) => reply.error(error),
        }
    }

    /// Subscribes to `event`: the stream of what the native side emits, decoded as `T`, from
    /// now on. The side is told to start at the first subscriber and to stop when the last
    /// one's stream is dropped.
    pub fn events<T: DeserializeOwned>(&self, event: &str) -> Events<T> {
        let (sender, receiver) = channel::<Item>();
        let id = next_id();
        let key = (self.name.to_owned(), event.to_owned());
        let events = Events {
            plugin: self.name,
            own: self.own,
            event: event.to_owned(),
            id,
            receiver,
            _item: PhantomData,
        };
        let order = order(&key);
        let _ordered = order.lock().unwrap_or_else(|e| e.into_inner());
        let start = {
            let mut registry = lock();
            let topic = registry.topics.entry(key.clone()).or_default();
            topic.subs.push((id, sender));
            let start = !topic.listening;
            topic.listening = true;
            start
        };
        if start {
            let started = handler_for(self.name, self.own).and_then(|handler| {
                guarded(self.name, || {
                    handler.listen(event, EventSink::new(self.name, event))
                })
            });
            if let Err(error) = started {
                // Every subscriber waiting on this start is told, then their streams end.
                let topic = lock().topics.remove(&key).unwrap_or_default();
                for (_, sender) in topic.subs {
                    sender.send(Item::Error(error.clone()));
                    sender.send(Item::End);
                }
            }
        }
        events
    }
}

impl std::fmt::Debug for Plugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plugin").field("name", &self.name).finish()
    }
}

/// The answer to a [`Plugin::invoke`]: a future of `Result<T, PluginError>`.
#[must_use = "the call is made; await the answer"]
pub struct Invoke<T> {
    receiver: Receiver<Outcome>,
    _answer: PhantomData<fn() -> T>,
}

impl<T: DeserializeOwned> Future for Invoke<T> {
    type Output = Result<T, PluginError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.receiver.poll_recv(cx) {
            Poll::Ready(Some(answer)) => Poll::Ready(answer.and_then(from_value)),
            // The reply always answers before it goes; this is a guard, not a path.
            Poll::Ready(None) => Poll::Ready(Err(PluginError::new(
                PluginError::CANCELLED,
                "the call was dropped without an answer",
            ))),
            Poll::Pending => Poll::Pending,
        }
    }
}

/// Removes subscriber `id`; whether its side must now be told to stop (it was the last, and
/// the side was listening).
fn remove(key: &(String, String), id: u64) -> bool {
    let mut registry = lock();
    let Some(topic) = registry.topics.get_mut(key) else {
        return false;
    };
    topic.subs.retain(|(sub, _)| *sub != id);
    if topic.subs.is_empty() {
        let listening = topic.listening;
        registry.topics.remove(key);
        return listening;
    }
    false
}

/// A stream of one event's values: [`Plugin::events`].
///
/// [`next`](Self::next) is the next value (`Some(Err(..))` for an error the side sent; the
/// stream goes on), `None` once the side ended the stream. It is also a
/// `futures_core::Stream`. Dropping it unsubscribes; the last subscriber gone, the side is
/// told to stop.
#[must_use = "events arrive only while the stream is kept"]
pub struct Events<T> {
    plugin: &'static str,
    own: Option<fn() -> Box<dyn Handler>>,
    event: String,
    id: u64,
    receiver: Receiver<Item>,
    _item: PhantomData<fn() -> T>,
}

impl<T: DeserializeOwned> Events<T> {
    /// The next value; `None` once the stream ended.
    // Named as streams name it (`StreamExt::next`): an iterator it is not.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> impl Future<Output = Option<Result<T, PluginError>>> + '_ {
        std::future::poll_fn(move |cx| self.poll_item(cx))
    }

    fn poll_item(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<T, PluginError>>> {
        match self.receiver.poll_recv(cx) {
            Poll::Ready(Some(Item::Data(value))) => Poll::Ready(Some(from_value(value))),
            Poll::Ready(Some(Item::Error(error))) => Poll::Ready(Some(Err(error))),
            Poll::Ready(Some(Item::End)) | Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }

    /// The event's name.
    pub fn event(&self) -> &str {
        &self.event
    }
}

impl<T: DeserializeOwned> futures_core::Stream for Events<T> {
    type Item = Result<T, PluginError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.poll_item(cx)
    }
}

impl<T> Drop for Events<T> {
    fn drop(&mut self) {
        let key = (self.plugin.to_owned(), self.event.clone());
        let order = order(&key);
        let _ordered = order.lock().unwrap_or_else(|e| e.into_inner());
        if remove(&key, self.id) {
            if let Ok(handler) = handler_for(self.plugin, self.own) {
                let event = self.event.clone();
                if let Err(error) = guarded(self.plugin, || handler.cancel(&event)) {
                    log::warn!("plugin: {error}");
                }
            }
        }
    }
}

impl<T> std::fmt::Debug for Events<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Events")
            .field("plugin", &self.plugin)
            .field("event", &self.event)
            .finish()
    }
}

#[cfg(test)]
mod tests;

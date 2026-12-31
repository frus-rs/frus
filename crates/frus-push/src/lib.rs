// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus-push`: messages a server sends to an application, whether it is open or closed. A
//! plugin for [frus](https://docs.rs/frus) applications.
//!
//! On Android they come through Firebase Cloud Messaging. Put the `google-services.json` that
//! Firebase's console gives beside the application's `Cargo.toml`, and add this crate: `frus
//! build` and `frus run` do the rest. Without Google, they come through UnifiedPush: another
//! application the person installed, such as ntfy, hands them over ([`services`],
//! [`use_service`]); without the default feature `firebase`, nothing of Google's goes into the
//! package. In a browser they come through its own Web Push: give your
//! server's public key with [`set_web_key`] first. On Windows and Linux they come from a UnifiedPush
//! server of your own, such as ntfy: name it with [`set_server`] first. Windows also has its own
//! service, WNS, for an application of Azure: name it with [`set_wns_app`]. On Apple's systems every
//! call answers an error for now.
//!
//! # The device's address
//!
//! [`token`] is what the server sends to. It changes at times, so send it at each start, and
//! again when [`token_changes`] gives another:
//!
//! ```no_run
//! # async fn send_to_my_server(_: &str) {}
//! # async fn start() -> Result<(), frus_push::PluginError> {
//! send_to_my_server(&frus_push::token().await?).await;
//! let mut changes = frus_push::token_changes();
//! while let Some(Ok(token)) = changes.next().await {
//!     send_to_my_server(&token).await;
//! }
//! # Ok(()) }
//! ```
//!
//! # Where a message goes
//!
//! | The application | A message with a [`Notification`] | A message with data only |
//! | --- | --- | --- |
//! | in front | [`messages`] | [`messages`] |
//! | behind, or closed | the system shows it; a tap opens the application, and [`opened`] gives it | the `"push"` entry point |
//!
//! In a browser every message that arrives with no page visible is shown, one with data only
//! too, and the entry point does not run.
//!
//! Android 13 and later show nothing before the person allows it: ask with
//! `frus::permissions` from the window.
//!
//! # While the application is closed
//!
//! Declare a headless entry point named [`HEADLESS`]. It runs with no window, for some twenty
//! seconds at most:
//!
//! ```ignore
//! fn on_push(cx: &frus::HeadlessContext) -> frus::anyhow::Result<()> {
//!     let message = frus_push::received(cx)?;
//!     if let Some(text) = message.data.get("text") {
//!         cx.notify("New message", text)?;
//!     }
//!     Ok(())
//! }
//!
//! frus::main!(app(), headless: { "push" => on_push });
//! ```
//!
//! A person who ends the application with *Force stop* in the settings receives nothing until
//! they open it again: Android decides that.

#![deny(missing_docs)]

#[cfg(any(windows, target_os = "linux"))]
mod access;
#[cfg(any(windows, target_os = "linux"))]
mod desktop;
#[cfg(any(windows, target_os = "linux"))]
mod web_push;
#[cfg(windows)]
mod wns;
#[cfg(windows)]
#[allow(warnings, clippy::all)]
#[rustfmt::skip]
mod wns_bindings;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use frus::plugin::PluginError;

/// The name of the headless entry point that receives a message with data only while the
/// application is not in front: `frus::main!(app, headless: { "push" => on_push })`.
pub const HEADLESS: &str = "push";

/// The name of the headless entry point that receives while the application is closed, on Windows
/// and Linux: `frus::main!(app, headless: { "push-listen" => frus_push::listen })`. See
/// [`receive_when_closed`].
pub const LISTEN: &str = "push-listen";

/// The UnifiedPush server that Windows and Linux receive through: the address of a server that
/// speaks as [ntfy](https://ntfy.sh) does, yours or a public one. Call it at each start, before
/// [`token`]: messages sent while the application was closed then arrive. The other platforms have
/// a service already, and take no notice.
///
/// # Errors
///
/// When `url` is not the address of a server (`https://push.example.com`), or holds a name and a
/// password: those are for [`set_server_access`].
pub fn set_server(url: &str) -> Result<(), PluginError> {
    #[cfg(any(windows, target_os = "linux"))]
    return desktop::set_server(url);
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = url;
        Ok(())
    }
}

/// What a push server asks for before it gives a device its messages: see [`set_server_access`].
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ServerAccess {
    /// An access token, such as ntfy's (`tk_…`).
    Token(String),
    /// A name and a password.
    Password {
        /// The person's name on the server.
        user: String,
        /// Their password.
        password: String,
    },
    /// Headers of your own, each with its value, for a server behind something that asks for them.
    Headers(Vec<(String, String)>),
}

/// Without the secrets: it may end up in a log.
impl std::fmt::Debug for ServerAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Token(_) => f.write_str("Token(…)"),
            Self::Password { user, .. } => write!(f, "Password {{ user: {user:?}, … }}"),
            Self::Headers(headers) => {
                let names = headers.iter().map(|(name, _)| name);
                f.write_str("Headers ")?;
                f.debug_set().entries(names).finish()
            }
        }
    }
}

/// Shows the server named with [`set_server`], and no other, that this device may read its
/// messages. Call it before the first [`token`], and again when the access changes, after a new
/// sign-in for example; `None` forgets it, at sign-out.
///
/// The system's secure store keeps it (the Credential Manager of Windows, the desktop's keyring on
/// Linux) from one start to the next, and for the time the application is closed. Without a
/// keyring it lasts until the application ends, and a warning says so. The other platforms take no
/// notice.
///
/// Give each person an access of their own, made by your server: one written in the application can
/// be read by anyone who has it.
///
/// When the server refuses, [`token`] answers the error `access_refused`.
///
/// # Errors
///
/// `not_configured` without [`set_server`] first, and `failed` for an access that cannot be one, or
/// one that could not be forgotten.
pub async fn set_server_access(access: Option<ServerAccess>) -> Result<(), PluginError> {
    #[cfg(any(windows, target_os = "linux"))]
    return desktop::set_server_access(access).await;
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = access;
        Ok(())
    }
}

/// The Azure application that Windows' own push service, WNS, sends for: its *object id*, the one
/// of the page "Managed application in local directory" and not of the registration. Call it at
/// each start, before [`token`]. Messages then also reach the application while it is closed: Windows
/// starts it for each, which needs the entry point [`LISTEN`]. The other platforms take no notice.
///
/// In an MSIX package, Windows also needs `push_app_id` in `[package.metadata.frus.windows]` of the
/// application's `Cargo.toml`: the *application (client) id* of the same registration.
///
/// With a server named too ([`set_server`]), WNS is taken where the computer has it, unless
/// [`use_service`] says otherwise.
///
/// # Errors
///
/// When `object_id` is not such an identifier (`0f8fad5b-d9cb-469f-a165-70867728950e`).
pub fn set_wns_app(object_id: &str) -> Result<(), PluginError> {
    #[cfg(windows)]
    return desktop::set_wns_app(object_id);
    #[cfg(not(windows))]
    {
        let _ = object_id;
        Ok(())
    }
}

/// Whether messages are received while the application is closed, on Windows and Linux: a process of
/// the application with no window is started now and each time the person signs in. It needs the
/// entry point [`LISTEN`]. Off until it is asked for; ask the person, and say so in the settings.
/// The other platforms, and Windows through WNS, receive by themselves, and take no notice.
///
/// # Errors
///
/// When the system refuses the setting, or the process cannot be started.
pub fn receive_when_closed(on: bool) -> Result<(), PluginError> {
    #[cfg(any(windows, target_os = "linux"))]
    return desktop::receive_when_closed(on);
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = on;
        Ok(())
    }
}

/// The entry point named [`LISTEN`]. Windows starts it with each message of WNS that comes while the
/// application is closed. With a server of your own, it receives until [`receive_when_closed`] is turned off or the
/// address is given up, and leaves the messages to the application while that is open.
///
/// # Errors
///
/// When the application's folder cannot be written.
pub fn listen(cx: &frus::HeadlessContext) -> frus::anyhow::Result<()> {
    #[cfg(any(windows, target_os = "linux"))]
    return desktop::listen(cx.input());
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = cx;
        Ok(())
    }
}

/// A message from the server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// The message's id, given by the service.
    pub id: Option<String>,
    /// Who sent it: the project's number, or the topic (`/topics/news`).
    pub from: Option<String>,
    /// When it was sent, in milliseconds since 1970 (UTC).
    pub sent_at: Option<i64>,
    /// Of several messages with one key, only the last is delivered to a device that was off.
    pub collapse_key: Option<String>,
    /// What the system shows of it.
    pub notification: Option<Notification>,
    /// The values the server put in it.
    pub data: BTreeMap<String, String>,
}

/// The part of a [`Message`] the system shows. With Firebase a message [`opened`] gives has
/// none: the system does not hand it back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    /// Its title.
    pub title: Option<String>,
    /// The text under the title.
    pub body: Option<String>,
    /// The address of its picture.
    pub image: Option<String>,
}

/// The message a [`HEADLESS`] entry point was started for.
///
/// # Errors
///
/// When the entry point was run for something else: its input is not a message.
pub fn received(cx: &frus::HeadlessContext) -> frus::anyhow::Result<Message> {
    read(cx.input())
}

fn read(input: Option<&str>) -> frus::anyhow::Result<Message> {
    let input = input.ok_or_else(|| frus::anyhow::anyhow!("no message: the input is empty"))?;
    serde_json::from_str(input).map_err(|e| frus::anyhow::anyhow!("not a push message: {e}"))
}

/// Where messages come from on a device: see [`services`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Service {
    /// What [`use_service`] takes: `firebase`, the package of a UnifiedPush application, or
    /// `web`.
    pub id: String,
    /// Its name, to show a person.
    pub name: String,
}

/// What each platform's side answers.
#[frus::plugin(windows = desktop::handler, linux = desktop::handler)]
pub trait PushApi {
    /// Your server's public key (VAPID), which [`token`] is made for in a browser and with
    /// UnifiedPush; set it before. Firebase has no use for it.
    async fn set_web_key(key: String);

    /// The services this device can receive messages through. On Android: Firebase, when the
    /// package has a project and the device has Google Play services, then each installed
    /// UnifiedPush application (ntfy, for example).
    async fn services() -> Vec<Service>;

    /// Receives through the service `id` from now on, one of [`services`], and remembers it;
    /// `None` lets the plugin choose again. Ask for the [`token`] afterwards: it is another.
    async fn use_service(id: Option<String>);

    /// The device's address, for the server. Asked of the service the first time, which takes a
    /// network. The error `not_configured` says what is missing: on Android the `google-services.json`
    /// or a UnifiedPush application, in a browser [`set_web_key`].
    ///
    /// In a browser and with UnifiedPush the token is the subscription as JSON. `choose_service`
    /// says that several UnifiedPush applications are there and none is the default one.
    /// `access_refused` says that the server named with [`set_server`] wants an access, or no
    /// longer takes the one it has: see [`set_server_access`].
    ///
    /// A browser asks the person for permission here, some only after a click.
    async fn token() -> String;

    /// Gives the address up: messages sent to it no longer arrive. The next [`token`] is a new
    /// one.
    async fn delete_token();

    /// Receives the messages sent to `topic`, from now on, on this device. Only
    /// Firebase has topics; elsewhere the error is `unsupported`.
    async fn subscribe(topic: String);

    /// No longer receives those of `topic`.
    async fn unsubscribe(topic: String);

    /// Takes away the notification shown for the messages with this `collapse_key`: the person
    /// has read them in the application. Nothing happens when there is none.
    async fn dismiss(collapse_key: String);

    /// The messages that arrive while the application is in front.
    #[event]
    fn messages() -> Message;

    /// The message whose notification the person tapped: the one that started the application
    /// first, then each tap while it runs.
    #[event]
    fn opened() -> Message;

    /// Each new address the service gives this device.
    #[event]
    fn token_changes() -> String;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `FrusPushService` hands the entry point.
    #[test]
    fn a_message_is_read_from_the_entry_point_s_input() {
        let message = read(Some(
            r#"{"id":"m1","from":"1234","sent_at":1798550000000,"data":{"text":"hé \"you\""}}"#,
        ))
        .unwrap();
        assert_eq!(message.id.as_deref(), Some("m1"));
        assert_eq!(message.sent_at, Some(1_798_550_000_000));
        assert_eq!(message.data["text"], "hé \"you\"");
        assert_eq!(message.notification, None);
        let shown = read(Some(
            r#"{"notification":{"title":"T","body":null},"data":{}}"#,
        ))
        .unwrap();
        assert_eq!(shown.notification.unwrap().title.as_deref(), Some("T"));
    }

    /// A platform with no side yet answers, and does not keep the application waiting.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    #[test]
    fn a_platform_without_push_answers_an_error() {
        let error = pollster::block_on(token()).unwrap_err();
        assert_eq!(error.code, "unavailable", "{error}");
        let first = pollster::block_on(messages().next());
        assert!(matches!(first, Some(Err(_)) | None), "{first:?}");
    }

    #[test]
    fn another_input_is_not_a_message() {
        assert!(read(None).unwrap_err().to_string().contains("empty"));
        assert!(read(Some("hello"))
            .unwrap_err()
            .to_string()
            .contains("not a push message"));
    }
}

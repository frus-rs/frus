// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The check of the device's owner on Linux, two ways, over D-Bus:
//!
//! - **polkit**: the desktop's own dialog asks for the person's password, or for the finger
//!   where the system is set up for it. polkit only knows actions a file declares, installed by
//!   root: `frus build installer` puts it in the `.deb` and the `.rpm`. Its message is the
//!   file's: polkit lets no ordinary program choose the words of the dialog.
//! - **fprintd**: the fingerprint reader, asked directly. Nothing to install, but no dialog
//!   either: a desktop notification says what the finger is for, with a button to call it off.
//!   Without a notification server the reader is not used, as nobody would know why it waits.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};
use std::time::Duration;

use futures_core::Stream;
use zbus5::message::Type;
use zbus5::zvariant::{OwnedObjectPath, Value};
use zbus5::{Connection, DBusError, Message, MessageStream};

use super::{Availability, BiometricKind, LocalAuth, LocalAuthError};

const BUS: &str = "org.freedesktop.DBus";
const POLKIT: &str = "org.freedesktop.PolicyKit1";
const POLKIT_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY: &str = "org.freedesktop.PolicyKit1.Authority";
const FPRINT: &str = "net.reactivated.Fprint";
const FPRINT_PATH: &str = "/net/reactivated/Fprint/Manager";
const MANAGER: &str = "net.reactivated.Fprint.Manager";
const READER: &str = "net.reactivated.Fprint.Device";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";

/// How many fingers that do not match are taken before the check fails, as PAM does.
const TRIES: usize = 3;
/// How long the reader waits for a finger.
const WAIT: Duration = Duration::from_secs(60);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Told by `stop_authentication`, heard by the check.
#[derive(Default)]
struct Stop(Mutex<(bool, Option<Waker>)>);

impl Stop {
    fn stop(&self) {
        let waker = {
            let mut state = lock(&self.0);
            state.0 = true;
            state.1.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    async fn stopped(&self) {
        std::future::poll_fn(|cx| {
            let mut state = lock(&self.0);
            if state.0 {
                return Poll::Ready(());
            }
            state.1 = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }
}

/// The check that is showing, to call off.
static SHOWING: Mutex<Option<Arc<Stop>>> = Mutex::new(None);

pub(super) fn cancel() -> bool {
    match lock(&SHOWING).as_ref() {
        Some(stop) => {
            stop.stop();
            true
        }
        None => false,
    }
}

/// The action polkit knows the check by: `dev.frus.<program>.check-owner`. `frus build` writes
/// the same one into the package (`installer.rs` in frus-cli), from the program's name there.
fn action(program: &str) -> String {
    let name: String = program
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '.' => c,
            _ => '-',
        })
        .collect();
    format!("dev.frus.{name}.check-owner")
}

fn own_action() -> String {
    let program = std::env::current_exe().ok();
    let program = program.as_deref().and_then(|p| p.file_name());
    action(&program.unwrap_or_default().to_string_lossy())
}

/// An error reply's name and text.
fn reply_error(e: &zbus5::Error) -> (String, String) {
    match e {
        zbus5::Error::MethodError(name, text, _) => {
            (name.to_string(), text.clone().unwrap_or_default())
        }
        zbus5::Error::FDO(e) => (
            e.name().to_string(),
            e.description().unwrap_or_default().to_string(),
        ),
        _ => (String::new(), e.to_string()),
    }
}

fn failed(e: zbus5::Error) -> LocalAuthError {
    LocalAuthError::Failed(reply_error(&e).1)
}

async fn system() -> Result<Connection, zbus5::Error> {
    #[cfg(test)]
    if let Some(address) = tests::address() {
        return zbus5::connection::Builder::address(address.as_str())?
            .build()
            .await;
    }
    Connection::system().await
}

async fn session() -> Result<Connection, zbus5::Error> {
    #[cfg(test)]
    if let Some(address) = tests::address() {
        return zbus5::connection::Builder::address(address.as_str())?
            .build()
            .await;
    }
    Connection::session().await
}

// --- polkit ---

/// What polkit answers about our action.
struct Answer {
    authorized: bool,
    /// The person could be asked, and was not.
    challenge: bool,
    /// The person closed the dialog.
    dismissed: bool,
}

/// Asks polkit about `action`: with `ask`, by showing the dialog, which `id` calls off.
async fn polkit(
    system: &Connection,
    action: &str,
    ask: bool,
    id: &str,
) -> Result<Answer, zbus5::Error> {
    let own = system.unique_name().map(|n| n.as_str()).unwrap_or_default();
    // This program's connection to the bus: polkit finds the person it runs for by itself.
    let subject = (
        "system-bus-name",
        HashMap::from([("name", Value::from(own))]),
    );
    let details = HashMap::<&str, &str>::new();
    let reply = system
        .call_method(
            Some(POLKIT),
            POLKIT_PATH,
            Some(AUTHORITY),
            "CheckAuthorization",
            &(subject, action, details, u32::from(ask), id),
        )
        .await?;
    let (authorized, challenge, details): (bool, bool, HashMap<String, String>) =
        reply.body().deserialize()?;
    Ok(Answer {
        authorized,
        challenge,
        dismissed: details
            .get("polkit.dismissed")
            .is_some_and(|dismissed| !dismissed.is_empty()),
    })
}

/// Whether polkit would ask the person: it knows our action, and does not let it through (or
/// refuse it) without a question. Root is let through: that is no check of who is there.
async fn polkit_asks(system: &Connection) -> bool {
    let action = own_action();
    match polkit(system, &action, false, "").await {
        Ok(answer) => !answer.authorized && answer.challenge,
        Err(e) => {
            log::debug!("local authentication: polkit does not know {action} ({e})");
            false
        }
    }
}

async fn ask_polkit(system: &Connection, stop: &Stop) -> Result<(), LocalAuthError> {
    // Unique on this connection, which asks once.
    const ID: &str = "frus-local-auth";
    let action = own_action();
    let asked = async { Some(polkit(system, &action, true, ID).await) };
    let stopped = async {
        stop.stopped().await;
        None
    };
    let Some(answer) = futures_lite::future::or(asked, stopped).await else {
        // The dialog closes; the first question's answer no longer matters.
        let _ = system
            .call_method(
                Some(POLKIT),
                POLKIT_PATH,
                Some(AUTHORITY),
                "CancelCheckAuthorization",
                &ID,
            )
            .await;
        return Err(LocalAuthError::Cancelled);
    };
    match answer {
        Ok(answer) if answer.authorized => Ok(()),
        Ok(answer) if answer.dismissed => Err(LocalAuthError::Cancelled),
        Ok(answer) if answer.challenge => {
            log::warn!("local authentication: no polkit agent to show the dialog");
            Err(LocalAuthError::NotAvailable)
        }
        // Asked, and answered wrongly as often as the system allows.
        Ok(_) => Err(LocalAuthError::LockedOut),
        Err(e) if reply_error(&e).0.ends_with("Error.Cancelled") => Err(LocalAuthError::Cancelled),
        Err(e) => Err(failed(e)),
    }
}

// --- fprintd ---

/// The fingerprint reader, or why there is none to use.
async fn reader(system: &Connection) -> Result<OwnedObjectPath, Availability> {
    let found = system
        .call_method(
            Some(FPRINT),
            FPRINT_PATH,
            Some(MANAGER),
            "GetDefaultDevice",
            &(),
        )
        .await
        .and_then(|reply| reply.body().deserialize::<OwnedObjectPath>());
    let reader = found.map_err(|e| {
        // No reader, or no service for one.
        log::debug!("local authentication: no fingerprint reader ({e})");
        Availability::NoHardware
    })?;
    // The empty name is the caller's own.
    match call_reader(system, &reader, "ListEnrolledFingers", &"").await {
        Ok(reply) => match reply.body().deserialize::<Vec<String>>() {
            Ok(fingers) if !fingers.is_empty() => Ok(reader),
            _ => Err(Availability::NotEnrolled),
        },
        Err(e) if reply_error(&e).0.ends_with(".NoEnrolledPrints") => {
            Err(Availability::NotEnrolled)
        }
        Err(e) => {
            log::warn!("local authentication: the fingerprint reader refused ({e})");
            Err(Availability::Unavailable)
        }
    }
}

async fn call_reader<B>(
    system: &Connection,
    reader: &OwnedObjectPath,
    method: &str,
    body: &B,
) -> Result<Message, zbus5::Error>
where
    B: serde::Serialize + zbus5::zvariant::DynamicType,
{
    system
        .call_method(Some(FPRINT), reader, Some(READER), method, body)
        .await
}

async fn hear(
    client: &Connection,
    sender: &str,
    path: &str,
    interface: &str,
) -> Result<MessageStream, zbus5::Error> {
    let stream = MessageStream::from(client);
    let rule = format!("type='signal',sender='{sender}',path='{path}',interface='{interface}'");
    client
        .call_method(Some(BUS), "/", Some(BUS), "AddMatch", &rule)
        .await?;
    Ok(stream)
}

/// The unique name of the client that owns `name`.
async fn owner(client: &Connection, name: &str) -> Result<String, zbus5::Error> {
    client
        .call_method(Some(BUS), "/", Some(BUS), "GetNameOwner", &name)
        .await?
        .body()
        .deserialize()
}

/// The next signal `member` that `from` itself sent: any client of the bus may send one, and a
/// finger must not be recognised on a stranger's word.
async fn signal(stream: &mut MessageStream, from: &str, members: &[&str]) -> Option<Message> {
    loop {
        let message = std::future::poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx))
            .await?
            .ok();
        let Some(message) = message else { continue };
        let header = message.header();
        let ours = message.message_type() == Type::Signal
            && header
                .sender()
                .is_some_and(|sender| sender.as_str() == from)
            && header
                .member()
                .is_some_and(|member| members.contains(&member.as_str()));
        if ours {
            return Some(message);
        }
    }
}

/// The notification that says what the finger is for.
struct Notice {
    session: Connection,
    stream: MessageStream,
    server: String,
    id: u32,
    title: String,
    reason: String,
    cancel: String,
    markup: bool,
}

/// `text` where the notification server reads markup.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Notice {
    async fn new(request: &LocalAuth) -> Result<Notice, zbus5::Error> {
        let session = session().await?;
        let capabilities: Vec<String> = session
            .call_method(
                Some(NOTIFICATIONS),
                NOTIFICATIONS_PATH,
                Some(NOTIFICATIONS),
                "GetCapabilities",
                &(),
            )
            .await?
            .body()
            .deserialize()?;
        let mut reason = request.subtitle.clone().unwrap_or_default();
        if !reason.is_empty() && !request.reason.is_empty() {
            reason.push('\n');
        }
        reason.push_str(&request.reason);
        Ok(Notice {
            stream: hear(&session, NOTIFICATIONS, NOTIFICATIONS_PATH, NOTIFICATIONS).await?,
            server: owner(&session, NOTIFICATIONS).await?,
            session,
            id: 0,
            title: request
                .title
                .clone()
                .unwrap_or_else(|| "Authentication required".into()),
            reason,
            cancel: request
                .cancel_label
                .clone()
                .unwrap_or_else(|| "Cancel".into()),
            markup: capabilities.iter().any(|c| c == "body-markup"),
        })
    }

    /// Shows the notification with `hint` under the reason, in place of the one before.
    async fn say(&mut self, hint: &str) -> Result<(), zbus5::Error> {
        let mut body = self.reason.clone();
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(hint);
        if self.markup {
            body = escaped(&body);
        }
        let hints = HashMap::from([
            // Kept on the screen until it is answered.
            ("urgency", Value::from(2u8)),
            ("resident", Value::from(true)),
            // Not kept in the list afterwards.
            ("transient", Value::from(true)),
        ]);
        let program = std::env::current_exe().ok();
        let program = program.as_deref().and_then(|p| p.file_stem());
        self.id = self
            .session
            .call_method(
                Some(NOTIFICATIONS),
                NOTIFICATIONS_PATH,
                Some(NOTIFICATIONS),
                "Notify",
                &(
                    program.unwrap_or_default().to_string_lossy().as_ref(),
                    self.id,
                    "auth-fingerprint-symbolic",
                    self.title.as_str(),
                    body.as_str(),
                    ["cancel", self.cancel.as_str()].as_slice(),
                    hints,
                    0i32,
                ),
            )
            .await?
            .body()
            .deserialize()?;
        Ok(())
    }

    /// Waits for the person to call the check off, from the notification.
    async fn called_off(&mut self) {
        loop {
            let members = ["ActionInvoked", "NotificationClosed"];
            let Some(message) = signal(&mut self.stream, &self.server, &members).await else {
                // The session's bus went; the reader still answers.
                return std::future::pending().await;
            };
            let body = message.body();
            if let Ok((id, action)) = body.deserialize::<(u32, String)>() {
                if id == self.id && action == "cancel" {
                    return;
                }
            } else if let Ok((id, why)) = body.deserialize::<(u32, u32)>() {
                // 2: the person closed it. Not when it expired, or was replaced.
                if id == self.id && why == 2 {
                    return;
                }
            }
        }
    }

    async fn close(self) {
        let _ = self
            .session
            .call_method(
                Some(NOTIFICATIONS),
                NOTIFICATIONS_PATH,
                Some(NOTIFICATIONS),
                "CloseNotification",
                &self.id,
            )
            .await;
    }
}

/// What a `VerifyStatus` means for the check.
#[derive(Debug, PartialEq)]
enum Finger {
    Match,
    NoMatch,
    /// Read badly: the reader still waits, and the person is told this.
    Again(&'static str),
    Gone,
    Failed,
}

fn finger(result: &str) -> Finger {
    match result {
        "verify-match" => Finger::Match,
        "verify-no-match" => Finger::NoMatch,
        "verify-retry-scan" => Finger::Again("Not read. Touch the fingerprint reader again."),
        "verify-swipe-too-short" => Finger::Again("Too short. Swipe your finger again."),
        "verify-finger-not-centered" => {
            Finger::Again("Not centred. Touch the fingerprint reader again.")
        }
        "verify-remove-and-retry" => {
            Finger::Again("Lift your finger, then touch the fingerprint reader again.")
        }
        "verify-too-fast" => Finger::Again("Too fast. Touch the fingerprint reader again."),
        "verify-disconnected" => Finger::Gone,
        _ => Finger::Failed,
    }
}

async fn ask_finger(
    system: &Connection,
    reader: &OwnedObjectPath,
    request: &LocalAuth,
    stop: &Stop,
) -> Result<(), LocalAuthError> {
    let mut notice = Notice::new(request).await.map_err(|e| {
        log::warn!("local authentication: no notification to say what the finger is for ({e})");
        LocalAuthError::NotAvailable
    })?;
    call_reader(system, reader, "Claim", &"")
        .await
        .map_err(|e| match reply_error(&e).0.as_str() {
            "net.reactivated.Fprint.Error.AlreadyInUse" => LocalAuthError::NotAvailable,
            _ => failed(e),
        })?;
    let answer = read_finger(system, reader, &mut notice, stop).await;
    let _ = call_reader(system, reader, "Release", &()).await;
    notice.close().await;
    answer
}

/// Reads fingers from the claimed `reader` until one matches, or there is a reason to stop.
async fn read_finger(
    system: &Connection,
    reader: &OwnedObjectPath,
    notice: &mut Notice,
    stop: &Stop,
) -> Result<(), LocalAuthError> {
    let service = owner(system, FPRINT).await.map_err(failed)?;
    let mut stream = hear(system, FPRINT, reader.as_str(), READER)
        .await
        .map_err(failed)?;
    let mut hint = "Touch the fingerprint reader.";
    for _ in 0..TRIES {
        notice
            .say(hint)
            .await
            .map_err(|_| LocalAuthError::NotAvailable)?;
        call_reader(system, reader, "VerifyStart", &"any")
            .await
            .map_err(failed)?;
        let answer = loop {
            let read = async {
                let message = signal(&mut stream, &service, &["VerifyStatus"]).await;
                let result = message
                    .and_then(|m| m.body().deserialize::<(String, bool)>().ok())
                    .map(|(result, _)| finger(&result));
                Ok(result.unwrap_or(Finger::Gone))
            };
            let called_off = async {
                futures_lite::future::or(stop.stopped(), notice.called_off()).await;
                Err(LocalAuthError::Cancelled)
            };
            let too_long = async {
                async_io::Timer::after(WAIT).await;
                Err(LocalAuthError::Timeout)
            };
            let heard =
                futures_lite::future::or(read, futures_lite::future::or(called_off, too_long))
                    .await;
            match heard {
                Ok(Finger::Again(why)) => {
                    let _ = notice.say(why).await;
                }
                heard => break heard,
            }
        };
        // The reader is stopped whatever the answer, or the next try would be refused.
        let _ = call_reader(system, reader, "VerifyStop", &()).await;
        match answer? {
            Finger::Match => return Ok(()),
            Finger::NoMatch => hint = "Not recognised. Touch the fingerprint reader again.",
            Finger::Gone => return Err(LocalAuthError::NotAvailable),
            Finger::Failed | Finger::Again(_) => {
                return Err(LocalAuthError::Failed(
                    "the fingerprint reader failed".into(),
                ))
            }
        }
    }
    Err(LocalAuthError::LockedOut)
}

// --- the check ---

pub(super) fn authenticate(request: &LocalAuth) -> Result<(), LocalAuthError> {
    let stop = Arc::new(Stop::default());
    *lock(&SHOWING) = Some(stop.clone());
    let answer = async_io::block_on(async {
        let system = system().await.map_err(|e| {
            log::debug!("local authentication: no system bus ({e})");
            LocalAuthError::NotAvailable
        })?;
        if !request.biometric_only && polkit_asks(&system).await {
            return ask_polkit(&system, &stop).await;
        }
        match reader(&system).await {
            Ok(reader) => ask_finger(&system, &reader, request, &stop).await,
            Err(why) => {
                if !request.biometric_only {
                    log::warn!(
                        "local authentication: to ask for the password, polkit must know the \
                         action {}: declare `biometrics` in [package.metadata.frus.permissions] \
                         and install the package `frus build installer` makes",
                        own_action()
                    );
                }
                Err(match why {
                    Availability::NotEnrolled => LocalAuthError::NotEnrolled,
                    _ => LocalAuthError::NotAvailable,
                })
            }
        }
    });
    *lock(&SHOWING) = None;
    answer
}

/// `f` with the system's bus, or `without` when there is none.
fn asking<T, F: Future<Output = T>>(without: T, f: impl FnOnce(Connection) -> F) -> T {
    async_io::block_on(async {
        match system().await {
            Ok(system) => f(system).await,
            Err(_) => without,
        }
    })
}

pub(super) fn availability(biometric_only: bool) -> Availability {
    asking(Availability::NoHardware, |system| async move {
        if !biometric_only && polkit_asks(&system).await {
            return Availability::Available;
        }
        match reader(&system).await {
            Ok(_) => Availability::Available,
            Err(why) => why,
        }
    })
}

pub(super) fn kinds() -> Vec<BiometricKind> {
    asking(Vec::new(), |system| async move {
        match reader(&system).await {
            Err(Availability::NoHardware) => Vec::new(),
            _ => vec![BiometricKind::Fingerprint],
        }
    })
}

#[cfg(test)]
#[path = "local_auth_linux_tests.rs"]
mod tests;

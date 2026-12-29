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
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zbus5::zvariant::{OwnedObjectPath, Value};
use zbus5::{Connection, Message};

use super::{Availability, BiometricKind, LocalAuth, LocalAuthError};
use crate::desktop_bus::{hear, lock, owner, reply_error, signal, system, Notice, Stop};

const POLKIT: &str = "org.freedesktop.PolicyKit1";
const POLKIT_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY: &str = "org.freedesktop.PolicyKit1.Authority";
const FPRINT: &str = "net.reactivated.Fprint";
const FPRINT_PATH: &str = "/net/reactivated/Fprint/Manager";
const MANAGER: &str = "net.reactivated.Fprint.Manager";
const READER: &str = "net.reactivated.Fprint.Device";

/// How many fingers that do not match are taken before the check fails, as PAM does.
const TRIES: usize = 3;
/// How long the reader waits for a finger.
const WAIT: Duration = Duration::from_secs(60);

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

fn failed(e: zbus5::Error) -> LocalAuthError {
    LocalAuthError::Failed(reply_error(&e).1)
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
    let mut reason = request.subtitle.clone().unwrap_or_default();
    if !reason.is_empty() && !request.reason.is_empty() {
        reason.push('\n');
    }
    reason.push_str(&request.reason);
    let notice = Notice::new(
        request
            .title
            .clone()
            .unwrap_or_else(|| "Authentication required".into()),
        reason,
        request
            .cancel_label
            .clone()
            .unwrap_or_else(|| "Cancel".into()),
        "auth-fingerprint-symbolic",
    );
    let mut notice = notice.await.map_err(|e| {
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

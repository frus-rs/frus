// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What the checks and sign-ins of a Linux desktop share (milestones 1028 and 1029): the two
//! buses, signals heard only from the service that may send them, and the notification that
//! says what a reader or a security key waits for, with buttons to answer.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Mutex, MutexGuard};
use std::task::{Poll, Waker};

use futures_core::Stream;
use zbus5::message::Type;
use zbus5::zvariant::Value;
use zbus5::{Connection, DBusError, Message, MessageStream};

pub(crate) const BUS: &str = "org.freedesktop.DBus";
pub(crate) const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
pub(crate) const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Told once, heard by whoever waits for it.
#[derive(Default)]
pub(crate) struct Stop(Mutex<(bool, Option<Waker>)>);

impl Stop {
    pub(crate) fn stop(&self) {
        let waker = {
            let mut state = lock(&self.0);
            state.0 = true;
            state.1.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub(crate) async fn stopped(&self) {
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

/// An error reply's name and text.
pub(crate) fn reply_error(e: &zbus5::Error) -> (String, String) {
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

/// The bus of the tests, in place of the machine's two; they take turns with it.
#[cfg(test)]
pub(crate) static TEST_ADDRESS: Mutex<Option<String>> = Mutex::new(None);
#[cfg(test)]
pub(crate) static TEST_TURN: Mutex<()> = Mutex::new(());

#[cfg(test)]
async fn test_bus() -> Option<Result<Connection, zbus5::Error>> {
    let address = lock(&TEST_ADDRESS).clone()?;
    let builder = match zbus5::connection::Builder::address(address.as_str()) {
        Ok(builder) => builder,
        Err(e) => return Some(Err(e)),
    };
    Some(builder.build().await)
}

pub(crate) async fn system() -> Result<Connection, zbus5::Error> {
    #[cfg(test)]
    if let Some(bus) = test_bus().await {
        return bus;
    }
    Connection::system().await
}

pub(crate) async fn session() -> Result<Connection, zbus5::Error> {
    #[cfg(test)]
    if let Some(bus) = test_bus().await {
        return bus;
    }
    Connection::session().await
}

/// Hears the signals of `sender`'s object `path`, from now on.
pub(crate) async fn hear(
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
pub(crate) async fn owner(client: &Connection, name: &str) -> Result<String, zbus5::Error> {
    client
        .call_method(Some(BUS), "/", Some(BUS), "GetNameOwner", &name)
        .await?
        .body()
        .deserialize()
}

/// The next signal `member` that `from` itself sent: any client of the bus may send one, and a
/// finger must not be recognised on a stranger's word.
pub(crate) async fn signal(
    stream: &mut MessageStream,
    from: &str,
    members: &[&str],
) -> Option<Message> {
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

/// A notification that says what something waits for, and stays until it is answered.
pub(crate) struct Notice {
    session: Connection,
    stream: MessageStream,
    server: String,
    id: u32,
    title: String,
    reason: String,
    cancel: String,
    icon: &'static str,
    markup: bool,
}

/// `text` where the notification server reads markup.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Notice {
    /// Nothing shows before [`Notice::say`]. `cancel` is the button that calls it off.
    pub(crate) async fn new(
        title: String,
        reason: String,
        cancel: String,
        icon: &'static str,
    ) -> Result<Notice, zbus5::Error> {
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
        Ok(Notice {
            stream: hear(&session, NOTIFICATIONS, NOTIFICATIONS_PATH, NOTIFICATIONS).await?,
            server: owner(&session, NOTIFICATIONS).await?,
            session,
            id: 0,
            title,
            reason,
            cancel,
            icon,
            markup: capabilities.iter().any(|c| c == "body-markup"),
        })
    }

    /// Shows the notification with `hint` under the reason, in place of the one before.
    pub(crate) async fn say(&mut self, hint: &str) -> Result<(), zbus5::Error> {
        self.offer(hint, &[]).await
    }

    /// [`Notice::say`], with a button for each of `choices` before the one that calls it off.
    pub(crate) async fn offer(
        &mut self,
        hint: &str,
        choices: &[String],
    ) -> Result<(), zbus5::Error> {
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
        let numbers: Vec<String> = (0..choices.len()).map(|n| n.to_string()).collect();
        let mut actions: Vec<&str> = Vec::new();
        for (number, choice) in numbers.iter().zip(choices) {
            actions.extend([number.as_str(), choice.as_str()]);
        }
        actions.extend(["cancel", self.cancel.as_str()]);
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
                    self.icon,
                    self.title.as_str(),
                    body.as_str(),
                    actions.as_slice(),
                    hints,
                    0i32,
                ),
            )
            .await?
            .body()
            .deserialize()?;
        Ok(())
    }

    /// Waits for an answer: the choice pressed, or `None` when the person calls it off.
    pub(crate) async fn answered(&mut self) -> Option<usize> {
        loop {
            let members = ["ActionInvoked", "NotificationClosed"];
            let Some(message) = signal(&mut self.stream, &self.server, &members).await else {
                // The session's bus went; what is waited for still answers.
                return std::future::pending().await;
            };
            let body = message.body();
            if let Ok((id, action)) = body.deserialize::<(u32, String)>() {
                if id == self.id && action == "cancel" {
                    return None;
                }
                if let (true, Ok(choice)) = (id == self.id, action.parse()) {
                    return Some(choice);
                }
            } else if let Ok((id, why)) = body.deserialize::<(u32, u32)>() {
                // 2: the person closed it. Not when it expired, or was replaced.
                if id == self.id && why == 2 {
                    return None;
                }
            }
        }
    }

    /// Waits for the person to call it off, from the notification.
    pub(crate) async fn called_off(&mut self) {
        while self.answered().await.is_some() {}
    }

    pub(crate) async fn close(self) {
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

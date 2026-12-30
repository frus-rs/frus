//! The glue between the page's state and its WebSocket: one task that connects, brings the
//! messages into the state as they come, and tries again after a failure.
//!
//! It works through a [`StateHandle`], the way to reach a `State` from outside `build`. The
//! task runs on the interface's thread, between frames, and sleeps while there is nothing to
//! read. It belongs to the page: when the page goes away the task ends, and the connection
//! with it.

use std::time::Duration;

use frus::{StateHandle, WebSocket, WebSocketMessage, WebSocketOptions};

use crate::features::chat::states::chatstate::{ChatState, Event};
use crate::models::message::TimeOfDay;

/// How long to try reaching the server before giving up.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Opens a connection to `state.url`, replacing any previous one.
///
/// Takes the state by `&mut` because it is called from places that already hold it: a
/// handler made with `cx.callback`, and `init_state`. The task first runs once they are done.
pub fn connect(state: &mut ChatState, handle: &StateHandle<ChatState>) {
    let session = state.begin_connect();
    let url = state.url.clone();
    let page = handle.clone();
    handle.spawn(async move {
        let retry_in = listen(&page, session, url).await;
        if let Some(delay) = retry_in {
            schedule_retry(page, session, delay);
        }
    });
}

/// Connects and takes in everything the server sends, until the end. Gives the wait before
/// trying again, when the state asks for it.
async fn listen(page: &StateHandle<ChatState>, session: u64, url: String) -> Option<Duration> {
    // `set_state` changes the state and asks for a rebuild.
    let deliver = |event| {
        let mut retry_in = None;
        page.set_state(|state| retry_in = state.apply(session, event, TimeOfDay::now()));
        retry_in
    };
    let connecting = WebSocketOptions::new(url).connect_timeout(CONNECT_TIMEOUT);
    let socket = match connecting.connect().await {
        Ok(socket) => socket,
        Err(error) => return deliver(Event::Failed(error.to_string())),
    };
    if page.read(|state| state.session != session) {
        // Disconnected, or connected elsewhere, meanwhile: dropping the socket closes it.
        return None;
    }
    page.set_state(|state| state.attach(socket.clone()));
    deliver(Event::Connected);
    while let Some(message) = socket.next().await {
        match message {
            Ok(message) => deliver(Event::Received(describe(message))),
            Err(error) => return deliver(Event::Failed(error.to_string())),
        };
    }
    deliver(Event::Closed(closed_with(&socket)))
}

fn describe(message: WebSocketMessage) -> String {
    match message {
        WebSocketMessage::Text(text) => text,
        WebSocketMessage::Binary(bytes) => format!("[{} bytes of binary]", bytes.len()),
    }
}

fn closed_with(socket: &WebSocket) -> Option<String> {
    let close = socket.close_reason()?;
    let code = close.code?;
    Some(if close.reason.is_empty() {
        format!("code {code}")
    } else {
        format!("{} (code {code})", close.reason)
    })
}

/// Tries again after `delay`, unless the reason for it has gone by then.
///
/// `host::after` runs its function on the interface's thread once `delay` has passed. It
/// cannot be cancelled, so the function checks when it runs: the page must still be there
/// ([`StateHandle::is_mounted`]) and still want this very retry (`should_retry`).
fn schedule_retry(page: StateHandle<ChatState>, session: u64, delay: Duration) {
    frus::host::after(delay, move || {
        if page.is_mounted() && page.read(|state| state.should_retry(session)) {
            let again = page.clone();
            page.set_state(|state| connect(state, &again));
        }
    });
}

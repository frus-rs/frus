// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`WebSocket`]: a connection both sides write to whenever they like (feature `net`,
//! milestone 1042). The same code on the desktop, on Android, on iOS and in a browser.
//!
//! ```no_run
//! # async fn run() -> Result<(), frus_shell::WebSocketError> {
//! use frus_shell::{WebSocket, WebSocketMessage};
//!
//! let socket = WebSocket::connect("wss://example.com/chat").await?;
//! socket.send("hello")?;
//! while let Some(message) = socket.next().await {
//!     match message? {
//!         WebSocketMessage::Text(text) => println!("{text}"),
//!         WebSocketMessage::Binary(bytes) => println!("{} bytes", bytes.len()),
//!     }
//! }
//! // The server closed the connection, or this side did.
//! println!("{:?}", socket.close_reason());
//! # Ok(()) }
//! ```

use std::fmt;
#[cfg(web)]
use std::rc::Rc as Shared;
#[cfg(not(web))]
use std::sync::Arc as Shared;
use std::time::Duration;

#[cfg(not(web))]
#[path = "native.rs"]
mod engine;
#[cfg(web)]
#[path = "browser.rs"]
mod engine;
#[cfg(not(web))]
mod frames;

/// What the two sides send each other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebSocketMessage {
    /// Text, always whole characters.
    Text(String),
    /// Bytes.
    Binary(Vec<u8>),
}

impl WebSocketMessage {
    /// The text, when it is one.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Binary(_) => None,
        }
    }

    #[cfg(not(web))]
    fn len(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Binary(bytes) => bytes.len(),
        }
    }
}

impl From<&str> for WebSocketMessage {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for WebSocketMessage {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<Vec<u8>> for WebSocketMessage {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Binary(bytes)
    }
}

/// Why a connection was not made, or ended.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WebSocketError {
    /// What was asked makes no sense: an address that is not `ws://` or `wss://`, a header or
    /// a close code that is not allowed. Trying again changes nothing.
    Invalid(String),
    /// The server could not be reached, or the connection broke: worth trying again.
    Connection(String),
    /// The server answered, but with this HTTP status instead of opening a WebSocket. A browser
    /// does not say, and gives [`Connection`](Self::Connection).
    Refused(u16),
    /// The other side does not follow the protocol, or sent more than
    /// [`max_message_size`](WebSocketOptions::max_message_size).
    Protocol(String),
    /// The connection is closed: nothing more can be sent.
    Closed,
}

impl fmt::Display for WebSocketError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(why) | Self::Connection(why) | Self::Protocol(why) => f.write_str(why),
            Self::Refused(status) => write!(f, "the server answered {status}, not a WebSocket"),
            Self::Closed => f.write_str("the connection is closed"),
        }
    }
}

impl std::error::Error for WebSocketError {}

/// How a connection ended, when it was closed and not lost.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebSocketClose {
    /// The server's code, or this side's when it closed first: 1000 for a normal end. `None`
    /// when the server gave none.
    pub code: Option<u16>,
    /// What came with it, often nothing.
    pub reason: String,
}

/// A connection to be made, with more said than its address.
///
/// ```no_run
/// # async fn run() -> Result<(), frus_shell::WebSocketError> {
/// use std::time::Duration;
/// let socket = frus_shell::WebSocketOptions::new("wss://example.com/chat")
///     .protocol("chat.v2")
///     .ping_interval(Duration::from_secs(30))
///     .connect()
///     .await?;
/// # Ok(()) }
/// ```
#[derive(Clone, Debug)]
pub struct WebSocketOptions {
    url: String,
    protocols: Vec<String>,
    headers: Vec<(String, String)>,
    connect_timeout: Duration,
    ping_interval: Option<Duration>,
    max_message_size: usize,
}

impl WebSocketOptions {
    /// `url` begins with `wss://`, or `ws://` for a connection anyone on the way can read.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            protocols: Vec::new(),
            headers: Vec::new(),
            connect_timeout: Duration::from_secs(30),
            ping_interval: None,
            max_message_size: 64 * 1024 * 1024,
        }
    }

    /// A subprotocol this side speaks, the preferred one first. The server chooses:
    /// [`WebSocket::protocol`].
    #[must_use]
    pub fn protocol(mut self, name: impl Into<String>) -> Self {
        self.protocols.push(name.into());
        self
    }

    /// A header of the request, such as `Authorization`. **Not in a browser**, which lets a
    /// page add none: connecting then answers [`WebSocketError::Invalid`]. What works
    /// everywhere is a token in the address or in the first message.
    #[must_use]
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// How long connecting may take, 30 seconds unless said.
    #[must_use]
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Asks the server for a sign of life this often, and ends the connection with a
    /// [`WebSocketError::Connection`] when none comes before the next time. Without it, a
    /// network that went away without a word (a phone that left the Wi-Fi) is noticed only
    /// when something is sent. It also keeps the connection open through routers that forget
    /// a silent one, after 30 to 60 seconds for some.
    ///
    /// Off unless asked: each one wakes a phone's radio. A browser does this by itself, and
    /// ignores it.
    #[must_use]
    pub fn ping_interval(mut self, interval: Duration) -> Self {
        self.ping_interval = Some(interval).filter(|interval| !interval.is_zero());
        self
    }

    /// The largest message taken from the server, 64 MB unless said. A larger one ends the
    /// connection. A browser has its own limit, and ignores this.
    #[must_use]
    pub fn max_message_size(mut self, bytes: usize) -> Self {
        self.max_message_size = bytes;
        self
    }

    /// Connects.
    ///
    /// # Errors
    ///
    /// See [`WebSocketError`]: [`Connection`](WebSocketError::Connection) is the one worth
    /// trying again after a moment.
    pub async fn connect(self) -> Result<WebSocket, WebSocketError> {
        for name in &self.protocols {
            if !is_token(name) {
                let why = format!("\"{name}\" cannot be the name of a subprotocol");
                return Err(WebSocketError::Invalid(why));
            }
        }
        Ok(WebSocket {
            engine: Shared::new(engine::Engine::connect(self).await?),
        })
    }
}

/// A connection to a server. Its copies are the same connection, which closes when the last
/// one is dropped.
///
/// Sending never waits: the message is queued and goes in its turn. Receiving is
/// [`next`](Self::next), in a task of the interface (`frus::spawn_local`) or in
/// `cx.use_stream`.
#[derive(Clone)]
pub struct WebSocket {
    engine: Shared<engine::Engine>,
}

impl fmt::Debug for WebSocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebSocket")
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

impl WebSocket {
    /// Connects to `url` (`wss://…` or `ws://…`). See [`WebSocketOptions`] for more.
    ///
    /// # Errors
    ///
    /// See [`WebSocketOptions::connect`].
    pub async fn connect(url: impl Into<String>) -> Result<Self, WebSocketError> {
        WebSocketOptions::new(url).connect().await
    }

    /// The next message, or the reason the connection was lost, once. `None` when it is over:
    /// [`close_reason`](Self::close_reason) then says how it was closed.
    ///
    /// Each message goes to one caller: with several copies waiting, any of them gets it.
    pub async fn next(&self) -> Option<Result<WebSocketMessage, WebSocketError>> {
        self.engine.next().await
    }

    /// Sends a text or bytes, after what is already waiting to go.
    ///
    /// # Errors
    ///
    /// [`WebSocketError::Closed`] once the connection is over or closing. `Ok` says the message
    /// is on its way, not that it arrived: only an answer from the server says that.
    pub fn send(&self, message: impl Into<WebSocketMessage>) -> Result<(), WebSocketError> {
        self.engine.send(message.into())
    }

    /// How many bytes wait to go: for a sender of large things, that must not go faster than
    /// the network.
    pub fn buffered_amount(&self) -> usize {
        self.engine.buffered_amount()
    }

    /// Whether messages can be sent.
    pub fn is_open(&self) -> bool {
        self.engine.is_open()
    }

    /// The subprotocol the server chose, of those asked for.
    pub fn protocol(&self) -> Option<&str> {
        self.engine.protocol()
    }

    /// Closes the connection, once what was sent before is gone. Messages the server had already
    /// sent still come from [`next`](Self::next), then `None`.
    pub fn close(&self) {
        self.engine.close(1000, "");
    }

    /// [`close`](Self::close) with something said: `code` is 1000, or one of the application's
    /// own from 3000 to 4999; `reason` has 123 bytes at most.
    ///
    /// # Errors
    ///
    /// [`WebSocketError::Invalid`] for another code or a longer reason: nothing is closed.
    pub fn close_with(&self, code: u16, reason: &str) -> Result<(), WebSocketError> {
        if code != 1000 && !(3000..5000).contains(&code) {
            let why = format!("{code} is not a code an application may close with");
            return Err(WebSocketError::Invalid(why));
        }
        if reason.len() > 123 {
            let why = "the reason to close with is longer than 123 bytes";
            return Err(WebSocketError::Invalid(why.into()));
        }
        self.engine.close(code, reason);
        Ok(())
    }

    /// How the connection was closed. `None` while it is open, and when it was lost.
    pub fn close_reason(&self) -> Option<WebSocketClose> {
        self.engine.close_reason()
    }
}

/// Whether `name` is a word HTTP accepts as a header's name or a subprotocol's.
fn is_token(name: &str) -> bool {
    let plain = |c: u8| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c);
    !name.is_empty() && name.bytes().all(plain)
}

#[cfg(all(test, not(web)))]
mod tests;

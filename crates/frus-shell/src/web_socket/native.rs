// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The WebSocket off the Web: a TCP connection, TLS over it, and two threads that sleep until
//! there is something to do. One reads, the other alone writes: nothing is asked again and
//! again, so a connection where nothing happens costs nothing. A third one counts time, only
//! while there is some to count: between pings, or once this side has said goodbye.

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection};

use super::frames::{Broken, Decoder, Incoming, Outgoing};
use super::{is_token, WebSocketClose, WebSocketError, WebSocketMessage, WebSocketOptions};

/// How many messages wait for the application before the server is made to wait.
const AHEAD: usize = 64;
/// How long the server has to answer a goodbye, or to take a piece of what goes before it.
const GOODBYE: Duration = Duration::from_secs(5);
/// The most a server's answer to the request may be.
const LARGEST_HEAD: usize = 64 * 1024;

/// What the writing thread is told.
enum Order {
    Send(Outgoing),
    /// The reading thread is done.
    Stop,
    /// TLS has something of its own to say.
    Flush,
}

/// What both threads and the application see.
struct State {
    orders: Sender<Order>,
    /// Bytes the application sent that have not gone.
    waiting: AtomicUsize,
    /// Something came from the server since the last ping.
    alive: AtomicBool,
    /// The reading thread waits for the application to take a message.
    held: AtomicBool,
    end: Mutex<End>,
    /// Wakes the thread that counts time.
    changed: Condvar,
    messages: async_channel::Sender<WebSocketMessage>,
}

struct End {
    /// No more is sent.
    closing: bool,
    /// What this side closed with.
    said: Option<WebSocketClose>,
    /// How it ended: given to the application once when it is an error.
    how: Option<Result<WebSocketClose, WebSocketError>>,
    /// When something last went to the server, or was last asked to.
    moved: Instant,
    /// The socket is shut, and both threads end.
    over: bool,
}

impl State {
    fn end(&self) -> MutexGuard<'_, End> {
        self.end.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn order(&self, order: Order) {
        // It fails when the writing thread has ended: so has the connection.
        let _ = self.orders.send(order);
    }

    /// Says goodbye, unless it was done.
    fn goodbye(&self, close: WebSocketClose, ours: bool) -> bool {
        let mut end = self.end();
        if std::mem::replace(&mut end.closing, true) {
            return false;
        }
        end.moved = Instant::now();
        self.order(Order::Send(Outgoing::Close(
            close.code,
            close.reason.clone(),
        )));
        end.said = ours.then_some(close);
        self.changed.notify_all();
        true
    }

    /// The connection is over. The first word stands.
    fn finish(&self, how: Result<WebSocketClose, WebSocketError>) {
        let mut end = self.end();
        end.closing = true;
        if end.how.is_none() {
            end.how = Some(match (how, end.said.take()) {
                // This side was leaving: that the server did not say goodbye is no loss.
                (Err(WebSocketError::Connection(_)), Some(said)) => Ok(said),
                (how, _) => how,
            });
        }
        // What was received is still there to be taken.
        self.messages.close();
        self.changed.notify_all();
    }

    /// Counts the time, until the connection is over: ends one whose server gives no sign of
    /// life between two pings, or does not let this side leave.
    fn watch(&self, tcp: &TcpStream, ping: Option<Duration>) {
        let mut asked = Instant::now();
        let mut end = self.end();
        while !end.over {
            let until = match (end.closing, ping) {
                (true, _) => end.moved + GOODBYE,
                (false, Some(every)) => asked + every,
                (false, None) => return,
            };
            let left = until.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                let woken = self.changed.wait_timeout(end, left);
                end = woken.unwrap_or_else(PoisonError::into_inner).0;
                continue;
            }
            let held = self.held.load(Ordering::Relaxed);
            if !end.closing && (self.alive.swap(false, Ordering::Relaxed) || held) {
                self.order(Order::Send(Outgoing::Ping));
                asked = Instant::now();
                continue;
            }
            drop(end);
            self.finish(Err(lost("the server gives no sign of life")));
            // Both threads wake, whatever they were waiting for.
            let _ = tcp.shutdown(Shutdown::Both);
            return;
        }
    }
}

pub(super) struct Engine {
    state: Arc<State>,
    messages: async_channel::Receiver<WebSocketMessage>,
    protocol: Option<String>,
    tcp: Arc<TcpStream>,
    /// Whether a thread counts time already.
    watched: bool,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.close(1000, "");
        // Nobody reads any more: the reading thread must not wait for it.
        self.messages.close();
    }
}

impl Engine {
    pub async fn connect(options: WebSocketOptions) -> Result<Self, WebSocketError> {
        blocking::unblock(move || Self::open(&options, crate::dio::tls::system_client_config)).await
    }

    /// Connects, on a thread that may wait.
    pub fn open(
        options: &WebSocketOptions,
        tls: impl FnOnce() -> Arc<ClientConfig>,
    ) -> Result<Self, WebSocketError> {
        let address = Address::read(&options.url)?;
        let request = request(options, &address)?;
        let until = Instant::now() + options.connect_timeout;
        let tcp = reach(&address, until)?;
        let mut timed = Timed(&tcp, until);
        let mut secured = match address.secure {
            true => Some(secure(&mut timed, &address, tls())?),
            false => None,
        };
        let (protocol, mut first) = match &mut secured {
            Some(tls) => greet(&mut rustls::Stream::new(tls, &mut timed), &request, options),
            None => greet(&mut timed, &request, options),
        }?;
        if let Some(tls) = &mut secured {
            // What came with the answer and was decrypted, but not read.
            first.extend(decrypt(tls, &[])?.0);
        }
        for forget in [TcpStream::set_read_timeout, TcpStream::set_write_timeout] {
            forget(&tcp, None).map_err(lost)?;
        }

        let (orders, given) = std::sync::mpsc::channel();
        let (sender, messages) = async_channel::bounded(AHEAD);
        let state = Arc::new(State {
            orders,
            waiting: AtomicUsize::new(0),
            alive: AtomicBool::new(true),
            held: AtomicBool::new(false),
            end: Mutex::new(End {
                closing: false,
                said: None,
                how: None,
                moved: Instant::now(),
                over: false,
            }),
            changed: Condvar::new(),
            messages: sender,
        });
        let tls = secured.map(|tls| Arc::new(Mutex::new(tls)));
        let tcp = Arc::new(tcp);
        let engine = Self {
            state: state.clone(),
            messages,
            protocol,
            tcp: tcp.clone(),
            watched: options.ping_interval.is_some(),
        };
        let reading = Reading {
            tcp: tcp.clone(),
            tls: tls.clone(),
            state: state.clone(),
        };
        let writing = Writing {
            tcp: tcp.clone(),
            tls,
            state: state.clone(),
            random: rustls::crypto::ring::default_provider().secure_random,
        };
        let mut decoder = Decoder::new(options.max_message_size);
        decoder.feed(&first);
        thread("frus-websocket-out", move || writing.run(&given))?;
        thread("frus-websocket-in", move || reading.run(decoder))?;
        if let Some(every) = options.ping_interval {
            thread("frus-websocket-time", move || {
                state.watch(&tcp, Some(every))
            })?;
        }
        Ok(engine)
    }

    pub async fn next(&self) -> Option<Result<WebSocketMessage, WebSocketError>> {
        match self.messages.recv().await {
            Ok(message) => Some(Ok(message)),
            Err(_) => {
                let mut end = self.state.end();
                match end.how.take() {
                    Some(Err(why)) => {
                        end.how = Some(Err(WebSocketError::Closed));
                        Some(why).filter(|why| *why != WebSocketError::Closed)
                    }
                    closed => {
                        end.how = closed;
                        None
                    }
                }
                .map(Err)
            }
        }
    }

    pub fn send(&self, message: WebSocketMessage) -> Result<(), WebSocketError> {
        // Under the lock, so that nothing is queued after a goodbye.
        let end = self.state.end();
        if end.closing {
            return Err(WebSocketError::Closed);
        }
        self.state
            .waiting
            .fetch_add(message.len(), Ordering::Relaxed);
        self.state.order(Order::Send(Outgoing::Message(message)));
        Ok(())
    }

    pub fn close(&self, code: u16, reason: &str) {
        let close = WebSocketClose {
            code: Some(code),
            reason: reason.to_owned(),
        };
        if self.state.goodbye(close, true) && !self.watched {
            let (state, tcp) = (self.state.clone(), self.tcp.clone());
            if thread("frus-websocket-time", move || state.watch(&tcp, None)).is_err() {
                // No thread to wait with: it is not waited for.
                let _ = self.tcp.shutdown(Shutdown::Both);
            }
        }
    }

    pub fn buffered_amount(&self) -> usize {
        self.state.waiting.load(Ordering::Relaxed)
    }

    pub fn is_open(&self) -> bool {
        !self.state.end().closing
    }

    pub fn protocol(&self) -> Option<&str> {
        self.protocol.as_deref()
    }

    pub fn close_reason(&self) -> Option<WebSocketClose> {
        let end = self.state.end();
        end.how.as_ref()?.as_ref().ok().cloned()
    }
}

fn thread(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), WebSocketError> {
    let started = std::thread::Builder::new().name(name.into()).spawn(work);
    started.map(drop).map_err(lost)
}

fn lost(why: impl std::fmt::Display) -> WebSocketError {
    WebSocketError::Connection(why.to_string())
}

type Tls = Arc<Mutex<ClientConnection>>;

fn lock(tls: &Tls) -> MutexGuard<'_, ClientConnection> {
    tls.lock().unwrap_or_else(PoisonError::into_inner)
}

// --- The thread that reads ---

struct Reading {
    tcp: Arc<TcpStream>,
    tls: Option<Tls>,
    state: Arc<State>,
}

impl Reading {
    fn run(self, mut decoder: Decoder) {
        let how = self.read(&mut decoder);
        self.state.finish(how);
        self.state.order(Order::Stop);
        // Nothing left to read: this thread sees to it that the other one ends.
        self.state.watch(&self.tcp, None);
    }

    /// Until the server says goodbye, or the connection is lost.
    fn read(&self, decoder: &mut Decoder) -> Result<WebSocketClose, WebSocketError> {
        let mut raw = vec![0; 16 * 1024];
        loop {
            while let Some(incoming) = decoder.next().map_err(|broken| self.broken(broken))? {
                if let Some(close) = self.take(incoming) {
                    return Ok(close);
                }
            }
            let count = match (&*self.tcp).read(&mut raw) {
                Ok(0) => return Err(lost("the server ended the connection")),
                Ok(count) => count,
                Err(why) if why.kind() == ErrorKind::Interrupted => continue,
                Err(why) => return Err(lost(why)),
            };
            self.state.alive.store(true, Ordering::Relaxed);
            match &self.tls {
                None => decoder.feed(&raw[..count]),
                Some(tls) => {
                    let (plain, more) = decrypt(&mut lock(tls), &raw[..count])?;
                    decoder.feed(&plain);
                    if more {
                        self.state.order(Order::Flush);
                    }
                }
            }
        }
    }

    /// The goodbye, when `incoming` is that.
    fn take(&self, incoming: Incoming) -> Option<WebSocketClose> {
        match incoming {
            Incoming::Message(message) => {
                self.state.held.store(true, Ordering::Relaxed);
                // Nobody takes messages any more: only the goodbye is waited for.
                let _ = self.state.messages.send_blocking(message);
                self.state.held.store(false, Ordering::Relaxed);
            }
            Incoming::Ping(payload) => self.state.order(Order::Send(Outgoing::Pong(payload))),
            Incoming::Pong => {}
            Incoming::Close(code, reason) => {
                // Said back, as it has to be.
                let back = WebSocketClose {
                    code,
                    reason: String::new(),
                };
                self.state.goodbye(back, false);
                return Some(WebSocketClose { code, reason });
            }
        }
        None
    }

    fn broken(&self, Broken(code, why): Broken) -> WebSocketError {
        let close = WebSocketClose {
            code: Some(code),
            reason: why.to_owned(),
        };
        self.state.goodbye(close, false);
        WebSocketError::Protocol(format!("the server sent {why}"))
    }
}

/// What `raw` holds once decrypted, and whether TLS has something to answer.
fn decrypt(tls: &mut ClientConnection, raw: &[u8]) -> Result<(Vec<u8>, bool), WebSocketError> {
    let (mut raw, mut plain) = (raw, Vec::new());
    loop {
        match tls.reader().read_to_end(&mut plain) {
            Ok(_) => break, // the server's TLS has said goodbye
            Err(why) if why.kind() == ErrorKind::WouldBlock => {}
            Err(why) => return Err(lost(why)),
        }
        if raw.is_empty() {
            break;
        }
        tls.read_tls(&mut raw).map_err(lost)?;
        tls.process_new_packets().map_err(lost)?;
    }
    Ok((plain, tls.wants_write()))
}

// --- The thread that writes ---

struct Writing {
    tcp: Arc<TcpStream>,
    tls: Option<Tls>,
    state: Arc<State>,
    random: &'static dyn rustls::crypto::SecureRandom,
}

impl Writing {
    fn run(self, orders: &Receiver<Order>) {
        if let Err(why) = self.write(orders) {
            self.state.finish(Err(why));
        }
        // Wakes the reading thread too, if it still waits for the server.
        let _ = self.tcp.shutdown(Shutdown::Both);
        self.state.end().over = true;
        self.state.changed.notify_all();
    }

    fn write(&self, orders: &Receiver<Order>) -> Result<(), WebSocketError> {
        while let Ok(order) = orders.recv() {
            let frame = match order {
                Order::Send(frame) => frame,
                Order::Flush => {
                    self.put(&[])?;
                    continue;
                }
                Order::Stop => break,
            };
            let sent = match &frame {
                Outgoing::Message(message) => message.len(),
                _ => 0,
            };
            let mut mask = [0; 4];
            self.random
                .fill(&mut mask)
                .map_err(|_| lost("the system has no random numbers"))?;
            self.put(&frame.frame(mask))?;
            self.state.waiting.fetch_sub(sent, Ordering::Relaxed);
        }
        Ok(())
    }

    /// Writes `bytes`, and whatever TLS has to say.
    fn put(&self, bytes: &[u8]) -> Result<(), WebSocketError> {
        let mut rest = bytes;
        loop {
            // A piece at a time, to know that a slow network still moves.
            let (piece, after) = rest.split_at(rest.len().min(16 * 1024));
            match &self.tls {
                None => (&*self.tcp).write_all(piece),
                Some(tls) => {
                    let sealed = encrypt(&mut lock(tls), piece).map_err(lost)?;
                    // The lock is not held any more: the reading thread needs it.
                    (&*self.tcp).write_all(&sealed)
                }
            }
            .map_err(lost)?;
            self.state.end().moved = Instant::now();
            rest = after;
            if rest.is_empty() {
                return Ok(());
            }
        }
    }
}

/// What to send for the server to read `plain`, and whatever else TLS has to say.
fn encrypt(tls: &mut ClientConnection, plain: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut sealed = Vec::new();
    tls.writer().write_all(plain)?;
    while tls.wants_write() {
        tls.write_tls(&mut sealed)?;
    }
    Ok(sealed)
}

// --- Connecting ---

/// Where a `ws://` or `wss://` address leads.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Address {
    pub secure: bool,
    /// Without the brackets of an IPv6 one.
    pub host: String,
    pub port: u16,
    /// What the `Host` header says.
    pub authority: String,
    /// The path and the query.
    pub path: String,
}

impl Address {
    pub fn read(url: &str) -> Result<Self, WebSocketError> {
        let wrong = |why: &str| WebSocketError::Invalid(format!("\"{url}\" {why}"));
        let Some((scheme, rest)) = url.split_once("://") else {
            return Err(wrong("is not an address"));
        };
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "wss" => true,
            "ws" => false,
            _ => return Err(wrong("does not begin with ws:// or wss://")),
        };
        // It goes into the request as it is.
        if !url.bytes().all(|c| c.is_ascii_graphic()) {
            return Err(wrong("has a space or a character to be percent-encoded"));
        }
        let rest = rest.split('#').next().unwrap_or_default();
        let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        if authority.contains('@') {
            return Err(wrong("has a name in it: send it in a header"));
        }
        let (host, port) = match authority.strip_prefix('[') {
            Some(six) => match six.split_once(']') {
                Some((host, "")) => (host, None),
                Some((host, port)) => (host, port.strip_prefix(':').or(Some("no"))),
                None => return Err(wrong("has no host")),
            },
            None => match authority.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            },
        };
        let usual = if secure { 443 } else { 80 };
        let port = match port {
            None | Some("") => usual,
            Some(port) => port
                .parse()
                .map_err(|_| wrong("has a port that is not one"))?,
        };
        if host.is_empty() {
            return Err(wrong("has no host"));
        }
        let shown = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        Ok(Self {
            secure,
            host: host.to_owned(),
            port,
            authority: if port == usual {
                shown
            } else {
                format!("{shown}:{port}")
            },
            path: match path.starts_with('/') {
                true => path.to_owned(),
                false => format!("/{path}"),
            },
        })
    }
}

/// The time left before `until`.
fn left(until: Instant) -> Result<Duration, WebSocketError> {
    let left = until.saturating_duration_since(Instant::now());
    match left.is_zero() {
        true => Err(lost("the server did not answer in time")),
        false => Ok(left),
    }
}

/// The first of the host's addresses that answers.
fn reach(address: &Address, until: Instant) -> Result<TcpStream, WebSocketError> {
    let found = (address.host.as_str(), address.port)
        .to_socket_addrs()
        .map_err(lost)?;
    let mut failed = lost("the server's name leads nowhere");
    for place in found {
        match TcpStream::connect_timeout(&place, left(until)?) {
            Ok(tcp) => {
                // A message goes at once, however small.
                tcp.set_nodelay(true).map_err(lost)?;
                return Ok(tcp);
            }
            Err(why) => failed = lost(why),
        }
    }
    Err(failed)
}

fn limit(tcp: &TcpStream, until: Instant) -> Result<(), WebSocketError> {
    let left = Some(left(until)?);
    tcp.set_read_timeout(left)
        .and_then(|()| tcp.set_write_timeout(left))
        .map_err(lost)
}

fn secure(
    tcp: &mut Timed<'_>,
    address: &Address,
    config: Arc<ClientConfig>,
) -> Result<ClientConnection, WebSocketError> {
    let name = ServerName::try_from(address.host.clone())
        .map_err(|_| WebSocketError::Invalid(format!("\"{}\" is not a host", address.host)))?;
    let mut tls = ClientConnection::new(config, name).map_err(lost)?;
    while tls.is_handshaking() {
        tls.complete_io(tcp).map_err(waited)?;
    }
    Ok(tls)
}

/// What a network error says, a wait that was too long included.
fn waited(why: std::io::Error) -> WebSocketError {
    match why.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => lost("the server did not answer in time"),
        _ => lost(why),
    }
}

/// The request to open a WebSocket, and what the answer must hold.
struct Greeting {
    head: String,
    accept: String,
}

fn request(options: &WebSocketOptions, address: &Address) -> Result<Greeting, WebSocketError> {
    let mut nonce = [0; 16];
    rustls::crypto::ring::default_provider()
        .secure_random
        .fill(&mut nonce)
        .map_err(|_| lost("the system has no random numbers"))?;
    let key = base64(&nonce);
    let mut head = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n",
        address.path, address.authority
    );
    if !options.protocols.is_empty() {
        let names = options.protocols.join(", ");
        head.push_str(&format!("Sec-WebSocket-Protocol: {names}\r\n"));
    }
    for (name, value) in &options.headers {
        let ours = ["host", "upgrade", "connection"];
        let lower = name.to_ascii_lowercase();
        if !is_token(name) || ours.contains(&&*lower) || lower.starts_with("sec-websocket-") {
            let why = format!("\"{name}\" is not a header that can be added");
            return Err(WebSocketError::Invalid(why));
        }
        // A line break would begin another header.
        if value.chars().any(char::is_control) {
            let why = format!("the header \"{name}\" has a line break in it");
            return Err(WebSocketError::Invalid(why));
        }
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    Ok(Greeting {
        head,
        accept: accept(&key),
    })
}

/// What a server that understood answers to `key`.
pub(super) fn accept(key: &str) -> String {
    let said = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, said.as_bytes());
    base64(digest.as_ref())
}

fn base64(bytes: &[u8]) -> String {
    let mut text = crate::base64url::encode(bytes)
        .replace('-', "+")
        .replace('_', "/");
    while text.len() % 4 != 0 {
        text.push('=');
    }
    text
}

/// A connection that gives up at a moment, however slowly the bytes come.
struct Timed<'a>(&'a TcpStream, Instant);

impl Read for Timed<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        limit(self.0, self.1).map_err(|_| ErrorKind::TimedOut)?;
        (&mut &*self.0).read(bytes)
    }
}

impl Write for Timed<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        limit(self.0, self.1).map_err(|_| ErrorKind::TimedOut)?;
        (&mut &*self.0).write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Asks for a WebSocket. Gives the protocol the server chose, and what it sent right after its
/// answer.
fn greet(
    server: &mut (impl Read + Write),
    request: &Greeting,
    options: &WebSocketOptions,
) -> Result<(Option<String>, Vec<u8>), WebSocketError> {
    server.write_all(request.head.as_bytes()).map_err(waited)?;
    server.flush().map_err(waited)?;
    let (mut answer, mut piece) = (Vec::new(), [0; 4096]);
    let end = loop {
        let from = answer.len();
        match server.read(&mut piece).map_err(waited)? {
            0 => return Err(lost("the server ended the connection")),
            count => answer.extend_from_slice(&piece[..count]),
        }
        let from = from.saturating_sub(3);
        if let Some(at) = answer[from..].windows(4).position(|w| w == b"\r\n\r\n") {
            break from + at;
        }
        if answer.len() > LARGEST_HEAD {
            return Err(WebSocketError::Protocol(
                "the server's answer has no end".into(),
            ));
        }
    };
    let after = answer.split_off(end + 4);
    let answer = String::from_utf8_lossy(&answer);
    let mut lines = answer.split("\r\n");
    let status = lines.next().unwrap_or_default();
    let status = status
        .strip_prefix("HTTP/1.")
        .and_then(|rest| rest.split(' ').nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| WebSocketError::Protocol("the server does not speak HTTP".into()))?;
    if status != 101 {
        return Err(WebSocketError::Refused(status));
    }
    let headers: Vec<(&str, &str)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim(), value.trim()))
        .collect();
    let header = |wanted: &str| {
        let mut found = headers.iter();
        found
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, value)| *value)
    };
    let upgraded = header("Upgrade").is_some_and(|to| to.eq_ignore_ascii_case("websocket"));
    if !upgraded || header("Sec-WebSocket-Accept") != Some(&request.accept) {
        let why = "the server's answer is not a WebSocket's";
        return Err(WebSocketError::Protocol(why.into()));
    }
    let protocol = header("Sec-WebSocket-Protocol").map(str::to_owned);
    let unasked = protocol
        .as_ref()
        .is_some_and(|chosen| !options.protocols.contains(chosen));
    if unasked || header("Sec-WebSocket-Extensions").is_some_and(|names| !names.is_empty()) {
        let why = "the server chose what was not asked for";
        return Err(WebSocketError::Protocol(why.into()));
    }
    Ok((protocol, after))
}

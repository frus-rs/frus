// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Windows and Linux (milestone 1055): the application keeps a connection to a UnifiedPush server
//! of the developer's choosing, one that speaks as ntfy does. The address is a Web Push
//! subscription, as a browser's.
//!
//! Two processes may listen: the application, and one with no window that [`listen`] runs for the
//! time it is closed. The window holds a lock while it lives, and the other then leaves it every
//! message.
//!
//! Windows' own service is the other way there ([`wns`](crate::wns)): it needs no such process.

use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::{prelude::BASE64_STANDARD, prelude::BASE64_URL_SAFE_NO_PAD as BASE64, Engine};
use frus::plugin::{Answer, Emitter, Handler, PluginError};
use frus::{
    log, Lifecycle, SystemNotification, WebSocketError, WebSocketMessage, WebSocketOptions,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::access::Access;
use crate::web_push::Keys;
#[cfg(windows)]
use crate::wns;
use crate::{Message, Notification, PushApi, ServerAccess, Service, HEADLESS, LISTEN};

const SERVICE: &str = "server";
#[cfg(windows)]
const WNS: &str = "wns";
/// What is kept for the application until it asks: messages that came before it did.
const WAITING: usize = 100;
/// A connection that says nothing is asked whether it is there: the computer may have slept.
const PING: Duration = Duration::from_secs(120);
/// How often the listener looks at what the window changed.
const WATCH: Duration = Duration::from_secs(10);
/// How long a process Windows started for a message stays for the next one, which Windows gives it
/// rather than start another.
#[cfg(windows)]
const QUIET: Duration = Duration::from_secs(5);
const CONNECT: Duration = Duration::from_secs(15);
const LONGEST_WAIT: Duration = Duration::from_secs(300);

// --- What is kept on the disk ---

/// The address this device has, and up to where its messages were read.
#[derive(Clone, Serialize, Deserialize)]
struct Address {
    server: String,
    topic: String,
    own: String,
    auth: String,
    /// The time of the last message, in seconds, and the ids of those of that second.
    since: i64,
    seen: Vec<String>,
}

impl Address {
    fn new(server: &str) -> Option<Self> {
        const LETTERS: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789ab";
        // What a server knows a UnifiedPush address by: `up` and twelve letters, no one's guess.
        let mut random = [0; 12];
        getrandom::fill(&mut random).ok()?;
        let topic = random.map(|n| char::from(LETTERS[usize::from(n) % 64]));
        let keys = Keys::new()?;
        Some(Self {
            server: server.to_owned(),
            topic: format!("up{}", String::from_iter(topic)),
            own: BASE64.encode(keys.own),
            auth: BASE64.encode(keys.auth),
            since: now(),
            seen: Vec::new(),
        })
    }

    fn keys(&self) -> Option<Keys> {
        Some(Keys {
            own: BASE64.decode(&self.own).ok()?.try_into().ok()?,
            auth: BASE64.decode(&self.auth).ok()?.try_into().ok()?,
        })
    }

    /// What the server that sends is given: a Web Push subscription.
    fn token(&self) -> Option<String> {
        subscription(
            &format!("{}/{}?up=1", self.server, self.topic),
            &self.keys()?,
        )
    }

    /// Where its messages come from, those missed first.
    fn stream(&self) -> String {
        let server = self.server.replacen("http", "ws", 1);
        format!("{server}/{}/ws?since={}", self.topic, self.since)
    }

    /// Whether the message `id` of the time `at` is a new one; it no longer is afterwards.
    fn take(&mut self, id: &str, at: i64) -> bool {
        if at < self.since || self.seen.iter().any(|seen| seen == id) {
            return false;
        }
        if at > self.since {
            self.since = at;
            self.seen.clear();
        }
        self.seen.push(id.to_owned());
        true
    }
}

/// A Web Push subscription: where to send, and the keys to encrypt with.
fn subscription(endpoint: &str, keys: &Keys) -> Option<String> {
    let keys = serde_json::json!({
        "p256dh": BASE64.encode(keys.point()?),
        "auth": BASE64.encode(keys.auth),
    });
    Some(serde_json::json!({ "endpoint": endpoint, "keys": keys }).to_string())
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs() as i64)
}

/// The files of the application this keeps.
#[derive(Clone)]
struct Place(PathBuf);

impl Place {
    fn here() -> Result<Self, PluginError> {
        frus::app_data_dir()
            .map(Self)
            .ok_or_else(|| failed("the application has no folder for its data"))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(format!("frus-push{name}"))
    }

    fn address(&self) -> Option<Address> {
        let text = std::fs::read(self.file(".json")).ok()?;
        serde_json::from_slice(&text).ok()
    }

    fn keep(&self, address: &Address) -> std::io::Result<()> {
        whole(&self.file(".json"), &serde_json::to_vec(address)?)
    }

    fn access(&self) -> Access {
        Access {
            mark: self.file(".access"),
        }
    }

    /// Holds the lock `name`; `None` when another process does.
    fn lock(&self, name: &str) -> std::io::Result<Option<File>> {
        let mut options = OpenOptions::new();
        let file = options.create(true).truncate(false).write(true);
        let file = file.open(self.file(name))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(why)) => Err(why),
        }
    }
}

/// Writes a file at once: the other process reads the old one or the new one.
pub(crate) fn whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let beside = path.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&beside, bytes)?;
    std::fs::rename(&beside, path)
}

fn failed(why: impl std::fmt::Display) -> PluginError {
    PluginError::new("failed", why.to_string())
}

// --- What a server sends ---

/// What ntfy says of each message.
#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    id: String,
    #[serde(default)]
    time: i64,
    event: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    encoding: String,
}

impl Line {
    fn body(&self) -> Option<Vec<u8>> {
        match self.encoding.as_str() {
            "base64" => BASE64_STANDARD.decode(&self.message).ok(),
            _ => Some(self.message.clone().into_bytes()),
        }
    }
}

/// The text a server sent. Anything but a JSON object is the data's `text`, as in a browser; `id`
/// is the message's when it gives none; WNS has none to give.
fn read(text: &[u8], id: &str) -> Message {
    let named = |id: &str| (!id.is_empty()).then(|| id.to_owned());
    let all = String::from_utf8_lossy(text);
    let Ok(Value::Object(from)) = serde_json::from_str(&all) else {
        let text = (!all.is_empty()).then(|| ("text".to_owned(), all.into_owned()));
        return Message {
            id: named(id),
            data: text.into_iter().collect(),
            ..Message::default()
        };
    };
    let plain = |value: &Value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let text = |from: &serde_json::Map<String, Value>, key: &str| {
        from.get(key).filter(|value| !value.is_null()).map(plain)
    };
    let shown = from.get("notification").and_then(Value::as_object);
    let data = from.get("data").and_then(Value::as_object);
    Message {
        id: text(&from, "id").or_else(|| named(id)),
        from: text(&from, "from"),
        sent_at: from.get("sent_at").and_then(Value::as_i64),
        collapse_key: text(&from, "collapse_key"),
        notification: shown.map(|shown| Notification {
            title: text(shown, "title"),
            body: text(shown, "body"),
            image: text(shown, "image"),
        }),
        data: data
            .into_iter()
            .flatten()
            .map(|(key, value)| (key.clone(), plain(value)))
            .collect(),
    }
}

// --- The connection ---

/// Who listens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Window,
    Closed,
}

#[derive(Default)]
struct Side {
    server: Option<String>,
    /// The Azure application WNS sends for.
    #[cfg(windows)]
    wns: Option<String>,
    /// Whether a thread keeps WNS' address fresh.
    #[cfg(windows)]
    renewing: bool,
    /// Counts the changes of address: a connection ends at the next.
    turn: u64,
    listening: bool,
    /// The server did not let this device read its messages.
    refused: bool,
    /// What waits on the connection, to be told of the next turn.
    waits: Option<Waker>,
    messages: Option<Emitter<Message>>,
    opened: Option<Emitter<Message>>,
    waiting: Vec<Message>,
    waiting_opened: Vec<Message>,
}

static SIDE: OnceLock<Mutex<Side>> = OnceLock::new();
static CHANGED: Condvar = Condvar::new();

fn side() -> MutexGuard<'static, Side> {
    let side = SIDE.get_or_init(Mutex::default);
    side.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Ends the connection there is, and any wait for the next.
fn turn(side: &mut Side) {
    side.turn += 1;
    if let Some(waits) = side.waits.take() {
        waits.wake();
    }
    CHANGED.notify_all();
}

/// Waits for `work`, but no longer than `turn` lasts: `None` when it ended first. A server that
/// is slow to answer, or to say goodbye, holds nobody back.
fn while_turn<T>(turn: u64, work: impl Future<Output = T>) -> Option<T> {
    let mut work = pin!(work);
    pollster::block_on(std::future::poll_fn(|cx| {
        {
            let mut side = side();
            if side.turn != turn {
                return Poll::Ready(None);
            }
            side.waits = Some(cx.waker().clone());
        }
        work.as_mut().poll(cx).map(Some)
    }))
}

/// Starts listening in the application's process, when it has an address and does not yet.
fn start() {
    let Ok(place) = Place::here() else { return };
    // The listener's own process may ask for the token, from the `push` entry point: it is not
    // the window for that.
    if place.address().is_none() || LISTENER.load(Ordering::Relaxed) {
        return;
    }
    if let Err(why) = listener(&place) {
        log::warn!("push: messages will not come while the application is closed: {why}");
    }
    let mut side = side();
    if side.listening {
        return;
    }
    let thread = std::thread::Builder::new().name("frus-push".into());
    side.listening = thread
        .spawn(move || {
            // Held while the process lives: another one with no window then stays quiet.
            static WINDOW: OnceLock<File> = OnceLock::new();
            if WINDOW.get().is_none() {
                match place.lock(".window") {
                    Ok(Some(lock)) => drop(WINDOW.set(lock)),
                    Ok(None) => {
                        log::info!("push: another window of this application receives");
                        return;
                    }
                    Err(why) => log::warn!("push: {why}"),
                }
            }
            keep_listening(&place, Role::Window);
        })
        .is_ok();
}

/// Connects, and again each time the connection is lost, while this device has an address.
fn keep_listening(place: &Place, role: Role) {
    let mut wait = Duration::from_secs(1);
    loop {
        let turn = {
            let mut side = side();
            let kept = place.address().is_some() && (role == Role::Window || wanted(place));
            if !kept {
                side.listening = false;
                return;
            }
            side.turn
        };
        match connection(place, role, turn) {
            Ok(true) => wait = Duration::from_secs(1),
            Ok(false) => {}
            Err(why) => log::info!("push: {why}; again in {} s", wait.as_secs()),
        }
        let side = side();
        if side.turn == turn {
            // Not every device at once, when a server comes back.
            let mut random = [0];
            let _ = getrandom::fill(&mut random);
            let some = wait.mul_f32(1.0 + f32::from(random[0]) / 512.0);
            let _ = CHANGED.wait_timeout_while(side, some, |side| side.turn == turn);
            wait = (wait * 2).min(LONGEST_WAIT);
        }
    }
}

/// How `address` is listened at.
fn opening(place: &Place, address: &Address) -> Result<WebSocketOptions, String> {
    let mut options = WebSocketOptions::new(address.stream()).connect_timeout(CONNECT);
    for (name, value) in place.access().headers(&address.server)? {
        options = options.header(name, value);
    }
    Ok(options)
}

/// Whether the server wants to know who asks, or does not want them.
fn refused(why: &WebSocketError) -> bool {
    matches!(why, WebSocketError::Refused(401 | 403))
}

/// One connection, until it ends: whether the server answered.
fn connection(place: &Place, role: Role, turn: u64) -> Result<bool, String> {
    let address = place.address().ok_or("no address")?;
    let options = opening(place, &address)?.ping_interval(PING);
    let Some(socket) = while_turn(turn, options.connect()) else {
        return Ok(false);
    };
    let socket = match socket {
        Err(why) if refused(&why) => {
            let mut side = side();
            if side.turn == turn && !std::mem::replace(&mut side.refused, true) {
                log::warn!("push: {} refuses this device its messages", address.server);
            }
            return Err(why.to_string());
        }
        socket => socket.map_err(|why| why.to_string())?,
    };
    {
        let mut side = side();
        if side.turn != turn {
            return Ok(false);
        }
        side.refused = false;
    }
    let mut answered = false;
    // Dropped at the end of the turn, the socket says goodbye and waits for the server's by itself.
    while let Some(next) = while_turn(turn, socket.next()).flatten() {
        let next = match next {
            Ok(WebSocketMessage::Text(text)) => text,
            Ok(_) => continue,
            // A connection that worked and was cut is made again at once.
            Err(why) if answered => {
                log::debug!("push: {why}");
                break;
            }
            Err(why) => return Err(why.to_string()),
        };
        answered = true;
        if role == Role::Closed && !wanted(place) {
            break;
        }
        // The window reads everything while it is there, and says up to where.
        if role == Role::Closed && matches!(place.lock(".window"), Ok(None)) {
            continue;
        }
        if side().turn != turn {
            break;
        }
        if let Some(message) = taken(place, &address.topic, &next) {
            deliver(place, role, message);
        }
    }
    Ok(answered)
}

/// The message in a line of the server's, when it is one, new and for this device. It is noted
/// before it is given: one that ends the application is not given to it for ever.
fn taken(place: &Place, topic: &str, line: &str) -> Option<Message> {
    let line: Line = serde_json::from_str(line).ok()?;
    if line.event != "message" {
        return None;
    }
    let mut address = place.address().filter(|address| address.topic == topic)?;
    if !address.take(&line.id, line.time) {
        return None;
    }
    if let Err(why) = place.keep(&address) {
        log::warn!("push: {why}");
    }
    let Some(text) = line.body().and_then(|body| address.keys()?.open(&body)) else {
        log::warn!("push: a message that was not written for this device is left out");
        return None;
    };
    Some(read(&text, &line.id))
}

// --- Where a message goes ---

#[derive(Debug, PartialEq, Eq)]
enum Way {
    Application,
    Shown,
    Headless,
}

fn way(message: &Message, now: Option<Lifecycle>) -> Way {
    match (now, &message.notification) {
        (Some(Lifecycle::Resumed), _) => Way::Application,
        (_, Some(_)) => Way::Shown,
        (_, None) => Way::Headless,
    }
}

fn deliver(place: &Place, role: Role, message: Message) {
    let now = match role {
        Role::Window => frus::app_lifecycle(),
        Role::Closed => None,
    };
    match way(&message, now) {
        Way::Application => arrived(message),
        Way::Shown => {
            let place = place.clone();
            let thread = std::thread::Builder::new().name("frus-push-shown".into());
            let shown = thread.spawn(move || show(&place, role, message));
            if let Err(why) = shown {
                log::warn!("push: {why}");
            }
        }
        Way::Headless => {
            let input = serde_json::to_string(&message).unwrap_or_default();
            match frus::run_headless(HEADLESS, Some(&input)) {
                Err(frus::JobError::NoSuchEntry(_)) if role == Role::Window => arrived(message),
                Err(why) => log::warn!("push: {why}"),
                Ok(()) => {}
            }
        }
    }
}

/// Shows the notification. Its message is kept in a file until the person clicks it, which may be
/// in another run of the application: Windows brings the window, or starts one, and
/// [`clicked`] is told (milestone 1058).
#[cfg(windows)]
fn show(place: &Place, _role: Role, message: Message) {
    let Some(notification) = described(place, &message) else {
        return;
    };
    let done = keep_shown(place, &message)
        .map_err(|why| why.to_string())
        .and_then(|key| notification.__post(&key).map_err(|why| why.to_string()));
    if let Err(why) = done {
        log::warn!("push: {why}");
    }
}

/// What the system is asked to show, its picture fetched. `None` when another message with this
/// one's key came while it was.
fn described(place: &Place, message: &Message) -> Option<SystemNotification> {
    /// The last message of each key.
    static LAST: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
    let last = || LAST.lock().unwrap_or_else(|lock| lock.into_inner());

    let shown = message.notification.clone().unwrap_or_default();
    let mut notification = SystemNotification::new(shown.title.unwrap_or_default())
        .body(shown.body.unwrap_or_default());
    let turn = message.collapse_key.as_ref().map(|key| {
        let mut last = last();
        let turn = last.get_or_insert_default().entry(key.clone()).or_default();
        *turn += 1;
        *turn
    });
    if let Some(address) = &shown.image {
        match picture(place, address) {
            Ok(file) => notification = notification.image(file),
            Err(why) => log::warn!("push: shown without its picture, {why}"),
        }
    }
    let Some(key) = &message.collapse_key else {
        return Some(notification);
    };
    let now = last().as_ref().and_then(|last| last.get(key).copied());
    (now == turn).then(|| notification.key(notified(key)))
}

/// The key of the notification for the messages with this `collapse_key`: not one of the
/// application's own.
fn notified(collapse_key: &str) -> String {
    format!("push:{collapse_key}")
}

/// Fetches a notification's picture into a file, which the system reads when it likes.
fn picture(place: &Place, address: &str) -> Result<PathBuf, String> {
    /// The person waits for the message, not for its picture.
    const PATIENCE: Duration = Duration::from_secs(10);
    /// Windows shows none above 3 MB.
    const LARGEST: usize = 3 << 20;

    if !address.starts_with("https://") && !address.starts_with("http://") {
        return Err("whose address is not one of the web".into());
    }
    let until = Instant::now() + PATIENCE;
    let options = frus::dio::BaseOptions::new()
        .connect_timeout(PATIENCE)
        .receive_timeout(PATIENCE);
    let bytes = pollster::block_on(async {
        let failed = |why: frus::dio::DioException| why.to_string();
        let mut stream = frus::dio::Dio::with_options(options)
            .get(address)
            .stream()
            .await
            .map_err(failed)?
            .data
            .ok_or("which is empty")?;
        let mut bytes = Vec::new();
        while let Some(part) = stream.next().await {
            bytes.extend_from_slice(&part.map_err(failed)?);
            if bytes.len() > LARGEST {
                return Err("which is larger than 3 MB".to_owned());
            }
            if Instant::now() > until {
                return Err("which takes too long to come".to_owned());
            }
        }
        Ok(bytes)
    })?;
    let kind = kind(&bytes).ok_or("which is no PNG, JPEG, GIF or WebP")?;
    let (folder, name) = fresh(place, "-pictures").map_err(|why| why.to_string())?;
    let file = folder.join(format!("{name}.{kind}"));
    std::fs::write(&file, bytes).map_err(|why| why.to_string())?;
    Ok(file)
}

/// The extension of a picture, from what it holds.
fn kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

/// The messages of the notifications that can still be clicked, one file each.
#[cfg(windows)]
fn keep_shown(place: &Place, message: &Message) -> std::io::Result<String> {
    let (folder, key) = fresh(place, "-shown")?;
    std::fs::write(
        folder.join(&key),
        serde_json::to_vec(message).map_err(std::io::Error::other)?,
    )?;
    Ok(key)
}

/// A folder with room for one more file, and a name for it. The oldest files make the room.
fn fresh(place: &Place, folder: &str) -> std::io::Result<(PathBuf, String)> {
    /// As many as Windows keeps of one application.
    const MOST: usize = 20;

    let folder = place.file(folder);
    std::fs::create_dir_all(&folder)?;
    let mut names: Vec<_> = std::fs::read_dir(&folder)?
        .flatten()
        .map(|file| file.file_name())
        .collect();
    names.sort();
    for name in names.iter().rev().skip(MOST - 1) {
        let _ = std::fs::remove_file(folder.join(name));
    }
    // The time first, and as long each time: the names sort from the oldest.
    let mut chance = [0_u8; 4];
    getrandom::fill(&mut chance).map_err(std::io::Error::other)?;
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let name = format!(
        "{:016x}{:08x}",
        since.as_micros(),
        u32::from_ne_bytes(chance)
    );
    Ok((folder, name))
}

/// The message kept as `key`, once.
#[cfg(windows)]
fn take_shown(place: &Place, key: &str) -> Option<Message> {
    // It comes from Windows, but names a file.
    if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let file = place.file("-shown").join(key);
    let text = std::fs::read(&file).ok()?;
    let _ = std::fs::remove_file(file);
    serde_json::from_slice(&text).ok()
}

/// The person clicked the notification of the message kept as `key`.
#[cfg(windows)]
fn clicked(key: &str) {
    if let Some(message) = Place::here().ok().and_then(|place| take_shown(&place, key)) {
        opened(message);
    }
}

fn opened(message: Message) {
    let mut side = side();
    match &side.opened {
        Some(opened) if opened.is_open() => opened.emit(&message),
        _ => later(&mut side.waiting_opened, message),
    }
}

/// Shows the notification, and waits for what the person does with it.
#[cfg(not(windows))]
fn show(place: &Place, role: Role, message: Message) {
    let Some(notification) = described(place, &message) else {
        return;
    };
    match notification.show() {
        Ok(frus::NotificationResponse::Clicked) if role == Role::Window => opened(message),
        Ok(frus::NotificationResponse::Clicked) => {
            let kept = serde_json::to_vec(&message)
                .map_err(std::io::Error::other)
                .and_then(|text| whole(&place.file("-opened.json"), &text));
            let opened = kept
                .and_then(|()| std::env::current_exe())
                .and_then(|program| std::process::Command::new(program).spawn());
            if let Err(why) = opened {
                log::warn!("push: the application could not be opened: {why}");
            }
        }
        Ok(_) => {}
        Err(why) => log::warn!("push: {why}"),
    }
}

fn arrived(message: Message) {
    let mut side = side();
    match &side.messages {
        Some(messages) if messages.is_open() => messages.emit(&message),
        _ => later(&mut side.waiting, message),
    }
}

fn later(waiting: &mut Vec<Message>, message: Message) {
    if waiting.len() == WAITING {
        waiting.remove(0);
    }
    waiting.push(message);
}

// --- While the application is closed ---

/// Whether [`receive_when_closed`] is on.
fn wanted(place: &Place) -> bool {
    place.file(".closed").exists()
}

/// The window is another process, and a quiet server wakes nobody: what the window changed — the
/// address, what the server asks for, or that nothing is wanted any more — is looked at now and then.
fn watch(place: &Place) {
    let now = || {
        (
            wanted(place),
            place
                .address()
                .map(|address| (address.server, address.topic)),
            place.access().number(),
        )
    };
    let mut before = now();
    while before.0 && before.1.is_some() {
        std::thread::sleep(WATCH);
        let after = now();
        if after != before {
            turn(&mut side());
            before = after;
        }
    }
}

pub(crate) fn listen(message: Option<&str>) -> frus::anyhow::Result<()> {
    let place = Place::here()?;
    // WNS started this process for one message.
    #[cfg(windows)]
    if let Some(message) = message {
        return if message == wns::SERVES {
            serve(&place)
        } else {
            while_closed(&place, message.as_bytes())
        };
    }
    #[cfg(not(windows))]
    let _ = message;
    // One is enough.
    let Some(_alone) = place.lock(".listener")? else {
        return Ok(());
    };
    let watched = place.clone();
    std::thread::Builder::new()
        .name("frus-push-watch".into())
        .spawn(move || watch(&watched))?;
    LISTENER.store(true, Ordering::Relaxed);
    keep_listening(&place, Role::Closed);
    Ok(())
}

/// What WNS brought to a process with no window.
#[cfg(windows)]
fn while_closed(place: &Place, payload: &[u8]) -> frus::anyhow::Result<()> {
    let Some(message) = Channel::open(place, payload) else {
        return Ok(());
    };
    match way(&message, None) {
        Way::Shown => show(place, Role::Closed, message),
        _ => frus::run_headless(HEADLESS, Some(&serde_json::to_string(&message)?))?,
    }
    Ok(())
}

/// The process Windows started for an application in a package (milestone 1057): it is given the
/// message, and those that come before it ends.
#[cfg(windows)]
fn serve(place: &Place) -> frus::anyhow::Result<()> {
    let (sender, messages) = std::sync::mpsc::channel::<Vec<u8>>();
    let next = sender.clone();
    let first = wns::started_for(move |payload| drop(next.send(payload.to_vec())));
    sender.send(first.map_err(frus::anyhow::Error::msg)?)?;
    while let Ok(payload) = messages.recv_timeout(QUIET) {
        if let Err(why) = while_closed(place, &payload) {
            log::warn!("push: {why}");
        }
    }
    Ok(())
}

/// This process is the listener.
static LISTENER: AtomicBool = AtomicBool::new(false);

/// Starts the listener, when it is wanted, has an address to listen at and does not run: before
/// the first token there is none, and it may have been ended since the person signed in.
fn listener(place: &Place) -> std::io::Result<()> {
    if !wanted(place) || place.address().is_none() || place.lock(".listener")?.is_none() {
        return Ok(());
    }
    let mut listener = std::process::Command::new(std::env::current_exe()?);
    listener.args(["--frus-job", LISTEN]);
    listener.stdin(std::process::Stdio::null());
    listener.stdout(std::process::Stdio::null());
    listener.stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console, and not ended with the one the application was started from.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        listener.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        listener.process_group(0);
    }
    let started = listener.spawn()?;
    // Unix keeps a process that ended until the one that started it has asked.
    #[cfg(unix)]
    std::thread::Builder::new()
        .name("frus-push-listener".into())
        .spawn(move || {
            let mut started = started;
            started.wait()
        })?;
    #[cfg(windows)]
    drop(started);
    Ok(())
}

pub(crate) fn receive_when_closed(on: bool) -> Result<(), PluginError> {
    let place = Place::here()?;
    let program = std::env::current_exe().map_err(failed)?;
    let mark = place.file(".closed");
    if !on {
        // The listener looks at the mark every few seconds ([`watch`]).
        if mark.exists() {
            std::fs::remove_file(&mark).map_err(failed)?;
        }
        return at_sign_in(&program, false).map_err(failed);
    }
    std::fs::write(&mark, []).map_err(failed)?;
    at_sign_in(&program, true).map_err(failed)?;
    listener(&place).map_err(failed)
}

/// Starts the listener when the person signs in, or no longer.
#[cfg(windows)]
fn at_sign_in(program: &Path, on: bool) -> std::io::Result<()> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
    };

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() };
    let path = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = program.file_stem().unwrap_or_default().to_string_lossy();
    let name = wide(&format!("{name} (push)"));
    // SAFETY: live wide strings that end with a NUL, and the size of the last in bytes.
    let status = unsafe {
        if on {
            let line = wide(&format!("\"{}\" --frus-job {LISTEN}", program.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                line.as_ptr().cast(),
                (line.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr())
        }
    };
    match status {
        ERROR_SUCCESS => Ok(()),
        ERROR_FILE_NOT_FOUND if !on => Ok(()),
        status => Err(std::io::Error::from_raw_os_error(status as i32)),
    }
}

/// Starts the listener when the person signs in, or no longer: a desktop file of theirs.
#[cfg(target_os = "linux")]
fn at_sign_in(program: &Path, on: bool) -> std::io::Result<()> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))
        .ok_or_else(|| std::io::Error::other("no folder for the person's settings"))?;
    let folder = config.join("autostart");
    let name = program.file_stem().unwrap_or_default().to_string_lossy();
    let file = folder.join(format!("{name}-push.desktop"));
    if !on {
        return match std::fs::remove_file(file) {
            Err(why) if why.kind() != std::io::ErrorKind::NotFound => Err(why),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(&folder)?;
    let line = in_quotes(&program.to_string_lossy());
    std::fs::write(
        file,
        format!(
            "[Desktop Entry]\nType=Application\nName={name} (push)\nNoDisplay=true\n\
             Exec={line} --frus-job {LISTEN}\n"
        ),
    )
}

/// A path as a desktop file's `Exec` takes it: quoted, twice escaped, and `%` doubled.
#[cfg(target_os = "linux")]
fn in_quotes(path: &str) -> String {
    let mut out = String::from("\"");
    for letter in path.chars() {
        match letter {
            '\\' => out.push_str(r"\\\\"),
            '"' | '`' | '$' => out.extend([r"\\", letter.encode_utf8(&mut [0; 4])]),
            '%' => out.push_str("%%"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

// --- What the application asks ---

pub(crate) fn set_server(url: &str) -> Result<(), PluginError> {
    let server = url.trim_end_matches('/');
    let host = server
        .strip_prefix("https://")
        .or_else(|| server.strip_prefix("http://"));
    if host.is_none_or(|host| host.is_empty() || host.contains(['?', '#', ' ', '@'])) {
        // A name and a password would be told with it.
        let url = url.rsplit_once('@').map_or(url, |(_, host)| host);
        return Err(failed(format!("not the address of a server: {url}")));
    }
    side().server = Some(server.to_owned());
    // The address it has was made for this one: receive from now on.
    let known = Place::here()?.address();
    if known.is_some_and(|known| known.server == server) {
        start();
    }
    Ok(())
}

/// Asked from a thread: the secure store may wait for the person.
pub(crate) async fn set_server_access(access: Option<ServerAccess>) -> Result<(), PluginError> {
    let (sender, done) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("frus-push-access".into())
        .spawn(move || sender.send_blocking(give_access(access.as_ref())))
        .map_err(failed)?;
    done.recv().await.map_err(failed)?
}

fn give_access(access: Option<&ServerAccess>) -> Result<(), PluginError> {
    let server = side().server.clone().ok_or_else(no_server)?;
    let new = Place::here()?.access().set(&server, access);
    if new.map_err(failed)? {
        let mut side = side();
        side.refused = false;
        turn(&mut side);
    }
    Ok(())
}

fn no_server() -> PluginError {
    PluginError::new(
        "not_configured",
        "no server to receive from: call frus_push::set_server first",
    )
}

/// The service that [`use_service`] chose, when there is one.
#[cfg(windows)]
fn chosen(place: &Place) -> Option<String> {
    std::fs::read_to_string(place.file("-service.txt")).ok()
}

/// This device's services, by id and name, the first being the one taken when none is chosen.
fn services() -> Vec<Service> {
    let mut all = Vec::new();
    #[cfg(windows)]
    if side().wns.is_some() {
        match wns::here() {
            Ok(()) => all.push(Service {
                id: WNS.into(),
                name: "Windows".into(),
            }),
            Err(why) => log::info!("push: no WNS: {why}"),
        }
    }
    all.extend(side().server.as_deref().map(|server| Service {
        id: SERVICE.into(),
        name: server.split_once("://").map_or("", |(_, host)| host).into(),
    }));
    all
}

fn use_service(id: Option<&str>) -> Result<(), PluginError> {
    let kept = Place::here()?.file("-service.txt");
    let Some(id) = id else {
        return match std::fs::remove_file(kept) {
            Err(why) if why.kind() != std::io::ErrorKind::NotFound => Err(failed(why)),
            _ => Ok(()),
        };
    };
    if !services().iter().any(|service| service.id == id) {
        return Err(PluginError::new(
            PluginError::UNSUPPORTED,
            format!("this device has no service {id:?}"),
        ));
    }
    whole(&kept, id.as_bytes()).map_err(failed)
}

fn token() -> Result<String, PluginError> {
    let place = Place::here()?;
    #[cfg(windows)]
    {
        let all = services();
        let chosen = chosen(&place).filter(|id| all.iter().any(|service| service.id == *id));
        if chosen
            .or(all.first().map(|service| service.id.clone()))
            .as_deref()
            == Some(WNS)
        {
            return windows_token(&place);
        }
        // Named alone, and not to be had: say why.
        if all.is_empty() && side().wns.is_some() {
            let why = wns::here().err().unwrap_or_default();
            return Err(PluginError::new("service_unavailable", why));
        }
    }
    let token = server_token(&place)?;
    #[cfg(windows)]
    forget_wns(&place)?;
    Ok(token)
}

/// Gives up the address of [`token`]'s other service: one device, one address.
fn forget_server(place: &Place) -> Result<(), PluginError> {
    let address = place.file(".json");
    if address.exists() {
        std::fs::remove_file(address).map_err(failed)?;
        turn(&mut side());
    }
    Ok(())
}

fn server_token(place: &Place) -> Result<String, PluginError> {
    let server = side().server.clone().ok_or_else(no_server)?;
    let not_let_in = || {
        PluginError::new(
            "access_refused",
            format!("{server} refuses this device its messages: see frus_push::set_server_access"),
        )
    };
    if let Some(known) = place.address().filter(|known| known.server == server) {
        start();
        if side().refused {
            return Err(not_let_in());
        }
        return known
            .token()
            .ok_or_else(|| failed("the address is damaged"));
    }
    let new = Address::new(&server).ok_or_else(|| failed("no random numbers"))?;
    // Tried before it is given: an address that leads nowhere would be sent to for nothing.
    let options = opening(place, &new).map_err(failed)?;
    let unreachable = |why: String| PluginError::new("service_unavailable", why);
    let socket = pollster::block_on(options.connect()).map_err(|why| match refused(&why) {
        true => not_let_in(),
        false => unreachable(format!("{server} does not answer: {why}")),
    })?;
    socket.close();
    place.keep(&new).map_err(failed)?;
    turn(&mut side());
    start();
    let token = new.token().ok_or_else(|| failed("no key could be made"))?;
    changed(&token);
    Ok(token)
}

fn changed(token: &String) {
    if let Some(changes) = TOKENS.lock().ok().and_then(|tokens| tokens.clone()) {
        changes.emit(token);
    }
}

// --- Windows' own service ---

/// The address Windows gave, and the Azure application it is for.
#[cfg(windows)]
#[derive(Serialize, Deserialize)]
struct Channel {
    object: String,
    uri: String,
    own: String,
    auth: String,
}

#[cfg(windows)]
impl Channel {
    fn kept(place: &Place) -> Option<Self> {
        let text = std::fs::read(place.file("-wns.json")).ok()?;
        serde_json::from_slice(&text).ok()
    }

    /// Asks Windows for the address, which changes at times, and keeps it. Messages come to this
    /// process from then on.
    fn ask(place: &Place, object: &str, patience: Duration) -> Result<Self, String> {
        let id = wns::guid(object).ok_or("not an identifier of Azure's")?;
        let received = |payload: &[u8]| {
            let Ok(place) = Place::here() else { return };
            if let Some(message) = Self::open(&place, payload) {
                deliver(&place, Role::Window, message);
            }
        };
        let uri = wns::address(id, received, patience)?;
        // The keys stay the same from one address to the next, as a server may be behind.
        let known = Self::kept(place).filter(|known| known.object == object);
        let keys = known.and_then(|known| known.keys()).or_else(Keys::new);
        let keys = keys.ok_or("no random numbers")?;
        let channel = Self {
            object: object.to_owned(),
            uri,
            own: BASE64.encode(keys.own),
            auth: BASE64.encode(keys.auth),
        };
        let text = serde_json::to_vec(&channel).map_err(|why| why.to_string())?;
        whole(&place.file("-wns.json"), &text).map_err(|why| why.to_string())?;
        Ok(channel)
    }

    fn keys(&self) -> Option<Keys> {
        Some(Keys {
            own: BASE64.decode(&self.own).ok()?.try_into().ok()?,
            auth: BASE64.decode(&self.auth).ok()?.try_into().ok()?,
        })
    }

    fn token(&self) -> Result<String, PluginError> {
        self.keys()
            .and_then(|keys| subscription(&self.uri, &keys))
            .ok_or_else(|| failed("the address is damaged"))
    }

    /// The message in what WNS carried: as it is or, in base64, encrypted for this device.
    fn open(place: &Place, payload: &[u8]) -> Option<Message> {
        let Some(sealed) = sealed(payload) else {
            return Some(read(payload, ""));
        };
        let keys = Self::kept(place).and_then(|channel| channel.keys());
        let text = keys.and_then(|keys| keys.open(&sealed));
        if text.is_none() {
            log::warn!("push: a message was not encrypted for this device");
        }
        Some(read(&text?, ""))
    }
}

#[cfg(windows)]
pub(crate) fn set_wns_app(object: &str) -> Result<(), PluginError> {
    let object = object.trim().to_ascii_lowercase();
    if wns::guid(&object).is_none() {
        return Err(failed(format!("not an object id of Azure's: {object}")));
    }
    side().wns = Some(object.clone());
    let place = Place::here()?;
    if Channel::kept(&place).is_some_and(|channel| channel.object == object) {
        renew(place, object, Duration::ZERO);
    }
    Ok(())
}

#[cfg(windows)]
fn windows_token(place: &Place) -> Result<String, PluginError> {
    let object = side().wns.clone().unwrap_or_default();
    let asked = {
        let _alone = asking();
        Channel::ask(place, &object, CONNECT)
    };
    let channel = asked.map_err(|why| PluginError::new("service_unavailable", why))?;
    forget_server(place)?;
    renew(place.clone(), object, DAY);
    channel.token()
}

/// The bytes of an encrypted message, which WNS carries in base64: a text is all it hands a
/// closed application. `None` for a message in clear.
#[cfg(windows)]
fn sealed(payload: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(payload).ok()?;
    let text: String = text
        .trim()
        .trim_end_matches('=')
        .chars()
        .map(|letter| match letter {
            '+' => '-',
            '/' => '_',
            other => other,
        })
        .collect();
    let bytes = BASE64.decode(text).ok()?;
    crate::web_push::looks_sealed(&bytes).then_some(bytes)
}

/// Held while Windows is asked for the address or it is given up: one asked for meanwhile would
/// bring back the one just given up.
#[cfg(windows)]
static ASKING: Mutex<()> = Mutex::new(());

#[cfg(windows)]
fn asking() -> MutexGuard<'static, ()> {
    ASKING.lock().unwrap_or_else(|lock| lock.into_inner())
}

/// An address of WNS' lasts thirty days.
#[cfg(windows)]
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Asks for the address again, `first` later and then each day, while there is one.
#[cfg(windows)]
fn renew(place: Place, object: String, first: Duration) {
    let mut side = side();
    if side.renewing {
        return;
    }
    let thread = std::thread::Builder::new().name("frus-push-wns".into());
    side.renewing = thread
        .spawn(move || {
            let mut wait = first;
            loop {
                std::thread::sleep(wait);
                let _alone = asking();
                let known = Channel::kept(&place).filter(|channel| channel.object == object);
                let Some(known) = known else {
                    self::side().renewing = false;
                    return;
                };
                wait = match Channel::ask(&place, &object, CONNECT) {
                    Ok(channel) => {
                        if channel.uri != known.uri {
                            if let Ok(token) = channel.token() {
                                changed(&token);
                            }
                        }
                        DAY
                    }
                    Err(why) => {
                        log::info!("push: {why}; again in a minute");
                        Duration::from_secs(60)
                    }
                };
            }
        })
        .is_ok();
}

#[cfg(windows)]
fn forget_wns(place: &Place) -> Result<(), PluginError> {
    let _alone = asking();
    let kept = place.file("-wns.json");
    if kept.exists() {
        // A computer that lost the runtime has nothing left to give up.
        if wns::here().is_ok() {
            wns::forget().map_err(failed)?;
        }
        std::fs::remove_file(kept).map_err(failed)?;
    }
    Ok(())
}

static TOKENS: Mutex<Option<Emitter<String>>> = Mutex::new(None);

/// Answers from a thread: these wait for the network and the disk.
fn off<T: Serialize + Send + 'static>(
    answer: Answer<T>,
    work: impl FnOnce() -> Result<T, PluginError> + Send + 'static,
) {
    let thread = std::thread::Builder::new().name("frus-push-asks".into());
    let _ = thread.spawn(move || match work() {
        Ok(value) => answer.ok(&value),
        Err(why) => answer.error(why),
    });
}

struct Desktop;

impl PushApi for Desktop {
    fn set_web_key(&self, _key: String, answer: Answer<()>) {
        // ntfy takes messages under any key.
        answer.ok(&());
    }

    fn services(&self, answer: Answer<Vec<Service>>) {
        off(answer, || Ok(services()));
    }

    fn use_service(&self, id: Option<String>, answer: Answer<()>) {
        off(answer, move || use_service(id.as_deref()));
    }

    fn token(&self, answer: Answer<String>) {
        off(answer, token);
    }

    fn delete_token(&self, answer: Answer<()>) {
        off(answer, || {
            let place = Place::here()?;
            #[cfg(windows)]
            forget_wns(&place)?;
            forget_server(&place)
        });
    }

    fn subscribe(&self, _topic: String, answer: Answer<()>) {
        answer.error(no_topics());
    }

    fn unsubscribe(&self, _topic: String, answer: Answer<()>) {
        answer.error(no_topics());
    }

    fn dismiss(&self, collapse_key: String, answer: Answer<()>) {
        off(answer, move || {
            SystemNotification::dismiss(&notified(&collapse_key)).map_err(failed)
        });
    }

    fn listen_messages(&self, events: Emitter<Message>) {
        {
            let mut side = side();
            for message in side.waiting.drain(..) {
                events.emit(&message);
            }
            side.messages = Some(events);
        }
        start();
    }

    fn listen_opened(&self, events: Emitter<Message>) {
        // The one whose notification was clicked with the application closed. Windows says it
        // itself, below.
        #[cfg(windows)]
        let kept: Option<Message> = None;
        #[cfg(not(windows))]
        let kept = Place::here().ok().and_then(|place| {
            let file = place.file("-opened.json");
            let text = std::fs::read(&file).ok()?;
            let _ = std::fs::remove_file(file);
            serde_json::from_slice::<Message>(&text).ok()
        });
        let mut side = side();
        for message in kept.into_iter().chain(side.waiting_opened.drain(..)) {
            events.emit(&message);
        }
        side.opened = Some(events);
        drop(side);
        #[cfg(windows)]
        frus::__notification_clicks(clicked);
    }

    fn listen_token_changes(&self, events: Emitter<String>) {
        if let Ok(mut tokens) = TOKENS.lock() {
            *tokens = Some(events);
        }
    }
}

fn no_topics() -> PluginError {
    PluginError::new(PluginError::UNSUPPORTED, "only Firebase has topics")
}

/// What `PLUGIN` is given.
pub(crate) fn handler() -> Box<dyn Handler> {
    Box::new(Desktop.into_handler())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> Place {
        let folder = std::env::temp_dir().join(format!("frus-push-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Place(folder)
    }

    #[test]
    fn a_new_turn_waits_for_nobody() {
        let now = side().turn;
        let started = Instant::now();
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            turn(&mut side());
        });
        // A server that never answers.
        assert_eq!(while_turn(now, std::future::pending::<()>()), None);
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(while_turn(now, async { 1 }), None, "that turn is over");
    }

    #[test]
    fn an_access_is_for_a_server() {
        let access = Some(ServerAccess::Token("tk_a".into()));
        let why = pollster::block_on(set_server_access(access)).unwrap_err();
        assert_eq!(why.code, "not_configured");
    }

    #[test]
    fn an_address_is_a_subscription_kept_from_one_start_to_the_next() {
        let place = place("address");
        assert!(place.address().is_none());
        let made = Address::new("https://push.example.com/ntfy").unwrap();
        place.keep(&made).unwrap();
        let kept = place.address().unwrap();
        assert_eq!(kept.token(), made.token());
        let token: Value = serde_json::from_str(&kept.token().unwrap()).unwrap();
        let endpoint = token["endpoint"].as_str().unwrap();
        let topic = endpoint.strip_prefix("https://push.example.com/ntfy/up");
        assert_eq!(topic.unwrap().len(), 12 + "?up=1".len(), "{endpoint}");
        let key = BASE64.decode(token["keys"]["p256dh"].as_str().unwrap());
        assert_eq!(key.unwrap().len(), 65);
        let stream = kept.stream();
        assert!(
            stream.starts_with("wss://push.example.com/ntfy/up"),
            "{stream}"
        );
        let near = Address::new("http://192.168.1.2:80").unwrap().stream();
        assert!(near.starts_with("ws://192.168.1.2:80/up"), "{near}");
        std::fs::remove_dir_all(place.0).unwrap();
    }

    /// The server sends again those of the second it is asked from.
    #[test]
    fn a_message_is_taken_once() {
        let mut address = Address::new("https://push.example.com").unwrap();
        let at = address.since;
        assert!(address.take("a", at));
        assert!(address.take("b", at));
        assert!(!address.take("a", at));
        assert!(address.take("c", at + 5));
        assert!(!address.take("b", at));
        assert!(!address.take("c", at + 5));
        assert!(address.take("d", at + 5));
    }

    #[test]
    fn what_is_not_for_this_device_is_left_out() {
        let place = place("others");
        let address = Address::new("https://push.example.com").unwrap();
        place.keep(&address).unwrap();
        let line = |event: &str| {
            format!(
                r#"{{"id":"x","time":{},"event":"{event}","message":"hi"}}"#,
                address.since
            )
        };
        assert!(taken(&place, &address.topic, &line("open")).is_none());
        assert!(place.address().unwrap().seen.is_empty());
        assert!(taken(&place, "another", &line("message")).is_none());
        // In the clear: anyone who knows the address could have written it.
        assert!(taken(&place, &address.topic, &line("message")).is_none());
        assert_eq!(place.address().unwrap().seen, ["x"]);
        assert!(taken(&place, &address.topic, "not a line").is_none());
        std::fs::remove_dir_all(place.0).unwrap();
    }

    #[test]
    fn a_message_is_what_the_server_wrote() {
        let sent = br#"{"notification":{"title":"Ana","body":null},"sent_at":12,
            "data":{"conversation":42,"text":"hi"},"collapse_key":"c"}"#;
        let message = read(sent, "m1");
        assert_eq!(message.id.as_deref(), Some("m1"));
        assert_eq!(message.sent_at, Some(12));
        assert_eq!(message.collapse_key.as_deref(), Some("c"));
        assert_eq!(message.data["conversation"], "42");
        let shown = message.notification.unwrap();
        assert_eq!((shown.title.as_deref(), shown.body), (Some("Ana"), None));
        assert_eq!(read(b"plain", "m2").data["text"], "plain");
        assert_eq!(read(b"[1]", "m3").data["text"], "[1]");
        assert!(read(b"", "m4").data.is_empty());
    }

    /// A real message in the clear, and one encrypted for the device, as WNS carries them.
    #[cfg(windows)]
    #[test]
    fn a_message_of_windows_is_read_in_clear_or_encrypted() {
        let place = place("wns");
        // The device and the message of RFC 8291, appendix A.
        let channel = Channel {
            object: String::new(),
            uri: "https://wns2.notify.windows.com/?token=a".into(),
            own: "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94".into(),
            auth: "BTBZMqHH6r4Tts7J_aSIgg".into(),
        };
        std::fs::write(
            place.file("-wns.json"),
            serde_json::to_vec(&channel).unwrap(),
        )
        .unwrap();
        let token: Value = serde_json::from_str(&channel.token().unwrap()).unwrap();
        assert_eq!(token["endpoint"], channel.uri);
        assert_eq!(
            token["keys"]["p256dh"],
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"
        );

        let clear = Channel::open(&place, br#"{"data":{"a":"b"}}"#).unwrap();
        assert_eq!((clear.id, clear.data["a"].as_str()), (None, "b"));
        assert_eq!(
            Channel::open(&place, b"hello").unwrap().data["text"],
            "hello"
        );

        let sealed = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";
        // As a server's library writes base64, too.
        let usual = sealed.replace('-', "+").replace('_', "/") + "==";
        for sealed in [sealed, &usual] {
            let message = Channel::open(&place, sealed.as_bytes()).unwrap();
            assert_eq!(
                message.data["text"],
                "When I grow up, I want to be a watermelon"
            );
        }
        let changed = sealed.replace("a-fN", "a-fM");
        assert_eq!(Channel::open(&place, changed.as_bytes()), None);
    }

    /// What a click finds is the message, once, and the oldest are dropped.
    #[cfg(windows)]
    #[test]
    fn a_shown_message_is_kept_until_its_click() {
        let place = place("shown");
        let message = |n: usize| read(format!("m{n}").as_bytes(), "");
        let keys: Vec<String> = (0..23)
            .map(|n| keep_shown(&place, &message(n)).unwrap())
            .collect();
        assert_eq!(take_shown(&place, &keys[2]), None);
        assert_eq!(take_shown(&place, &keys[3]), Some(message(3)));
        assert_eq!(take_shown(&place, &keys[3]), None);
        assert_eq!(take_shown(&place, &keys[22]), Some(message(22)));
        assert_eq!(take_shown(&place, "../window.json"), None);
    }

    /// Answers one request with `body`, and gives the address to ask.
    fn served(body: Vec<u8>) -> String {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/picture", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            let _ = client.read(&mut [0; 4096]);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            // The end is refused when the picture is too large.
            let _ = client.write_all(head.as_bytes());
            let _ = client.write_all(&body);
        });
        address
    }

    #[test]
    fn a_picture_is_fetched_when_it_is_one() {
        let place = place("picture");
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let file = picture(&place, &served(png.clone())).unwrap();
        assert_eq!(file.extension().unwrap(), "png");
        assert_eq!(std::fs::read(&file).unwrap(), png);

        let refused = |body: Vec<u8>| picture(&place, &served(body)).unwrap_err();
        assert!(refused(b"<html>".to_vec()).contains("no PNG"));
        let mut large = png;
        large.resize((3 << 20) + 1, 0);
        assert!(refused(large).contains("larger"));
        assert!(picture(&place, "file:///C:/secret.png").is_err());
        assert_eq!(kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(kind(b""), None);
    }

    #[test]
    fn the_last_message_of_a_key_is_the_one_shown() {
        let place = place("last");
        let first = br#"{"notification":{"title":"1","image":"ADDRESS"},"collapse_key":"last"}"#;
        // Its picture comes only once the second message did.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", server.local_addr().unwrap());
        let first = String::from_utf8_lossy(first).replace("ADDRESS", &address);
        let slow = {
            let place = place.clone();
            std::thread::spawn(move || described(&place, &read(first.as_bytes(), "")))
        };
        let asked = server.accept().unwrap();
        let second = br#"{"notification":{"title":"2"},"collapse_key":"last"}"#;
        let second = described(&place, &read(second, ""));
        assert_eq!(second, Some(SystemNotification::new("2").key("push:last")));
        drop(asked);
        assert_eq!(slow.join().unwrap(), None);
    }

    #[test]
    fn a_message_goes_where_the_person_is() {
        let shown = read(br#"{"notification":{"title":"T"}}"#, "a");
        let data = read(br#"{"data":{"a":"b"}}"#, "b");
        let front = Some(Lifecycle::Resumed);
        assert_eq!(way(&shown, front), Way::Application);
        assert_eq!(way(&data, front), Way::Application);
        for behind in [Some(Lifecycle::Inactive), Some(Lifecycle::Paused), None] {
            assert_eq!(way(&shown, behind), Way::Shown);
            assert_eq!(way(&data, behind), Way::Headless);
        }
    }

    #[test]
    fn a_server_is_an_address_of_the_web() {
        for wrong in [
            "",
            "push.example.com",
            "ftp://a",
            "https://",
            "https://a b",
            "https://a?b",
            "https://ana:secret@a",
        ] {
            let why = set_server(wrong).unwrap_err();
            assert_eq!(why.code, "failed", "{wrong}");
            assert!(!why.to_string().contains("secret"), "{why}");
        }
    }

    #[test]
    fn a_lock_is_held_by_one() {
        let place = place("lock");
        let held = place.lock(".window").unwrap();
        assert!(held.is_some());
        assert!(place.lock(".window").unwrap().is_none());
        assert!(place.lock(".listener").unwrap().is_some());
        drop(held);
        assert!(place.lock(".window").unwrap().is_some());
        std::fs::remove_dir_all(place.0).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_s_path_is_quoted() {
        assert_eq!(in_quotes("/opt/My App/a"), "\"/opt/My App/a\"");
        assert_eq!(in_quotes("/a$b%c"), r#""/a\\$b%%c""#);
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **NFC tags** (milestone 934): reading the tags held to the device, and writing NDEF messages
//! to them.
//!
//! ```no_run
//! use frus_shell::nfc::{self, NdefMessage, NdefRecord};
//!
//! # async fn f() -> Result<(), nfc::NfcError> {
//! // Read the tags held to the device, for as long as the scan lives.
//! let mut scan = nfc::scan();
//! let tag = scan.next().await?;
//! if let Some(message) = &tag.message {
//!     for record in &message.records {
//!         if let Some(url) = record.as_uri() {
//!             println!("{url}");
//!         }
//!     }
//! }
//!
//! // Write to the next tag held to the device.
//! let message = NdefMessage::new(vec![NdefRecord::uri("https://frus.dev")]);
//! nfc::write(&message).await?;
//! # Ok(()) }
//! ```
//!
//! **NDEF** is the format nearly every tag sold to hold a link, a text or a contact card uses:
//! a message of records, each a type and a payload. [`NdefMessage`] reads and writes it, with
//! helpers for the usual records ([`NdefRecord::text`], [`NdefRecord::uri`],
//! [`NdefRecord::mime`], [`NdefRecord::external`]). A tag without NDEF (a bank card, a transit
//! card) is still read: its [`id`](Tag::id) and its [`technologies`](Tag::technologies).
//!
//! The device listens for tags only while a [`scan`](fn@scan) or a [`write`](fn@write) waits;
//! dropping them stops it. While it listens, a tag held to the device comes to the application
//! and not to the system (which would otherwise open the link on it).
//!
//! What each platform does:
//!
//! - **Android**: the NFC adapter's reader mode, through the bundled dex, while the application
//!   is in front: reading resumes by itself when the person comes back to it. Needs
//!   `android.permission.NFC`, granted on install: declare `nfc` in the application's
//!   permissions (`[package.metadata.frus.permissions]`). [`availability`] tells a device
//!   without NFC from one where the person switched it off; [`open_settings`] shows the
//!   switch.
//! - **The web**: Web NFC (`NDEFReader`), which Chrome on Android has and nothing else does
//!   yet: NDEF tags only, no other technology, and the browser asks the person first. Start the
//!   scan from a tap there.
//! - **iOS, desktop**: [`NfcError::Unsupported`] for now.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::task::{Poll, Waker};

/// Whether the device can read tags now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Availability {
    /// The device has no NFC, or this platform gives none to frus applications.
    Unsupported,
    /// The device has NFC and the person switched it off: [`open_settings`] shows the switch.
    Disabled,
    /// Tags can be read.
    Enabled,
}

/// Why a scan or a write gave nothing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NfcError {
    /// The device has no NFC, or this platform gives none to frus applications.
    Unsupported,
    /// NFC is switched off.
    Disabled,
    /// The person, or the browser, refused.
    PermissionDenied,
    /// The tag cannot hold an NDEF message.
    NotNdef,
    /// The tag is locked: it can be read, not written.
    ReadOnly,
    /// The message is larger than the tag holds, in bytes.
    TooLarge {
        /// How many bytes the tag holds.
        capacity: usize,
    },
    /// The tag left before the system was done with it, or answered nonsense.
    Lost,
    /// What the platform said, when it is none of the above.
    Failed(String),
}

impl fmt::Display for NfcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NfcError::Unsupported => f.write_str("this device has no NFC frus can use"),
            NfcError::Disabled => f.write_str("NFC is switched off"),
            NfcError::PermissionDenied => f.write_str("NFC was refused"),
            NfcError::NotNdef => f.write_str("the tag cannot hold an NDEF message"),
            NfcError::ReadOnly => f.write_str("the tag is locked"),
            NfcError::TooLarge { capacity } => {
                write!(f, "the message is larger than the tag's {capacity} bytes")
            }
            NfcError::Lost => f.write_str("the tag left too early"),
            NfcError::Failed(why) => write!(f, "NFC failed: {why}"),
        }
    }
}

impl std::error::Error for NfcError {}

/// A tag held to the device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    /// The tag's identifier (its UID): fixed for most tags, random on each read for some cards
    /// and phones. Empty where the platform does not give it.
    pub id: Vec<u8>,
    /// The technologies the tag speaks, by the platform's names (`android.nfc.tech.NfcA`,
    /// `android.nfc.tech.Ndef`...). Empty on the web.
    pub technologies: Vec<String>,
    /// The tag's NDEF message: `None` when it has none (a blank tag, a bank card).
    pub message: Option<NdefMessage>,
    /// What the tag can hold, when it speaks NDEF.
    pub ndef: Option<NdefInfo>,
}

impl Tag {
    /// The identifier as the usual colon-separated hexadecimal: `04:A2:2B:9A`.
    pub fn id_hex(&self) -> String {
        self.id
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    }
}

/// What an NDEF tag can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NdefInfo {
    /// Whether a message can be written to it.
    pub writable: bool,
    /// How many bytes of message it holds.
    pub capacity: usize,
}

/// What an NDEF record's type means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Tnf {
    /// No type and no payload.
    Empty,
    /// A type of the NFC Forum's: `T` (text), `U` (address), `Sp` (smart poster).
    WellKnown,
    /// A media type (`text/vcard`, `application/json`), naming the payload's format.
    Media,
    /// An absolute address, as the type; the payload means what that address says.
    AbsoluteUri,
    /// A type of an organisation's own, `domain:type` (`android.com:pkg`).
    External,
    /// A payload of no known type.
    Unknown,
    /// A later chunk of a chunked record; never left in a parsed message.
    Unchanged,
}

impl Tnf {
    fn code(self) -> u8 {
        match self {
            Tnf::Empty => 0,
            Tnf::WellKnown => 1,
            Tnf::Media => 2,
            Tnf::AbsoluteUri => 3,
            Tnf::External => 4,
            Tnf::Unknown => 5,
            Tnf::Unchanged => 6,
        }
    }

    fn from_code(code: u8) -> Option<Tnf> {
        Some(match code {
            0 => Tnf::Empty,
            1 => Tnf::WellKnown,
            2 => Tnf::Media,
            3 => Tnf::AbsoluteUri,
            4 => Tnf::External,
            5 => Tnf::Unknown,
            6 => Tnf::Unchanged,
            _ => return None,
        })
    }
}

/// One record of an NDEF message: a type, an optional id and a payload.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NdefRecord {
    /// What the type means.
    pub tnf: Tnf,
    /// The type: `T`, `U`, a media type, a `domain:type`...
    pub record_type: Vec<u8>,
    /// The record's id, usually empty.
    pub id: Vec<u8>,
    /// The payload.
    pub payload: Vec<u8>,
}

/// The prefixes a `U` record abbreviates to one byte, by that byte.
const URI_PREFIXES: [&str; 36] = [
    "",
    "http://www.",
    "https://www.",
    "http://",
    "https://",
    "tel:",
    "mailto:",
    "ftp://anonymous:anonymous@",
    "ftp://ftp.",
    "ftps://",
    "sftp://",
    "smb://",
    "nfs://",
    "ftp://",
    "dav://",
    "news:",
    "telnet://",
    "imap:",
    "rtsp://",
    "urn:",
    "pop:",
    "sip:",
    "sips:",
    "tftp:",
    "btspp://",
    "btl2cap://",
    "btgoep://",
    "tcpobex://",
    "irdaobex://",
    "file://",
    "urn:epc:id:",
    "urn:epc:tag:",
    "urn:epc:pat:",
    "urn:epc:raw:",
    "urn:epc:",
    "urn:nfc:",
];

impl NdefRecord {
    /// A record of `tnf`, `record_type` and `payload`, with no id.
    pub fn new(tnf: Tnf, record_type: impl Into<Vec<u8>>, payload: impl Into<Vec<u8>>) -> Self {
        NdefRecord {
            tnf,
            record_type: record_type.into(),
            id: Vec::new(),
            payload: payload.into(),
        }
    }

    /// A text record (`T`), in UTF-8, in the language `lang` (`en`, `fr-CA`).
    pub fn text(text: &str, lang: &str) -> Self {
        let lang = &lang.as_bytes()[..lang.len().min(63)];
        let mut payload = Vec::with_capacity(1 + lang.len() + text.len());
        payload.push(lang.len() as u8);
        payload.extend_from_slice(lang);
        payload.extend_from_slice(text.as_bytes());
        NdefRecord::new(Tnf::WellKnown, b"T".to_vec(), payload)
    }

    /// An address record (`U`): a web address, `tel:`, `mailto:`... The longest known prefix
    /// is written as one byte, as readers expect.
    pub fn uri(uri: &str) -> Self {
        let (code, prefix) = URI_PREFIXES
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, prefix)| uri.starts_with(*prefix))
            .max_by_key(|(_, prefix)| prefix.len())
            .map(|(code, prefix)| (code as u8, prefix.len()))
            .unwrap_or((0, 0));
        let mut payload = Vec::with_capacity(1 + uri.len() - prefix);
        payload.push(code);
        payload.extend_from_slice(&uri.as_bytes()[prefix..]);
        NdefRecord::new(Tnf::WellKnown, b"U".to_vec(), payload)
    }

    /// A record of the media type `mime` (`text/vcard`, `application/json`).
    pub fn mime(mime: &str, data: impl Into<Vec<u8>>) -> Self {
        NdefRecord::new(Tnf::Media, mime.as_bytes().to_vec(), data)
    }

    /// A record of an organisation's own type, `domain:type` (`example.com:ticket`).
    pub fn external(domain_type: &str, data: impl Into<Vec<u8>>) -> Self {
        NdefRecord::new(Tnf::External, domain_type.as_bytes().to_vec(), data)
    }

    /// The record with `id`.
    pub fn with_id(mut self, id: impl Into<Vec<u8>>) -> Self {
        self.id = id.into();
        self
    }

    /// The text of a text record, and its language; `None` for any other record.
    pub fn text_and_lang(&self) -> Option<(String, String)> {
        if self.tnf != Tnf::WellKnown || self.record_type != b"T" {
            return None;
        }
        let (&status, rest) = self.payload.split_first()?;
        let lang_len = (status & 0x3f) as usize;
        if rest.len() < lang_len {
            return None;
        }
        let (lang, text) = rest.split_at(lang_len);
        let lang = String::from_utf8_lossy(lang).into_owned();
        let text = if status & 0x80 != 0 {
            utf16(text)?
        } else {
            String::from_utf8_lossy(text).into_owned()
        };
        Some((text, lang))
    }

    /// The text of a text record; `None` for any other record.
    pub fn as_text(&self) -> Option<String> {
        self.text_and_lang().map(|(text, _)| text)
    }

    /// The address of an address record (`U`), or of an absolute-address record; `None` for
    /// any other record.
    pub fn as_uri(&self) -> Option<String> {
        match self.tnf {
            Tnf::WellKnown if self.record_type == b"U" => {
                let (&code, rest) = self.payload.split_first()?;
                let prefix = URI_PREFIXES.get(code as usize).copied().unwrap_or("");
                Some(format!("{prefix}{}", String::from_utf8_lossy(rest)))
            }
            Tnf::AbsoluteUri => Some(String::from_utf8_lossy(&self.record_type).into_owned()),
            _ => None,
        }
    }

    /// The media type of a media record; `None` for any other record.
    pub fn mime_type(&self) -> Option<String> {
        (self.tnf == Tnf::Media).then(|| String::from_utf8_lossy(&self.record_type).into_owned())
    }
}

/// UTF-16 text, with or without its byte-order mark (big-endian without one).
fn utf16(bytes: &[u8]) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let (little, body) = match bytes {
        [0xff, 0xfe, rest @ ..] => (true, rest),
        [0xfe, 0xff, rest @ ..] => (false, rest),
        _ => (false, bytes),
    };
    let units: Vec<u16> = body
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            if little {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        })
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// An NDEF message: the records on a tag.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct NdefMessage {
    /// The records, in order.
    pub records: Vec<NdefRecord>,
}

/// Why bytes are not an NDEF message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NdefError {
    /// The bytes end in the middle of a record.
    Truncated,
    /// A record's header is not one NDEF allows (a bad type name format, a chunk out of
    /// place, a record after the last).
    Malformed,
    /// A message with no record: NDEF needs at least one, an empty record will do.
    Empty,
}

impl fmt::Display for NdefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NdefError::Truncated => "the NDEF message ends in the middle of a record",
            NdefError::Malformed => "the NDEF message is malformed",
            NdefError::Empty => "an NDEF message needs at least one record",
        })
    }
}

impl std::error::Error for NdefError {}

const MB: u8 = 0x80;
const ME: u8 = 0x40;
const CF: u8 = 0x20;
const SR: u8 = 0x10;
const IL: u8 = 0x08;

impl NdefMessage {
    /// A message of `records`.
    pub fn new(records: Vec<NdefRecord>) -> Self {
        NdefMessage { records }
    }

    /// The message as it is stored on a tag. A message of no record is written as one empty
    /// record, the way NDEF spells "nothing".
    pub fn to_bytes(&self) -> Vec<u8> {
        let empty = [NdefRecord::new(Tnf::Empty, Vec::new(), Vec::new())];
        let records = if self.records.is_empty() {
            &empty[..]
        } else {
            &self.records[..]
        };
        let mut out = Vec::new();
        for (index, record) in records.iter().enumerate() {
            let mut header = record.tnf.code() & 0x07;
            if index == 0 {
                header |= MB;
            }
            if index == records.len() - 1 {
                header |= ME;
            }
            let short = record.payload.len() < 256;
            if short {
                header |= SR;
            }
            if !record.id.is_empty() {
                header |= IL;
            }
            out.push(header);
            out.push(record.record_type.len() as u8);
            if short {
                out.push(record.payload.len() as u8);
            } else {
                out.extend_from_slice(&(record.payload.len() as u32).to_be_bytes());
            }
            if !record.id.is_empty() {
                out.push(record.id.len() as u8);
            }
            out.extend_from_slice(&record.record_type);
            out.extend_from_slice(&record.id);
            out.extend_from_slice(&record.payload);
        }
        out
    }

    /// The message stored in `bytes`. Chunked records come back whole.
    pub fn from_bytes(bytes: &[u8]) -> Result<NdefMessage, NdefError> {
        let mut records: Vec<NdefRecord> = Vec::new();
        let mut at = 0;
        let mut chunking = false;
        let mut ended = false;
        let take = |at: &mut usize, n: usize| -> Result<&[u8], NdefError> {
            let end = at.checked_add(n).ok_or(NdefError::Truncated)?;
            let slice = bytes.get(*at..end).ok_or(NdefError::Truncated)?;
            *at = end;
            Ok(slice)
        };
        while at < bytes.len() {
            if ended {
                return Err(NdefError::Malformed);
            }
            let header = take(&mut at, 1)?[0];
            if records.is_empty() && !chunking && header & MB == 0 {
                return Err(NdefError::Malformed);
            }
            let tnf = Tnf::from_code(header & 0x07).ok_or(NdefError::Malformed)?;
            let type_len = take(&mut at, 1)?[0] as usize;
            let payload_len = if header & SR != 0 {
                take(&mut at, 1)?[0] as usize
            } else {
                let b = take(&mut at, 4)?;
                u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
            };
            let id_len = if header & IL != 0 {
                take(&mut at, 1)?[0] as usize
            } else {
                0
            };
            let record_type = take(&mut at, type_len)?.to_vec();
            let id = take(&mut at, id_len)?.to_vec();
            let payload = take(&mut at, payload_len)?;
            if chunking {
                // A later chunk: no type of its own, its payload added to the record's.
                if tnf != Tnf::Unchanged || type_len != 0 {
                    return Err(NdefError::Malformed);
                }
                records
                    .last_mut()
                    .expect("a chunked record started")
                    .payload
                    .extend_from_slice(payload);
            } else {
                if tnf == Tnf::Unchanged {
                    return Err(NdefError::Malformed);
                }
                records.push(NdefRecord {
                    tnf,
                    record_type,
                    id,
                    payload: payload.to_vec(),
                });
            }
            chunking = header & CF != 0;
            if header & ME != 0 {
                if chunking {
                    return Err(NdefError::Malformed);
                }
                ended = true;
            }
        }
        if chunking || (!records.is_empty() && !ended) {
            return Err(NdefError::Truncated);
        }
        if records.is_empty() {
            return Err(NdefError::Empty);
        }
        Ok(NdefMessage { records })
    }
}

/// What the device is doing about NFC now.
pub fn availability() -> Availability {
    platform::availability()
}

/// Opens the system's NFC switch, where there is one to open (Android). `false` where there is
/// none.
pub fn open_settings() -> bool {
    platform::open_settings()
}

/// Reads every tag held to the device from the first [`NfcScan::next`] until the scan is
/// dropped.
pub fn scan() -> NfcScan {
    NfcScan {
        queue: Arc::new(Queue::default()),
        started: false,
    }
}

/// The tags held to the device, from [`scan`](fn@scan). Dropping it stops listening once no
/// other scan or write waits.
pub struct NfcScan {
    queue: Arc<Queue>,
    started: bool,
}

impl fmt::Debug for NfcScan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NfcScan")
            .field("started", &self.started)
            .finish_non_exhaustive()
    }
}

impl NfcScan {
    /// The next tag held to the device. Starts listening the first time.
    pub async fn next(&mut self) -> Result<Tag, NfcError> {
        if !self.started {
            self.started = true;
            match availability() {
                Availability::Unsupported => self.queue.end(NfcError::Unsupported),
                Availability::Disabled => self.queue.end(NfcError::Disabled),
                Availability::Enabled => {
                    let first = {
                        let mut hub = hub();
                        hub.scans.push(Arc::downgrade(&self.queue));
                        !hub.listening
                    };
                    if first {
                        listen();
                    }
                }
            }
        }
        let queue = self.queue.clone();
        std::future::poll_fn(move |cx| queue.poll(cx.waker())).await
    }
}

impl Drop for NfcScan {
    fn drop(&mut self) {
        if self.started {
            settle();
        }
    }
}

/// Writes `message` to the next tag held to the device, and answers once it is written. A scan
/// running meanwhile reads the tag with the message on it. Dropping the future before a tag
/// comes cancels the write.
pub async fn write(message: &NdefMessage) -> Result<(), NfcError> {
    match availability() {
        Availability::Unsupported => return Err(NfcError::Unsupported),
        Availability::Disabled => return Err(NfcError::Disabled),
        Availability::Enabled => {}
    }
    let slot = Arc::new(WriteSlot::default());
    {
        let mut hub = hub();
        if let Some(earlier) = hub.write.replace(slot.clone()) {
            earlier.answer(Err(NfcError::Failed(
                "another write took the next tag".into(),
            )));
        }
    }
    let _guard = WriteGuard(slot.clone());
    platform::write(message, slot.clone());
    listen();
    std::future::poll_fn(move |cx| slot.poll(cx.waker())).await
}

/// Clears a write the future no longer waits for.
struct WriteGuard(Arc<WriteSlot>);

impl Drop for WriteGuard {
    fn drop(&mut self) {
        let cancelled = {
            let mut hub = hub();
            let ours = hub.write.as_ref().is_some_and(|w| Arc::ptr_eq(w, &self.0));
            if ours {
                hub.write = None;
            }
            ours
        };
        if cancelled {
            platform::cancel_write();
        }
        settle();
    }
}

/// A write's answer once it comes, and who waits for it.
type Answer = (Option<Result<(), NfcError>>, Option<Waker>);

/// Where a write's answer waits.
#[derive(Default)]
pub(crate) struct WriteSlot {
    state: Mutex<Answer>,
}

impl WriteSlot {
    pub(crate) fn answer(&self, result: Result<(), NfcError>) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.0 = Some(result);
        if let Some(waker) = state.1.take() {
            waker.wake();
        }
    }

    fn poll(&self, waker: &Waker) -> Poll<Result<(), NfcError>> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(result) = state.0.take() {
            return Poll::Ready(result);
        }
        state.1 = Some(waker.clone());
        Poll::Pending
    }
}

/// Who waits for tags.
#[derive(Default)]
struct Hub {
    scans: Vec<Weak<Queue>>,
    write: Option<Arc<WriteSlot>>,
    /// Whether the platform listens.
    listening: bool,
}

static HUB: Mutex<Hub> = Mutex::new(Hub {
    scans: Vec::new(),
    write: None,
    listening: false,
});

fn hub() -> MutexGuard<'static, Hub> {
    HUB.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starts listening, if nothing does yet.
fn listen() {
    let start = !std::mem::replace(&mut hub().listening, true);
    if start {
        platform::listen(true);
    }
}

/// Stops listening once nothing waits.
fn settle() {
    let stop = {
        let mut hub = hub();
        hub.scans.retain(|scan| scan.strong_count() > 0);
        let idle = hub.scans.is_empty() && hub.write.is_none() && hub.listening;
        if idle {
            hub.listening = false;
        }
        idle
    };
    if stop {
        platform::listen(false);
    }
}

/// A tag from the platform, for every scan.
#[cfg_attr(not(any(android, web)), allow(dead_code))]
pub(crate) fn deliver(tag: Tag) {
    let scans: Vec<Arc<Queue>> = {
        let mut hub = hub();
        hub.scans.retain(|scan| scan.strong_count() > 0);
        hub.scans.iter().filter_map(Weak::upgrade).collect()
    };
    for scan in scans {
        scan.push(tag.clone());
    }
}

/// The platform stopped listening for good: every scan ends with `error`.
#[cfg_attr(not(web), allow(dead_code))]
pub(crate) fn fail(error: NfcError) {
    let (scans, write) = {
        let mut hub = hub();
        hub.listening = false;
        (std::mem::take(&mut hub.scans), hub.write.take())
    };
    for scan in scans.iter().filter_map(Weak::upgrade) {
        scan.end(error.clone());
    }
    if let Some(write) = write {
        write.answer(Err(error));
    }
}

/// The pending write's answer, from the platform.
#[cfg_attr(not(any(android, web)), allow(dead_code))]
pub(crate) fn written(result: Result<(), NfcError>) {
    let write = hub().write.take();
    if let Some(write) = write {
        write.answer(result);
    }
    settle();
}

/// Where tags wait for one scan.
#[derive(Default)]
pub(crate) struct Queue {
    state: Mutex<QueueState>,
}

#[derive(Default)]
struct QueueState {
    tags: VecDeque<Tag>,
    ended: Option<NfcError>,
    waker: Option<Waker>,
}

/// How many tags wait for a reader before the oldest go.
pub const QUEUED: usize = 16;

impl Queue {
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, tag: Tag) {
        let mut state = self.lock();
        if state.tags.len() == QUEUED {
            state.tags.pop_front();
        }
        state.tags.push_back(tag);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }

    fn end(&self, error: NfcError) {
        let mut state = self.lock();
        state.ended = Some(error);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }

    fn poll(&self, waker: &Waker) -> Poll<Result<Tag, NfcError>> {
        let mut state = self.lock();
        if let Some(tag) = state.tags.pop_front() {
            return Poll::Ready(Ok(tag));
        }
        if let Some(error) = state.ended.clone() {
            return Poll::Ready(Err(error));
        }
        state.waker = Some(waker.clone());
        Poll::Pending
    }
}

/// The platforms without NFC in frus.
#[cfg(not(any(android, web)))]
mod platform {
    use std::sync::Arc;

    use super::{Availability, NdefMessage, WriteSlot};

    pub(super) fn availability() -> Availability {
        Availability::Unsupported
    }

    pub(super) fn open_settings() -> bool {
        false
    }

    pub(super) fn listen(_on: bool) {}

    pub(super) fn write(_message: &NdefMessage, _slot: Arc<WriteSlot>) {}

    pub(super) fn cancel_write() {}
}

#[cfg(android)]
mod platform {
    pub(super) use crate::android_nfc::{availability, cancel_write, listen, open_settings, write};
}

#[cfg(web)]
mod platform {
    pub(super) use crate::nfc_web::{availability, cancel_write, listen, open_settings, write};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_record_round_trips() {
        let record = NdefRecord::text("Bonjour à tous", "fr");
        assert_eq!(record.payload[0], 2, "UTF-8, a two-byte language");
        assert_eq!(
            record.text_and_lang(),
            Some(("Bonjour à tous".into(), "fr".into()))
        );
    }

    #[test]
    fn utf16_text_is_read() {
        // Status: UTF-16, language "en"; "Hi" big-endian with a byte-order mark.
        let payload = [0x82, b'e', b'n', 0xfe, 0xff, 0x00, b'H', 0x00, b'i'];
        let record = NdefRecord::new(Tnf::WellKnown, b"T".to_vec(), payload.to_vec());
        assert_eq!(record.as_text().as_deref(), Some("Hi"));
    }

    #[test]
    fn an_address_takes_its_longest_prefix_as_one_byte() {
        let record = NdefRecord::uri("https://www.frus.dev/docs");
        assert_eq!(record.payload[0], 0x02, "https://www.");
        assert_eq!(&record.payload[1..], b"frus.dev/docs");
        assert_eq!(
            record.as_uri().as_deref(),
            Some("https://www.frus.dev/docs")
        );
        let tel = NdefRecord::uri("tel:+33123456789");
        assert_eq!(tel.payload[0], 0x05);
        let odd = NdefRecord::uri("gemini://example.org");
        assert_eq!(odd.payload[0], 0x00, "no prefix known");
        assert_eq!(odd.as_uri().as_deref(), Some("gemini://example.org"));
    }

    #[test]
    fn a_message_round_trips_through_bytes() {
        let message = NdefMessage::new(vec![
            NdefRecord::uri("https://frus.dev"),
            NdefRecord::text("hello", "en").with_id(b"1".to_vec()),
            NdefRecord::mime("application/json", vec![b'x'; 300]),
            NdefRecord::external("frus.dev:ticket", b"42".to_vec()),
        ]);
        let bytes = message.to_bytes();
        assert_eq!(bytes[0] & (MB | ME | SR), MB | SR, "first, short");
        assert_eq!(NdefMessage::from_bytes(&bytes), Ok(message));
    }

    #[test]
    fn a_known_tag_dump_reads() {
        // A tag written by a phone's NFC tools: one `U` record, https://www. + "nfc.com".
        let bytes = [
            0xd1, 0x01, 0x08, 0x55, 0x02, b'n', b'f', b'c', b'.', b'c', b'o', b'm',
        ];
        let message = NdefMessage::from_bytes(&bytes).unwrap();
        assert_eq!(message.records.len(), 1);
        assert_eq!(
            message.records[0].as_uri().as_deref(),
            Some("https://www.nfc.com")
        );
        assert_eq!(message.to_bytes(), bytes, "and writes back the same bytes");
    }

    #[test]
    fn chunks_are_joined() {
        // MB|CF|SR, media "a/b", "he"; then CF|SR unchanged "ll"; then ME|SR unchanged "o".
        let bytes = [
            0xb2, 3, 2, b'a', b'/', b'b', b'h', b'e', //
            0x36, 0, 2, b'l', b'l', //
            0x56, 0, 1, b'o',
        ];
        let message = NdefMessage::from_bytes(&bytes).unwrap();
        assert_eq!(
            message.records,
            [NdefRecord::mime("a/b", b"hello".to_vec())]
        );
    }

    #[test]
    fn broken_messages_are_refused() {
        assert_eq!(NdefMessage::from_bytes(&[]), Err(NdefError::Empty));
        // Says five bytes of payload, has two.
        assert_eq!(
            NdefMessage::from_bytes(&[0xd1, 0x01, 0x05, b'U', 0, b'a']),
            Err(NdefError::Truncated)
        );
        // No message-begin flag.
        assert_eq!(
            NdefMessage::from_bytes(&[0x51, 0x01, 0x00, b'T']),
            Err(NdefError::Malformed)
        );
        // A record after the last.
        assert_eq!(
            NdefMessage::from_bytes(&[0xd0, 0, 0, 0xd0, 0, 0]),
            Err(NdefError::Malformed)
        );
        // An unchanged record that starts nothing.
        assert_eq!(
            NdefMessage::from_bytes(&[0xd6, 0, 0]),
            Err(NdefError::Malformed)
        );
        // A message without its last record.
        assert_eq!(
            NdefMessage::from_bytes(&[0x91, 0x01, 0x00, b'T']),
            Err(NdefError::Truncated)
        );
    }

    #[test]
    fn nothing_is_written_as_one_empty_record() {
        assert_eq!(NdefMessage::default().to_bytes(), [0xd0, 0, 0]);
        let back = NdefMessage::from_bytes(&[0xd0, 0, 0]).unwrap();
        assert_eq!(back.records[0].tnf, Tnf::Empty);
    }

    #[test]
    fn an_id_reads_as_hex() {
        let tag = Tag {
            id: vec![0x04, 0xa2, 0x2b, 0x9a],
            technologies: Vec::new(),
            message: None,
            ndef: None,
        };
        assert_eq!(tag.id_hex(), "04:A2:2B:9A");
    }

    /// The hub is the process's: the tests that touch it take turns.
    static HUB_TESTS: Mutex<()> = Mutex::new(());

    #[test]
    fn a_scan_hears_tags_and_ends_on_failure() {
        let _turn = HUB_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let queue = Arc::new(Queue::default());
        hub().scans.push(Arc::downgrade(&queue));
        let tag = Tag {
            id: vec![1],
            technologies: vec!["android.nfc.tech.NfcA".into()],
            message: None,
            ndef: None,
        };
        deliver(tag.clone());
        assert_eq!(queue.poll(Waker::noop()), Poll::Ready(Ok(tag)));
        fail(NfcError::Disabled);
        assert_eq!(
            queue.poll(Waker::noop()),
            Poll::Ready(Err(NfcError::Disabled))
        );
    }

    #[test]
    fn a_write_is_answered_once() {
        let _turn = HUB_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let slot = Arc::new(WriteSlot::default());
        hub().write = Some(slot.clone());
        assert_eq!(slot.poll(Waker::noop()), Poll::Pending);
        written(Err(NfcError::ReadOnly));
        assert_eq!(
            slot.poll(Waker::noop()),
            Poll::Ready(Err(NfcError::ReadOnly))
        );
        assert!(hub().write.is_none());
    }

    #[cfg(not(any(android, web)))]
    #[test]
    fn elsewhere_nfc_is_unsupported() {
        let _turn = HUB_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(availability(), Availability::Unsupported);
        let mut scan = scan();
        assert_eq!(
            futures_lite::future::block_on(scan.next()),
            Err(NfcError::Unsupported)
        );
        let message = NdefMessage::new(vec![NdefRecord::text("x", "en")]);
        assert_eq!(
            futures_lite::future::block_on(write(&message)),
            Err(NfcError::Unsupported)
        );
    }
}

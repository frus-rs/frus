// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Codes that arrive by SMS** (features `sms-code`, milestones 1022 and 1024, and
//! `sms-token`, milestone 1023): the message holding a one-time code, handed to the application by the
//! platform, without the application ever reading the person's messages.
//!
//! A field whose autofill hint is [`AutofillHint::OneTimeCode`](frus_widgets::AutofillHint)
//! already asks the platform's autofill service and keyboard for the code. Not every service
//! or keyboard offers one, so this module gives the application the ways that do not depend on
//! them:
//!
//! | Way | What the person sees | What the SMS must hold | Android needs |
//! | --- | --- | --- | --- |
//! | [`consent`] | A prompt: *allow the application to read this message?* | A code, 4 to 10 characters with at least one digit; on the Web, the site and the code as its last line. | Google Play services |
//! | [`retrieve`] | Nothing. | The application's hash, [`app_hash`], at its end. | Google Play services, or Android 10 |
//! | [`token`] | Nothing. | A token made for this one request. | Android 8 |
//! | [`app_token`] | Nothing. | The application's hash, and a chosen start. | Android 10 |
//!
//! `sms-token` is Android's own part, with nothing of Google's in the package; `sms-code` is
//! that and Google Play services' part. [`supports`] says which ways work here and now.
//!
//! **Automatically**, a field with the one-time-code hint starts [`consent`] when it takes the
//! focus, and the code in the message the person shares is put into it, as an autofill
//! service's value would be. Where Google Play services are missing, it waits for a message
//! holding the application's hash instead. The wait starts again when the platform's time is
//! over. [`set_automatic`] turns that off.
//!
//! ```no_run
//! use frus_shell::sms_code;
//!
//! # async fn f() -> Result<(), sms_code::SmsCodeError> {
//! let message = sms_code::consent(None).await?;
//! if let Some(code) = message.code() {
//!     println!("code {code}");
//! }
//! # Ok(()) }
//! ```
//!
//! | Platform | Source |
//! | --- | --- |
//! | Android | Google Play services' SMS User Consent and SMS Retriever APIs (`frus build` puts the libraries into the package of an application built with `sms-code`), and the system's `SmsManager`. |
//! | Web | WebOTP, for [`consent`]: Chromium browsers on Android, over HTTPS. The SMS's last line names the site and the code, `@example.com #123456`. The browser gives the code alone, so [`SmsMessage::text`] is the code. |
//! | Others | [`SmsCodeError::Unsupported`]. |

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

#[cfg(android)]
mod android;

#[cfg(android)]
pub(crate) use android::remember;

#[cfg(web)]
mod web;

#[cfg(web)]
pub(crate) use web::field_focused;

/// An SMS the platform handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SmsMessage {
    /// The whole message; on the Web, the code alone, which is all a browser gives.
    pub text: String,
    /// The code, when the platform found it itself.
    known: Option<String>,
}

impl SmsMessage {
    /// A message of this text.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            known: None,
        }
    }

    /// A message of which the platform gives the code alone.
    #[cfg_attr(not(any(web, test)), allow(dead_code))]
    fn holding(code: String) -> Self {
        Self {
            text: code.clone(),
            known: Some(code),
        }
    }

    /// The one-time code the message holds, if it holds one: the one the platform found,
    /// letters included, or the one [`code_in`] finds.
    pub fn code(&self) -> Option<String> {
        self.known.clone().or_else(|| code_in(&self.text))
    }
}

/// Why no message came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SmsCodeError {
    /// This platform hands over no SMS.
    Unsupported,
    /// The platform's source cannot be used now: Google Play services missing, disabled or
    /// too old, its libraries not in the package, an Android too old, or a device that is no
    /// phone. The text says which.
    Unavailable(String),
    /// The person refused to share the message.
    Declined,
    /// No message came in the time the platform waits (five minutes on Android).
    TimedOut,
    /// A newer request took this one's place: the platform waits for one message at a time.
    Replaced,
    /// The platform failed; the text says why.
    Failed(String),
}

impl fmt::Display for SmsCodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SmsCodeError::Unsupported => f.write_str("this platform hands over no SMS"),
            SmsCodeError::Unavailable(why) => write!(f, "no SMS source available: {why}"),
            SmsCodeError::Declined => f.write_str("the person did not share the message"),
            SmsCodeError::TimedOut => f.write_str("no message came in time"),
            SmsCodeError::Replaced => f.write_str("a newer request took this one's place"),
            SmsCodeError::Failed(why) => write!(f, "waiting for the SMS failed: {why}"),
        }
    }
}

impl std::error::Error for SmsCodeError {}

/// The one-time code in `text`, an SMS: the first run of 4 to 8 digits standing on its own,
/// or two groups of 3 or 4 digits joined by one space or hyphen (`123-456`), given without the
/// joint. Digits that belong to something longer (a phone number, an amount with decimals, a
/// date, a time, a word) are not a code.
///
/// ```
/// use frus_shell::sms_code::code_in;
///
/// assert_eq!(code_in("Your code is 805142").as_deref(), Some("805142"));
/// assert_eq!(code_in("G-123456 is your verification code").as_deref(), Some("123456"));
/// assert_eq!(code_in("Code: 123-456. Call +33612345678 for help").as_deref(), Some("123456"));
/// assert_eq!(code_in("Order 12 shipped on 2026-12-28"), None);
/// ```
pub fn code_in(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let runs = digit_runs(&chars);
    let digits = |run: &Run| chars[run.start..run.end].iter().collect::<String>();
    for (i, run) in runs.iter().enumerate() {
        let len = run.end - run.start;
        // Two groups joined by one space or hyphen, read as one code.
        if let Some(next) = runs.get(i + 1) {
            let joint: String = chars[run.end..next.start].iter().collect();
            let grouped = (3..=4).contains(&len)
                && (3..=4).contains(&(next.end - next.start))
                && (joint == " " || joint == "-");
            if grouped && stands_alone(&chars, run.start, next.end) {
                return Some(digits(run) + &digits(next));
            }
        }
        if (4..=8).contains(&len) && stands_alone(&chars, run.start, run.end) {
            return Some(digits(run));
        }
    }
    None
}

struct Run {
    start: usize,
    end: usize,
}

fn digit_runs(chars: &[char]) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            runs.push(Run { start, end: i });
        } else {
            i += 1;
        }
    }
    runs
}

/// Whether `chars[start..end]` is not part of a longer token: no letter or digit right
/// against it, no `+` (a phone number) or currency sign before it, and no `.`, `,`, `/`, `:`
/// or `-` joining it to more digits (a decimal, a date, a time).
fn stands_alone(chars: &[char], start: usize, end: usize) -> bool {
    let before = start.checked_sub(1).map(|i| chars[i]);
    let after = chars.get(end).copied();
    let digit_at = |at: Option<usize>| {
        at.and_then(|i| chars.get(i))
            .is_some_and(char::is_ascii_digit)
    };
    let joint = |c: Option<char>| c.is_some_and(|c| ".,/:-".contains(c));
    let joined_before = joint(before) && digit_at(start.checked_sub(2));
    let joined_after = joint(after) && digit_at(Some(end + 1));
    let bad_before = before.is_some_and(|c| c.is_alphanumeric() || "+$€£¥#".contains(c));
    let bad_after = after.is_some_and(char::is_alphanumeric);
    !bad_before && !bad_after && !joined_before && !joined_after
}

// ---------------------------------------------------------------------------------------
// Requests and their answers
// ---------------------------------------------------------------------------------------

/// What a source answered.
pub(crate) type Answer = Result<SmsMessage, SmsCodeError>;

/// Where an explicit request's answer waits.
#[derive(Default)]
struct Slot {
    state: Mutex<(Option<Answer>, Option<Waker>)>,
}

impl Slot {
    fn answer(&self, answer: Answer) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.0 = Some(answer);
        if let Some(waker) = state.1.take() {
            waker.wake();
        }
    }

    fn poll(&self, waker: &Waker) -> Poll<Answer> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(answer) = state.0.take() {
            return Poll::Ready(answer);
        }
        state.1 = Some(waker.clone());
        Poll::Pending
    }
}

/// Who waits for a request's answer.
#[cfg_attr(not(any(android, web, test)), allow(dead_code))]
enum Waiter {
    /// An application's `await`.
    Caller(Arc<Slot>),
    /// A focused field with the one-time-code hint: the code goes into it.
    Field(FieldId),
}

/// How the platform knows a field: by the id the autofill structure gives it.
#[cfg(not(web))]
type FieldId = i32;
/// How the platform knows a field: by its widget's id.
#[cfg(web)]
type FieldId = u64;

static WAITING: Mutex<Option<HashMap<u64, Waiter>>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);
static AUTOMATIC: AtomicBool = AtomicBool::new(true);

fn waiting() -> MutexGuard<'static, Option<HashMap<u64, Waiter>>> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes `waiter` in as a new request, and answers its number. Any request still waiting is
/// told it was replaced, and the source it waited on stops: the platform waits for one message
/// at a time.
#[cfg_attr(not(any(android, web, test)), allow(dead_code))]
fn register(waiter: Waiter) -> u64 {
    let request = NEXT.fetch_add(1, Ordering::Relaxed);
    let replaced: Vec<(u64, Waiter)> = {
        let mut map = waiting();
        let map = map.get_or_insert_with(HashMap::new);
        let old = map.drain().collect();
        map.insert(request, waiter);
        old
    };
    for (old, waiter) in replaced {
        platform::cancel(old);
        deliver(waiter, Err(SmsCodeError::Replaced));
    }
    request
}

/// The platform's answer to request `request`. An answer nobody waits for any more is
/// dropped.
#[cfg_attr(not(any(android, web, test)), allow(dead_code))]
pub(crate) fn answered(request: u64, answer: Answer) {
    let waiter = waiting().as_mut().and_then(|map| map.remove(&request));
    match waiter {
        Some(waiter) => deliver(waiter, answer),
        None => log::debug!("sms code: an answer came for a request no longer waiting"),
    }
}

fn deliver(waiter: Waiter, answer: Answer) {
    match waiter {
        Waiter::Caller(slot) => slot.answer(answer),
        Waiter::Field(field) => match answer {
            Ok(message) => match message.code() {
                Some(code) => {
                    log::debug!(
                        "sms code: a code of {} characters for the field",
                        code.len()
                    );
                    fill(field, code);
                }
                None => log::debug!("sms code: the message shared holds no code"),
            },
            // The platform's wait is over and the field still wants its code: a slow SMS is
            // waited for again. A field that no longer does has no waiter left to be told.
            Err(SmsCodeError::TimedOut) => start_for_field(field),
            Err(err) => log::debug!("sms code: no code for the field ({err})"),
        },
    }
}

#[cfg(android)]
fn fill(field: i32, code: String) {
    crate::android_autofill::push_fill(field, code);
}

#[cfg(web)]
use web::fill;

#[cfg(not(any(android, web)))]
fn fill(_field: FieldId, _code: String) {}

/// What a browser's refusal means, by the exception's name and message.
#[cfg_attr(not(any(web, test)), allow(dead_code))]
fn web_error(name: &str, message: String) -> SmsCodeError {
    match name {
        // The person closed the prompt; a wait frus stops itself answers nobody.
        "AbortError" => SmsCodeError::Declined,
        // Chromium has one name for three things, and only the message tells them apart.
        "InvalidStateError" if message.contains("timed out") => SmsCodeError::TimedOut,
        // No SMS source, or a page not allowed to ask: a frame without the permission.
        "InvalidStateError" | "NotAllowedError" | "NotSupportedError" | "SecurityError" => {
            SmsCodeError::Unavailable(message)
        }
        _ => SmsCodeError::Failed(format!("{name}: {message}")),
    }
}

/// Whether a request is waiting.
#[cfg_attr(not(any(android, web, test)), allow(dead_code))]
fn busy() -> bool {
    waiting().as_ref().is_some_and(|map| !map.is_empty())
}

/// Forgets request `request` when its future is dropped; the platform stops waiting for it.
struct Forget(u64);

impl Drop for Forget {
    fn drop(&mut self) {
        let gone = waiting()
            .as_mut()
            .and_then(|map| map.remove(&self.0))
            .is_some();
        if gone {
            platform::cancel(self.0);
        }
    }
}

/// Starts a request with `start`, which hands its number to the platform, and waits for its
/// answer.
#[cfg_attr(not(any(android, web, test)), allow(dead_code))]
async fn wait(start: impl FnOnce(u64) -> Result<(), SmsCodeError>) -> Answer {
    let (waiting, ()) = begin(start)?;
    waiting.answer().await
}

/// Starts a request with `start`, and answers it with what `start` made.
#[cfg_attr(not(any(android, web, test)), allow(dead_code))]
fn begin<T>(
    start: impl FnOnce(u64) -> Result<T, SmsCodeError>,
) -> Result<(Waiting, T), SmsCodeError> {
    let slot = Arc::new(Slot::default());
    let request = register(Waiter::Caller(slot.clone()));
    let waiting = Waiting {
        slot,
        _forget: Forget(request),
    };
    let made = start(request)?;
    Ok((waiting, made))
}

/// A request started and not answered yet; dropped, it is cancelled.
struct Waiting {
    slot: Arc<Slot>,
    /// Cancels nothing once answered: the request is no longer in the map then.
    _forget: Forget,
}

impl Waiting {
    async fn answer(self) -> Answer {
        std::future::poll_fn(|cx| self.slot.poll(cx.waker())).await
    }
}

// ---------------------------------------------------------------------------------------
// The API
// ---------------------------------------------------------------------------------------

/// A way for the platform to hand an SMS over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SmsWay {
    /// [`consent`]: the person agrees to share the message.
    Consent,
    /// [`retrieve`]: the message ends with the application's hash.
    Retrieve,
    /// [`token`]: the message holds a token made for one request.
    Token,
    /// [`app_token`]: the message holds the application's hash, and starts as chosen.
    AppToken,
}

/// Whether `way` works on this device now.
pub fn supports(way: SmsWay) -> bool {
    platform::supports(way)
}

/// Whether any [`SmsWay`] works on this device now.
pub fn is_supported() -> bool {
    [
        SmsWay::Token,
        SmsWay::Consent,
        SmsWay::Retrieve,
        SmsWay::AppToken,
    ]
    .into_iter()
    .any(supports)
}

/// Waits for the next SMS that holds a code, then asks the person whether to share it with
/// the application, and answers it once they do.
///
/// With a `sender`, only that number's messages are offered; with none, those of any number
/// not in the person's contacts. The platform waits up to five minutes; start the wait before
/// asking the server to send the code. No permission is needed.
///
/// On the Web the browser matches the message by the site its last line names,
/// `@example.com #123456`, and `sender` is not used. A page in a frame needs the
/// `otp-credentials` permission from the page around it.
pub async fn consent(sender: Option<&str>) -> Result<SmsMessage, SmsCodeError> {
    platform::consent(sender.map(str::to_owned)).await
}

/// Waits for the next SMS that ends with the application's hash ([`app_hash`]) and answers it,
/// with nothing shown to the person.
///
/// The server sending the code must end the message with the hash, on a line of its own or
/// after a space; at most 140 bytes in all. The platform waits up to five minutes. No
/// permission is needed.
///
/// Google Play services do it where they are; elsewhere, from Android 10, the system does, as
/// for [`app_token`]: the same message works for both.
pub async fn retrieve() -> Result<SmsMessage, SmsCodeError> {
    platform::retrieve().await
}

/// Asks the platform for a token, and for the next SMS that holds it.
///
/// Give [`SmsToken::token`] to the server that sends the code: it puts it anywhere in the
/// message. The token is good for one message, and nobody else can know it, so a message that
/// holds it is the answer to this very request. Nothing is shown to the person, no permission
/// is needed, and the message does not go to the inbox. The wait lasts until the `SmsToken`,
/// or the future of its [`message`](SmsToken::message), is dropped.
///
/// ```no_run
/// use frus_shell::sms_code;
///
/// # async fn ask_server(_token: &str) {}
/// # async fn f() -> Result<(), sms_code::SmsCodeError> {
/// let waiting = sms_code::token()?;
/// ask_server(waiting.token()).await;
/// println!("{:?}", waiting.message().await?.code());
/// # Ok(()) }
/// ```
pub fn token() -> Result<SmsToken, SmsCodeError> {
    platform::token(false, None)
}

/// Asks the platform itself, without Google Play services, for the next SMS that holds the
/// application's hash ([`app_hash`], which is the token answered) and starts with one of
/// `prefixes`; with none given, however it starts.
///
/// The server knows the hash beforehand, so there is nothing to tell it. The wait lasts five
/// minutes. Nothing is shown to the person, no permission is needed, and the message does not
/// go to the inbox. A prefix must not be empty or hold a comma, which separates them for the
/// platform.
pub fn app_token(prefixes: &[&str]) -> Result<SmsToken, SmsCodeError> {
    platform::token(true, joined_prefixes(prefixes)?)
}

/// `prefixes` as the platform takes them.
fn joined_prefixes(prefixes: &[&str]) -> Result<Option<String>, SmsCodeError> {
    if let Some(bad) = prefixes.iter().find(|p| p.is_empty() || p.contains(',')) {
        return Err(SmsCodeError::Failed(format!(
            "a prefix must not be empty or hold a comma: {bad:?}"
        )));
    }
    Ok((!prefixes.is_empty()).then(|| prefixes.join(",")))
}

/// A wait for the SMS that holds a token ([`token`], [`app_token`]). Dropped, it stops.
pub struct SmsToken {
    token: String,
    waiting: Waiting,
}

impl SmsToken {
    /// What the SMS must hold.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// The SMS, once it comes.
    pub async fn message(self) -> Result<SmsMessage, SmsCodeError> {
        self.waiting.answer().await
    }
}

impl fmt::Debug for SmsToken {
    /// Without the token: it is a secret of the application and its server.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmsToken").finish_non_exhaustive()
    }
}

/// The eleven characters an SMS must end with for [`retrieve`] to hand it to this
/// application: made from its package name and signing key, so a debug build and a release
/// build have different ones. `None` where there is none to make.
///
/// `frus sms-hash` prints the same hash from the signing key, for the server's configuration.
pub fn app_hash() -> Option<String> {
    platform::app_hash()
}

/// Whether a field with the one-time-code hint waits for the SMS by itself when it takes the
/// focus (on by default), and is filled with the code: [`consent`] where Google Play services
/// are, and otherwise [`retrieve`].
pub fn set_automatic(on: bool) {
    AUTOMATIC.store(on, Ordering::Relaxed);
}

/// Whether fields wait for the SMS by themselves ([`set_automatic`]).
pub fn automatic() -> bool {
    AUTOMATIC.load(Ordering::Relaxed)
}

/// A field with the one-time-code hint took the focus, known to the autofill structure as
/// `field`.
#[cfg(android)]
pub(crate) fn field_focused(field: i32) {
    start_for_field(field);
}

/// Starts a wait for field `field`, unless the application turned that off, a request already
/// waits, or the platform has no way.
#[cfg(any(android, web))]
fn start_for_field(field: FieldId) {
    if !automatic() || busy() {
        return;
    }
    let consent = supports(SmsWay::Consent);
    if !consent && !supports(SmsWay::Retrieve) {
        return;
    }
    let request = register(Waiter::Field(field));
    let started = if consent {
        platform::start_consent(request)
    } else {
        platform::start_retrieve(request)
    };
    if let Err(err) = started {
        waiting().as_mut().and_then(|map| map.remove(&request));
        log::debug!("sms code: the automatic wait did not start ({err})");
    }
}

#[cfg(not(any(android, web)))]
fn start_for_field(_field: FieldId) {}

/// The form the automatic wait was for has left the screen, or on the Web the field has lost the
/// focus: it stops.
#[cfg(any(android, web))]
pub(crate) fn form_left() {
    let fields: Vec<u64> = waiting()
        .as_ref()
        .map(|map| {
            map.iter()
                .filter(|(_, w)| matches!(w, Waiter::Field(_)))
                .map(|(&r, _)| r)
                .collect()
        })
        .unwrap_or_default();
    for request in fields {
        waiting().as_mut().and_then(|map| map.remove(&request));
        platform::cancel(request);
    }
}

#[cfg(android)]
mod platform {
    use super::{android, begin, wait, Answer, SmsCodeError, SmsToken, SmsWay};

    pub(super) use super::android::{app_hash, cancel, start_retrieve};

    pub(super) fn start_consent(request: u64) -> Result<(), SmsCodeError> {
        android::start_consent(request, None)
    }

    pub(super) fn supports(way: SmsWay) -> bool {
        match way {
            SmsWay::Consent => android::play_available(),
            SmsWay::Retrieve => android::play_available() || android::token_supported(true),
            SmsWay::Token => android::token_supported(false),
            SmsWay::AppToken => android::token_supported(true),
        }
    }

    pub(super) async fn consent(sender: Option<String>) -> Answer {
        wait(|request| android::start_consent(request, sender)).await
    }

    pub(super) async fn retrieve() -> Answer {
        wait(android::start_retrieve).await
    }

    pub(super) fn token(hash: bool, prefixes: Option<String>) -> Result<SmsToken, SmsCodeError> {
        let (waiting, token) = begin(|request| android::start_token(request, hash, prefixes))?;
        Ok(SmsToken { token, waiting })
    }
}

#[cfg(web)]
mod platform {
    use super::{wait, web, Answer, SmsCodeError, SmsToken, SmsWay};

    pub(super) use super::web::{cancel, start as start_consent};

    pub(super) fn supports(way: SmsWay) -> bool {
        way == SmsWay::Consent && web::is_supported()
    }

    pub(super) async fn consent(_sender: Option<String>) -> Answer {
        wait(start_consent).await
    }

    pub(super) fn start_retrieve(_request: u64) -> Result<(), SmsCodeError> {
        Err(SmsCodeError::Unsupported)
    }

    pub(super) async fn retrieve() -> Answer {
        Err(SmsCodeError::Unsupported)
    }

    pub(super) fn token(_hash: bool, _prefixes: Option<String>) -> Result<SmsToken, SmsCodeError> {
        Err(SmsCodeError::Unsupported)
    }

    pub(super) fn app_hash() -> Option<String> {
        None
    }
}

#[cfg(not(any(android, web)))]
mod platform {
    use super::{Answer, SmsCodeError, SmsToken, SmsWay};

    pub(super) fn supports(_way: SmsWay) -> bool {
        false
    }

    pub(super) async fn consent(_sender: Option<String>) -> Answer {
        Err(SmsCodeError::Unsupported)
    }

    pub(super) async fn retrieve() -> Answer {
        Err(SmsCodeError::Unsupported)
    }

    pub(super) fn token(_hash: bool, _prefixes: Option<String>) -> Result<SmsToken, SmsCodeError> {
        Err(SmsCodeError::Unsupported)
    }

    pub(super) fn app_hash() -> Option<String> {
        None
    }

    pub(super) fn cancel(_request: u64) {}
}

#[cfg(test)]
mod tests;

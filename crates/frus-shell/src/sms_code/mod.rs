// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Codes that arrive by SMS** (feature `sms-code`, milestone 1022): the message holding a
//! one-time code, handed to the application by the platform, without the application ever
//! reading the person's messages.
//!
//! A field whose autofill hint is [`AutofillHint::OneTimeCode`](frus_widgets::AutofillHint)
//! already asks the platform's autofill service and keyboard for the code. Not every service
//! or keyboard offers one, so this module gives the application the ways that do not depend on
//! them, and uses the first by itself:
//!
//! | Way | What the person sees | What the SMS must hold |
//! | --- | --- | --- |
//! | [`consent`] | A prompt: *allow the application to read this message?* | A code, 4 to 10 characters with at least one digit. |
//! | [`retrieve`] | Nothing. | The application's hash, [`app_hash`], at its end. |
//!
//! **Automatically**, a field with the one-time-code hint starts [`consent`] when it takes the
//! focus, and the code in the message the person shares is put into it, as an autofill
//! service's value would be. [`set_automatic`] turns that off.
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
//! | Android | Google Play services' SMS User Consent and SMS Retriever APIs. `frus build` puts the libraries into the package of an application built with this feature. |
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

/// An SMS the platform handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmsMessage {
    /// The whole message.
    pub text: String,
}

impl SmsMessage {
    /// The one-time code the message holds, if it holds one ([`code_in`]).
    pub fn code(&self) -> Option<String> {
        code_in(&self.text)
    }
}

/// Why no message came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SmsCodeError {
    /// This platform hands over no SMS.
    Unsupported,
    /// The platform's source cannot be used now: Google Play services missing, disabled or
    /// too old, or its libraries not in the package. The text says which.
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
#[cfg_attr(not(any(android, test)), allow(dead_code))]
enum Waiter {
    /// An application's `await`.
    Caller(Arc<Slot>),
    /// A focused field with the one-time-code hint, by the id the autofill structure gives it:
    /// the code goes into it.
    Field(i32),
}

static WAITING: Mutex<Option<HashMap<u64, Waiter>>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);
static AUTOMATIC: AtomicBool = AtomicBool::new(true);

fn waiting() -> MutexGuard<'static, Option<HashMap<u64, Waiter>>> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes `waiter` in as a new request, and answers its number. Any request still waiting is
/// told it was replaced: the platform waits for one message at a time.
#[cfg_attr(not(any(android, test)), allow(dead_code))]
fn register(waiter: Waiter) -> u64 {
    let request = NEXT.fetch_add(1, Ordering::Relaxed);
    let replaced: Vec<Waiter> = {
        let mut map = waiting();
        let map = map.get_or_insert_with(HashMap::new);
        let old = map.drain().map(|(_, w)| w).collect();
        map.insert(request, waiter);
        old
    };
    for waiter in replaced {
        deliver(waiter, Err(SmsCodeError::Replaced));
    }
    request
}

/// The platform's answer to request `request`. An answer nobody waits for any more is
/// dropped.
#[cfg_attr(not(any(android, test)), allow(dead_code))]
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
            Err(err) => log::debug!("sms code: no code for the field ({err})"),
        },
    }
}

#[cfg(android)]
fn fill(field: i32, code: String) {
    crate::android_autofill::push_fill(field, code);
}

#[cfg(not(android))]
fn fill(_field: i32, _code: String) {}

/// Whether a request is waiting.
#[cfg_attr(not(any(android, test)), allow(dead_code))]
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
#[cfg_attr(not(any(android, test)), allow(dead_code))]
async fn wait(start: impl FnOnce(u64) -> Result<(), SmsCodeError>) -> Answer {
    let slot = Arc::new(Slot::default());
    let request = register(Waiter::Caller(slot.clone()));
    let forget = Forget(request);
    if let Err(err) = start(request) {
        drop(forget);
        return Err(err);
    }
    let answer = std::future::poll_fn(move |cx| slot.poll(cx.waker())).await;
    // Answered: nothing left to cancel.
    std::mem::forget(forget);
    answer
}

// ---------------------------------------------------------------------------------------
// The API
// ---------------------------------------------------------------------------------------

/// Whether this platform can hand over an SMS now: on Android, Google Play services present
/// and its libraries in the package.
pub fn is_supported() -> bool {
    platform::is_supported()
}

/// Waits for the next SMS that holds a code, then asks the person whether to share it with
/// the application, and answers it once they do.
///
/// With a `sender`, only that number's messages are offered; with none, those of any number
/// not in the person's contacts. The platform waits up to five minutes; start the wait before
/// asking the server to send the code. No permission is needed.
pub async fn consent(sender: Option<&str>) -> Result<SmsMessage, SmsCodeError> {
    platform::consent(sender.map(str::to_owned)).await
}

/// Waits for the next SMS that ends with the application's hash ([`app_hash`]) and answers it,
/// with nothing shown to the person.
///
/// The server sending the code must end the message with the hash, on a line of its own or
/// after a space; at most 140 bytes in all. The platform waits up to five minutes. No
/// permission is needed.
pub async fn retrieve() -> Result<SmsMessage, SmsCodeError> {
    platform::retrieve().await
}

/// The eleven characters an SMS must end with for [`retrieve`] to hand it to this
/// application: made from its package name and signing key, so a debug build and a release
/// build have different ones. `None` where there is none to make.
///
/// `frus sms-hash` prints the same hash from the signing key, for the server's configuration.
pub fn app_hash() -> Option<String> {
    platform::app_hash()
}

/// Whether a field with the one-time-code hint starts [`consent`] by itself when it takes the
/// focus (on by default), and is filled with the code the person shares.
pub fn set_automatic(on: bool) {
    AUTOMATIC.store(on, Ordering::Relaxed);
}

/// Whether fields start [`consent`] by themselves ([`set_automatic`]).
pub fn automatic() -> bool {
    AUTOMATIC.load(Ordering::Relaxed)
}

/// A field with the one-time-code hint took the focus, known to the autofill structure as
/// `field`: unless the application turned it off or a request already waits, the consent wait
/// starts for it.
#[cfg(android)]
pub(crate) fn field_focused(field: i32) {
    if !automatic() || busy() || !platform::is_supported() {
        return;
    }
    let request = register(Waiter::Field(field));
    if let Err(err) = android::start_consent(request, None) {
        waiting().as_mut().and_then(|map| map.remove(&request));
        log::debug!("sms code: the automatic wait did not start ({err})");
    }
}

/// The form the automatic wait was for has left the screen: it stops.
#[cfg(android)]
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
use android as platform;

#[cfg(not(android))]
mod platform {
    use super::{SmsCodeError, SmsMessage};

    pub(super) fn is_supported() -> bool {
        false
    }

    pub(super) async fn consent(_sender: Option<String>) -> Result<SmsMessage, SmsCodeError> {
        Err(SmsCodeError::Unsupported)
    }

    pub(super) async fn retrieve() -> Result<SmsMessage, SmsCodeError> {
        Err(SmsCodeError::Unsupported)
    }

    pub(super) fn app_hash() -> Option<String> {
        None
    }

    pub(super) fn cancel(_request: u64) {}
}

#[cfg(test)]
mod tests;

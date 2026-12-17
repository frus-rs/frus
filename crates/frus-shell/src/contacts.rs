// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Picking a contact** (milestone 935): the system's own contact picker, which lets the user
//! hand the application one contact, or a part of one, without the application ever reading
//! the address book.
//!
//! ```no_run
//! use frus_shell::contacts::{self, Field};
//!
//! # async fn f() -> Result<(), contacts::ContactsError> {
//! if let Some(contact) = contacts::pick(&[Field::Name, Field::Phone]).await? {
//!     println!("{:?} {:?}", contact.name, contact.phones);
//! }
//! # Ok(()) }
//! ```
//!
//! | Platform | Picker |
//! | --- | --- |
//! | Android | The contacts application, through `ACTION_PICK`. No permission is needed. |
//! | Web | The Contact Picker API, in Chrome on Android only. Call from a tap. |
//! | Others | [`ContactsError::Unsupported`]. |
//!
//! ## What comes back on Android
//!
//! The picker grants the application the one entry the user chose, nothing more. Ask for
//! [`Field::Phone`] alone (or with [`Field::Name`]) and the user picks a phone number; the same
//! goes for [`Field::Email`]. Ask for several kinds and the user picks a whole contact: its name
//! always comes back, its numbers, addresses and postal addresses only when the application
//! also holds the `READ_CONTACTS` permission.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

/// A part of a contact the application asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    /// The name shown for the contact.
    Name,
    /// Phone numbers.
    Phone,
    /// Email addresses.
    Email,
    /// Postal addresses, each as one formatted text.
    Address,
}

/// A contact the user picked, holding only the fields asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    /// The name shown for the contact.
    pub name: Option<String>,
    /// Its phone numbers, as written in the address book.
    pub phones: Vec<String>,
    /// Its email addresses.
    pub emails: Vec<String>,
    /// Its postal addresses, each formatted as one text.
    pub addresses: Vec<String>,
}

impl Contact {
    /// Whether nothing at all came back.
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.phones.is_empty()
            && self.emails.is_empty()
            && self.addresses.is_empty()
    }

    /// Keeps only `fields`: an application never gets more than it asked for.
    pub(crate) fn only(mut self, fields: &[Field]) -> Contact {
        if !fields.contains(&Field::Name) {
            self.name = None;
        }
        if !fields.contains(&Field::Phone) {
            self.phones.clear();
        }
        if !fields.contains(&Field::Email) {
            self.emails.clear();
        }
        if !fields.contains(&Field::Address) {
            self.addresses.clear();
        }
        self
    }

    /// A contact from tagged values (`n:` name, `p:` phone, `e:` email, `a:` address), the
    /// form the Android picker hands it in. Blank and repeated values are dropped.
    #[cfg_attr(not(any(android, test)), allow(dead_code))]
    pub(crate) fn from_tagged<S: AsRef<str>>(values: &[S]) -> Contact {
        let mut contact = Contact::default();
        for value in values {
            let Some((tag, text)) = value.as_ref().split_once(':') else {
                continue;
            };
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let list = match tag {
                "n" => {
                    if contact.name.is_none() {
                        contact.name = Some(text.to_owned());
                    }
                    continue;
                }
                "p" => &mut contact.phones,
                "e" => &mut contact.emails,
                "a" => &mut contact.addresses,
                _ => continue,
            };
            if !list.iter().any(|known| known == text) {
                list.push(text.to_owned());
            }
        }
        contact
    }
}

/// Why no contact could be picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContactsError {
    /// This platform has no contact picker.
    Unsupported,
    /// A picker is already open.
    Busy,
    /// The platform failed; the text says why.
    Failed(String),
}

impl fmt::Display for ContactsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContactsError::Unsupported => f.write_str("this platform has no contact picker"),
            ContactsError::Busy => f.write_str("a contact picker is already open"),
            ContactsError::Failed(why) => write!(f, "picking a contact failed: {why}"),
        }
    }
}

impl std::error::Error for ContactsError {}

/// Whether this platform has a contact picker.
pub fn is_supported() -> bool {
    platform::is_supported()
}

/// Opens the system's contact picker, and answers the contact the user picked, holding only
/// `fields`, or `None` when they backed out. Asking for no field asks for the name.
pub async fn pick(fields: &[Field]) -> Result<Option<Contact>, ContactsError> {
    let fields: &[Field] = if fields.is_empty() {
        &[Field::Name]
    } else {
        fields
    };
    let picked = platform::pick(fields).await?;
    Ok(picked
        .map(|contact| contact.only(fields))
        .filter(|contact| !contact.is_empty()))
}

/// What the Android picker lists: whole contacts, phone numbers or email addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(android, test)), allow(dead_code))]
pub(crate) enum Mode {
    Contact = 0,
    Phone = 1,
    Email = 2,
}

/// The narrowest list that gives `fields`: one entry the user picks comes with its own grant,
/// so asking for a number alone gets the number without any permission.
#[cfg_attr(not(any(android, test)), allow(dead_code))]
pub(crate) fn mode_for(fields: &[Field]) -> Mode {
    let wants = |field| fields.contains(&field);
    match (
        wants(Field::Phone),
        wants(Field::Email),
        wants(Field::Address),
    ) {
        (true, false, false) => Mode::Phone,
        (false, true, false) => Mode::Email,
        _ => Mode::Contact,
    }
}

/// A picker's answer once it comes, and who waits for it.
type Answer = Result<Option<Contact>, ContactsError>;

/// Where the open picker's answer waits.
#[derive(Default)]
#[cfg_attr(not(any(android, test)), allow(dead_code))]
pub(crate) struct Slot {
    state: Mutex<(Option<Answer>, Option<Waker>)>,
}

#[cfg_attr(not(any(android, test)), allow(dead_code))]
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

/// The picker open now, if any.
static OPEN: Mutex<Option<Arc<Slot>>> = Mutex::new(None);

fn open() -> MutexGuard<'static, Option<Arc<Slot>>> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lets go of the open picker when its future is dropped: a later answer is then dropped too.
#[cfg_attr(not(any(android, test)), allow(dead_code))]
struct OpenGuard(Arc<Slot>);

impl Drop for OpenGuard {
    fn drop(&mut self) {
        let mut open = open();
        if open.as_ref().is_some_and(|slot| Arc::ptr_eq(slot, &self.0)) {
            *open = None;
        }
    }
}

/// Opens a picker with `start`, which hands it to the platform, and waits for its answer.
#[cfg_attr(not(any(android, test)), allow(dead_code))]
pub(crate) async fn waiting(start: impl FnOnce() -> bool) -> Answer {
    let slot = Arc::new(Slot::default());
    {
        let mut open = open();
        if open.is_some() {
            return Err(ContactsError::Busy);
        }
        *open = Some(slot.clone());
    }
    let _guard = OpenGuard(slot.clone());
    if !start() {
        return Err(ContactsError::Failed(
            "the picker could not be opened".into(),
        ));
    }
    std::future::poll_fn(move |cx| slot.poll(cx.waker())).await
}

/// The platform's answer to the open picker. With none open, it is dropped.
#[cfg_attr(not(any(android, test)), allow(dead_code))]
pub(crate) fn answered(answer: Answer) {
    let slot = open().take();
    match slot {
        Some(slot) => slot.answer(answer),
        None => log::debug!("contacts: an answer came with no picker waiting"),
    }
}

#[cfg(android)]
use crate::android_contacts as platform;

#[cfg(web)]
use crate::contacts_web as platform;

#[cfg(not(any(android, web)))]
mod platform {
    use super::{Contact, ContactsError, Field};

    pub(super) fn is_supported() -> bool {
        false
    }

    pub(super) async fn pick(_fields: &[Field]) -> Result<Option<Contact>, ContactsError> {
        Err(ContactsError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_alone_lists_numbers() {
        assert_eq!(mode_for(&[Field::Phone]), Mode::Phone);
        assert_eq!(mode_for(&[Field::Name, Field::Phone]), Mode::Phone);
        assert_eq!(mode_for(&[Field::Email, Field::Name]), Mode::Email);
    }

    #[test]
    fn several_kinds_list_whole_contacts() {
        assert_eq!(mode_for(&[Field::Name]), Mode::Contact);
        assert_eq!(mode_for(&[Field::Phone, Field::Email]), Mode::Contact);
        assert_eq!(mode_for(&[Field::Address]), Mode::Contact);
        assert_eq!(mode_for(&[Field::Phone, Field::Address]), Mode::Contact);
    }

    #[test]
    fn tagged_values_make_a_contact() {
        let contact = Contact::from_tagged(&[
            "n:Ada Lovelace",
            "p:+44 20 7946 0000",
            "p:+44 20 7946 0000",
            "e:ada@example.org",
            "a:12 St James's Square\nLondon",
            "n:Second name",
            "p:  ",
            "x:unknown",
            "no tag",
        ]);
        assert_eq!(contact.name.as_deref(), Some("Ada Lovelace"));
        assert_eq!(contact.phones, ["+44 20 7946 0000"]);
        assert_eq!(contact.emails, ["ada@example.org"]);
        assert_eq!(contact.addresses, ["12 St James's Square\nLondon"]);
    }

    #[test]
    fn only_the_fields_asked_for_come_back() {
        let contact = Contact::from_tagged(&["n:Ada", "p:1", "e:a@b", "a:Street"]);
        let kept = contact.clone().only(&[Field::Phone]);
        assert_eq!(kept.name, None);
        assert_eq!(kept.phones, ["1"]);
        assert!(kept.emails.is_empty() && kept.addresses.is_empty());
        assert_eq!(
            contact
                .clone()
                .only(&[Field::Name, Field::Address])
                .addresses,
            ["Street"]
        );
        assert!(contact.only(&[]).is_empty());
    }

    /// Runs `future` to its end, polling it until it is ready.
    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        async_io::block_on(future)
    }

    /// The open-picker slot is global; the tests that use it run one at a time.
    static SLOT_TESTS: Mutex<()> = Mutex::new(());

    #[test]
    fn a_picker_answers_its_waiter() {
        let _serial = SLOT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let picked = run(waiting(|| {
            answered(Ok(Some(Contact::from_tagged(&["n:Ada"]))));
            true
        }));
        assert_eq!(picked.unwrap().unwrap().name.as_deref(), Some("Ada"));
        assert!(open().is_none(), "the slot is let go once answered");
    }

    #[test]
    fn a_second_picker_is_refused_while_one_is_open() {
        let _serial = SLOT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let picked = run(waiting(|| {
            let second = run(waiting(|| true));
            assert_eq!(second, Err(ContactsError::Busy));
            answered(Ok(None));
            true
        }));
        assert_eq!(picked, Ok(None));
    }

    #[test]
    fn a_picker_that_cannot_open_fails_and_lets_go() {
        let _serial = SLOT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let picked = run(waiting(|| false));
        assert!(matches!(picked, Err(ContactsError::Failed(_))));
        assert!(open().is_none());
        // A late answer with nothing waiting is dropped quietly.
        answered(Ok(None));
    }

    #[test]
    fn a_dropped_wait_lets_go_of_the_picker() {
        use std::future::Future;
        let _serial = SLOT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        {
            let mut future = std::pin::pin!(waiting(|| true));
            assert!(future.as_mut().poll(&mut cx).is_pending());
            assert!(open().is_some());
        }
        assert!(open().is_none());
    }

    #[test]
    fn this_platform_has_no_picker() {
        assert!(!is_supported());
        assert_eq!(run(pick(&[Field::Name])), Err(ContactsError::Unsupported));
    }
}

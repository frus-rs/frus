// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Adding an event to the calendar** (milestone 936): the system's own event editor, filled
//! in, which the person saves to the calendar of their choice, or an iCalendar file their
//! calendar application opens.
//!
//! ```no_run
//! use std::time::{Duration, SystemTime};
//! use frus_shell::calendar::{self, Event};
//!
//! let start = SystemTime::now() + Duration::from_secs(24 * 3600);
//! let event = Event::new("Dentist", start, start + Duration::from_secs(1800))
//!     .location("12 High Street")
//!     .notes("Bring the insurance card.");
//! if let Err(error) = calendar::add_event(&event) {
//!     log::warn!("{error}");
//! }
//! ```
//!
//! | Platform | What opens |
//! | --- | --- |
//! | Android | The calendar's event editor, through `ACTION_INSERT`. No permission is needed. |
//! | Windows, macOS, Linux | An `.ics` file, opened with the default calendar application. |
//! | Web | An `.ics` file, downloaded; phones offer to add it to their calendar. |
//! | iOS | [`CalendarError::Unsupported`] for now. |
//!
//! Nothing is written to a calendar without the person: they see the event and save it, or
//! not. [`Event::to_ics`] gives the iCalendar text for an application that sends it on its own,
//! by mail or from a server.

use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub use frus_widgets::CalendarDate;

/// When an event takes place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    /// From `start` to `end`, two instants.
    At {
        /// When it starts.
        start: SystemTime,
        /// When it ends.
        end: SystemTime,
    },
    /// Whole days, `first` to `last` included, in whichever time zone the person is in.
    AllDay {
        /// The first day.
        first: CalendarDate,
        /// The last day, the same as `first` for a single day.
        last: CalendarDate,
    },
}

/// An event to add to the calendar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// The event's title.
    pub title: String,
    /// When it takes place.
    pub when: When,
    /// Where it takes place.
    pub location: Option<String>,
    /// A description.
    pub notes: Option<String>,
    /// A web address about the event. Android's editor has no field for it: it is added to the
    /// notes there.
    pub url: Option<String>,
}

impl Event {
    /// An event from `start` to `end`.
    pub fn new(title: impl Into<String>, start: SystemTime, end: SystemTime) -> Self {
        Self::with_when(title, When::At { start, end })
    }

    /// An event lasting the whole days `first` to `last`, both included.
    pub fn all_day(title: impl Into<String>, first: CalendarDate, last: CalendarDate) -> Self {
        Self::with_when(title, When::AllDay { first, last })
    }

    fn with_when(title: impl Into<String>, when: When) -> Self {
        Self {
            title: title.into(),
            when,
            location: None,
            notes: None,
            url: None,
        }
    }

    /// Where it takes place.
    pub fn location(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }

    /// A description.
    pub fn notes(mut self, notes: impl Into<String>) -> Self {
        self.notes = Some(notes.into());
        self
    }

    /// A web address about the event.
    pub fn url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }

    /// Why this event cannot be added, if it cannot: no title, or an end before its start.
    pub fn check(&self) -> Result<(), CalendarError> {
        if self.title.trim().is_empty() {
            return Err(CalendarError::InvalidEvent("the event has no title".into()));
        }
        let backwards = match &self.when {
            When::At { start, end } => end < start,
            When::AllDay { first, last } => last < first,
        };
        if backwards {
            return Err(CalendarError::InvalidEvent(
                "the event ends before it starts".into(),
            ));
        }
        Ok(())
    }

    /// The notes with the address after them: where Android's editor shows both.
    #[cfg_attr(not(any(android, test)), allow(dead_code))]
    pub(crate) fn notes_with_url(&self) -> Option<String> {
        match (&self.notes, &self.url) {
            (Some(notes), Some(url)) => Some(format!("{notes}\n\n{url}")),
            (Some(notes), None) => Some(notes.clone()),
            (None, Some(url)) => Some(url.clone()),
            (None, None) => None,
        }
    }

    /// The event as an iCalendar file (RFC 5545): one `VEVENT` in a `VCALENDAR`, lines ending
    /// in CRLF and folded at 75 bytes, as calendar applications expect.
    pub fn to_ics(&self) -> String {
        self.ics_at(SystemTime::now(), &unique_id())
    }

    /// [`Event::to_ics`] with the stamp and the identifier given, so it can be tested.
    pub(crate) fn ics_at(&self, now: SystemTime, uid: &str) -> String {
        let mut lines = vec![
            "BEGIN:VCALENDAR".to_owned(),
            "VERSION:2.0".to_owned(),
            "PRODID:-//frus//calendar//EN".to_owned(),
            "CALSCALE:GREGORIAN".to_owned(),
            "METHOD:PUBLISH".to_owned(),
            "BEGIN:VEVENT".to_owned(),
            format!("UID:{}", escape(uid)),
            format!("DTSTAMP:{}", utc_stamp(now)),
        ];
        match &self.when {
            When::At { start, end } => {
                lines.push(format!("DTSTART:{}", utc_stamp(*start)));
                lines.push(format!("DTEND:{}", utc_stamp(*end)));
            }
            When::AllDay { first, last } => {
                // The end of an all-day event is the day after its last: it is exclusive.
                lines.push(format!("DTSTART;VALUE=DATE:{}", date_stamp(*first)));
                lines.push(format!("DTEND;VALUE=DATE:{}", date_stamp(last.add_days(1))));
            }
        }
        lines.push(format!("SUMMARY:{}", escape(&self.title)));
        if let Some(location) = &self.location {
            lines.push(format!("LOCATION:{}", escape(location)));
        }
        if let Some(notes) = &self.notes {
            lines.push(format!("DESCRIPTION:{}", escape(notes)));
        }
        if let Some(url) = &self.url {
            // A URI value is not escaped as text is.
            lines.push(format!("URL:{}", url.replace(['\r', '\n'], "")));
        }
        lines.push("END:VEVENT".to_owned());
        lines.push("END:VCALENDAR".to_owned());
        let mut ics = String::new();
        for line in &lines {
            fold(line, &mut ics);
        }
        ics
    }
}

/// Why an event could not be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarError {
    /// The event has no title, or ends before it starts.
    InvalidEvent(String),
    /// Nothing on this device opens calendar events.
    NoHandler,
    /// This platform cannot add events.
    Unsupported,
    /// The platform failed; the text says why.
    Failed(String),
}

impl fmt::Display for CalendarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CalendarError::InvalidEvent(why) => write!(f, "the event cannot be added: {why}"),
            CalendarError::NoHandler => f.write_str("nothing on this device opens calendar events"),
            CalendarError::Unsupported => f.write_str("this platform cannot add calendar events"),
            CalendarError::Failed(why) => write!(f, "the event could not be added: {why}"),
        }
    }
}

impl std::error::Error for CalendarError {}

/// Opens `event` for the person to add to their calendar: the calendar's event editor on
/// Android, an `.ics` file elsewhere. Returns once it is open; whether the person saves it is
/// theirs to decide, and is not reported.
pub fn add_event(event: &Event) -> Result<(), CalendarError> {
    event.check()?;
    platform::add_event(event)
}

/// An identifier no other event of this application shares.
fn unique_id() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:x}-{count}-{:x}@frus", std::process::id())
}

/// Text escaped as an iCalendar TEXT value: backslash, semicolon, comma and line breaks.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Appends `line` folded at 75 bytes (never inside a character), each piece ending in CRLF and
/// each continuation starting with a space.
fn fold(line: &str, out: &mut String) {
    let mut width = 0;
    for c in line.chars() {
        let size = c.len_utf8();
        if width + size > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += size;
    }
    out.push_str("\r\n");
}

/// The civil date of `days` since 1970-01-01 (proleptic Gregorian).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// `time` as an iCalendar UTC date-time, `YYYYMMDDTHHMMSSZ`.
fn utc_stamp(time: SystemTime) -> String {
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs() as i64,
        Err(before) => -(before.duration().as_secs_f64().ceil() as i64),
    };
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, day) = civil(days);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// `date` as an iCalendar DATE, `YYYYMMDD`.
fn date_stamp(date: CalendarDate) -> String {
    format!("{:04}{:02}{:02}", date.year, date.month, date.day)
}

#[cfg(android)]
mod platform {
    use super::{CalendarError, Event};

    pub(super) fn add_event(event: &Event) -> Result<(), CalendarError> {
        crate::android_share::insert_event(event)
    }
}

#[cfg(desktop)]
mod platform {
    use super::{CalendarError, Event};
    use crate::OpenUrlError;

    /// Writes the event to a file of its own and opens it with the default application.
    pub(super) fn add_event(event: &Event) -> Result<(), CalendarError> {
        let folder = crate::cache_dir::app_cache_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("events");
        std::fs::create_dir_all(&folder).map_err(|e| CalendarError::Failed(e.to_string()))?;
        let path = folder.join(super::file_name(&event.title));
        std::fs::write(&path, event.to_ics()).map_err(|e| CalendarError::Failed(e.to_string()))?;
        match crate::open_url::open_path(&path) {
            Ok(()) => Ok(()),
            Err(OpenUrlError::NoHandler) => Err(CalendarError::NoHandler),
            Err(OpenUrlError::Unsupported) => Err(CalendarError::Unsupported),
            Err(error) => Err(CalendarError::Failed(error.to_string())),
        }
    }
}

#[cfg(web)]
mod platform {
    use super::{CalendarError, Event};
    use wasm_bindgen::JsCast;

    /// Downloads the event as an `.ics` file, through a link to a blob that is clicked.
    pub(super) fn add_event(event: &Event) -> Result<(), CalendarError> {
        let failed = |error: wasm_bindgen::JsValue| CalendarError::Failed(format!("{error:?}"));
        let document = web_sys::window()
            .and_then(|window| window.document())
            .ok_or(CalendarError::Unsupported)?;
        let parts = js_sys::Array::of1(&event.to_ics().into());
        let options = web_sys::BlobPropertyBag::new();
        options.set_type("text/calendar;charset=utf-8");
        let blob =
            web_sys::Blob::new_with_str_sequence_and_options(&parts, &options).map_err(failed)?;
        let address = web_sys::Url::create_object_url_with_blob(&blob).map_err(failed)?;
        let link = document.create_element("a").map_err(failed)?;
        link.set_attribute("href", &address).map_err(failed)?;
        link.set_attribute("download", &super::file_name(&event.title))
            .map_err(failed)?;
        let link: web_sys::HtmlElement = link.dyn_into().map_err(|e| failed(e.into()))?;
        link.click();
        // The download has its own copy once it starts; the address is let go a moment later.
        let release = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&address);
        });
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                release.unchecked_ref(),
                60_000,
            );
        }
        Ok(())
    }
}

#[cfg(ios)]
mod platform {
    use super::{CalendarError, Event};

    pub(super) fn add_event(_event: &Event) -> Result<(), CalendarError> {
        Err(CalendarError::Unsupported)
    }
}

/// A file name for the event: its title with only safe characters, then `.ics`.
#[cfg_attr(not(any(desktop, web, test)), allow(dead_code))]
fn file_name(title: &str) -> String {
    let stem: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let stem: Vec<&str> = stem.split('-').filter(|part| !part.is_empty()).collect();
    let stem = stem.join("-");
    let stem: String = stem.chars().take(60).collect();
    if stem.is_empty() {
        "event.ics".to_owned()
    } else {
        format!("{stem}.ics")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn instants_are_written_in_utc() {
        assert_eq!(utc_stamp(at(0)), "19700101T000000Z");
        // 2026-12-12 09:30:05 UTC.
        assert_eq!(utc_stamp(at(1_797_067_805)), "20261212T093005Z");
        // 2024-02-29, a leap day.
        assert_eq!(utc_stamp(at(1_709_164_800)), "20240229T000000Z");
        assert_eq!(
            utc_stamp(UNIX_EPOCH - Duration::from_secs(1)),
            "19691231T235959Z"
        );
    }

    #[test]
    fn a_timed_event_is_one_vevent() {
        let event = Event::new("Dentist", at(1_797_067_805), at(1_797_069_605))
            .location("12 High Street, London")
            .notes("Bring the card; and the form.\nThanks")
            .url("https://example.com/booking?id=7");
        let ics = event.ics_at(at(1_796_986_400), "id-1@frus");
        assert_eq!(
            ics,
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//frus//calendar//EN\r\n\
             CALSCALE:GREGORIAN\r\nMETHOD:PUBLISH\r\nBEGIN:VEVENT\r\nUID:id-1@frus\r\n\
             DTSTAMP:20261211T105320Z\r\nDTSTART:20261212T093005Z\r\n\
             DTEND:20261212T100005Z\r\nSUMMARY:Dentist\r\n\
             LOCATION:12 High Street\\, London\r\n\
             DESCRIPTION:Bring the card\\; and the form.\\nThanks\r\n\
             URL:https://example.com/booking?id=7\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
    }

    #[test]
    fn an_all_day_event_ends_the_day_after_its_last() {
        let event = Event::all_day(
            "Holiday",
            CalendarDate::new(2026, 12, 31),
            CalendarDate::new(2027, 1, 2),
        );
        let ics = event.ics_at(at(0), "x");
        assert!(ics.contains("DTSTART;VALUE=DATE:20261231\r\n"), "{ics}");
        assert!(ics.contains("DTEND;VALUE=DATE:20270103\r\n"), "{ics}");
        assert!(!ics.contains("LOCATION") && !ics.contains("DESCRIPTION"));
    }

    #[test]
    fn long_lines_fold_without_splitting_a_character() {
        let title = "é".repeat(80);
        let ics = Event::new(title.clone(), at(0), at(60)).ics_at(at(0), "x");
        for line in ics.split("\r\n") {
            assert!(line.len() <= 75, "{} bytes: {line}", line.len());
        }
        let unfolded = ics.replace("\r\n ", "");
        assert!(unfolded.contains(&format!("SUMMARY:{title}\r\n")));
    }

    #[test]
    fn text_is_escaped_and_controls_dropped() {
        assert_eq!(escape("a\\b;c,d\r\ne\nf\u{7}g"), "a\\\\b\\;c\\,d\\ne\\nfg");
    }

    #[test]
    fn a_bad_event_is_refused_before_anything_opens() {
        let backwards = Event::new("x", at(100), at(50));
        assert!(matches!(
            add_event(&backwards),
            Err(CalendarError::InvalidEvent(_))
        ));
        let untitled = Event::new("  ", at(0), at(0));
        assert!(matches!(
            untitled.check(),
            Err(CalendarError::InvalidEvent(_))
        ));
        let days = Event::all_day(
            "x",
            CalendarDate::new(2026, 5, 2),
            CalendarDate::new(2026, 5, 1),
        );
        assert!(days.check().is_err());
        assert!(Event::new("x", at(0), at(0)).check().is_ok());
    }

    #[test]
    fn notes_carry_the_address_where_there_is_no_field_for_it() {
        let event = Event::new("x", at(0), at(0));
        assert_eq!(event.notes_with_url(), None);
        let event = event.url("https://a.b");
        assert_eq!(event.notes_with_url().as_deref(), Some("https://a.b"));
        let event = event.notes("Hi");
        assert_eq!(event.notes_with_url().as_deref(), Some("Hi\n\nhttps://a.b"));
    }

    #[test]
    fn file_names_keep_safe_characters() {
        assert_eq!(
            file_name("Team lunch: Q4 / review"),
            "Team-lunch-Q4-review.ics"
        );
        assert_eq!(file_name("Réunion"), "Réunion.ics");
        assert_eq!(file_name("../.."), "event.ics");
    }

    /// Opens a real event in this desktop's calendar application: run by hand, with
    /// `--ignored`, and look at the screen.
    #[cfg(desktop)]
    #[test]
    #[ignore = "opens the calendar application"]
    fn opens_in_the_calendar_application() {
        let start = SystemTime::now() + Duration::from_secs(7 * 24 * 3600);
        let event = Event::new("frus check", start, start + Duration::from_secs(1800))
            .location("12 High Street")
            .notes("Opened by frus-shell's calendar test.");
        assert_eq!(add_event(&event), Ok(()));
    }

    #[test]
    fn identifiers_differ() {
        assert_ne!(unique_id(), unique_id());
    }
}

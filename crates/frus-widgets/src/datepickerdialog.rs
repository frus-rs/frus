// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`DatePickerDialog`]: the full **modal date picker** — a calendar or a text field, a
//! list of years, a single date or a range — over [`DatePickerModel`], the state it keeps.
//!
//! Like every overlay here it is **controlled**. The application keeps a
//! `DatePickerModel` while the picker is open (an `Option` in its state: `Some` is open),
//! hands each [`DatePickerEvent`] the picker sends back to [`DatePickerModel::update`],
//! and acts on the [`DatePickerOutcome`] that comes back when the person confirms or
//! cancels:
//!
//! ```
//! use frus_widgets::{CalendarDate, DatePickerDialog, DatePickerEvent, DatePickerModel, DatePickerOutcome, Text};
//!
//! #[derive(Clone)]
//! enum Msg { Picker(DatePickerEvent) }
//!
//! let mut picker = Some(DatePickerModel::single(
//!     Some(CalendarDate::new(2026, 8, 17)),
//!     CalendarDate::new(2000, 1, 1),
//!     CalendarDate::new(2040, 12, 31),
//! ));
//! // In the view:
//! let _screen = DatePickerDialog::new(picker.as_ref(), Msg::Picker).body(Text::new("…"));
//! // In the update:
//! if let Some(model) = &mut picker {
//!     if let Some(DatePickerOutcome::Picked(date)) = model.update(DatePickerEvent::Confirm) {
//!         assert_eq!(date, CalendarDate::new(2026, 8, 17));
//!         picker = None;
//!     }
//! }
//! ```
//!
//! The calendar follows the reader's locale: the week starts where theirs does, the months
//! and weekdays are theirs, and a typed date is read in their order (day first in French).
//! The keyboard moves a cursor over the days (arrows, Page Up / Page Down for months, Home /
//! End for the week), Enter or Space picks the day under it.

use frus_core::{Color, Insets, Point, Rect, Scene, TextStyle};
use frus_layout::{Align, Dimension, FlexDirection, Justify, Style};

use crate::flex::Flex;
use crate::interaction::Status;
use crate::shortcuts::{KeyStroke, ShortcutKey};
use crate::text::Text;
use crate::theme::Theme;
use crate::widget::Widget;

// ---------------------------------------------------------------------------------------
// Dates
// ---------------------------------------------------------------------------------------

/// A day of the proleptic Gregorian calendar, with no time and no zone.
///
/// ```
/// use frus_widgets::CalendarDate;
/// let d = CalendarDate::new(2024, 2, 28);
/// assert_eq!(d.add_days(1), CalendarDate::new(2024, 2, 29)); // a leap year
/// assert_eq!(d.add_days(2), CalendarDate::new(2024, 3, 1));
/// assert_eq!(CalendarDate::new(2024, 1, 31).add_months(1), CalendarDate::new(2024, 2, 29));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CalendarDate {
    /// The year.
    pub year: i32,
    /// The month, 1 to 12.
    pub month: u32,
    /// The day of the month, from 1.
    pub day: u32,
}

impl CalendarDate {
    /// The date `year`-`month`-`day`, the month clamped to 1..=12 and the day to the month.
    pub fn new(year: i32, month: u32, day: u32) -> Self {
        let month = month.clamp(1, 12);
        let day = day.clamp(1, days_in_month(year, month));
        Self { year, month, day }
    }

    /// Whether `year`-`month`-`day` is a real date.
    ///
    /// ```
    /// use frus_widgets::CalendarDate;
    /// assert!(CalendarDate::is_valid(2000, 2, 29));
    /// assert!(!CalendarDate::is_valid(1900, 2, 29));
    /// ```
    pub fn is_valid(year: i32, month: u32, day: u32) -> bool {
        (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
    }

    /// Today, by the system clock (UTC).
    pub fn today() -> Self {
        // Not the standard library's clock: it panics in a browser.
        let secs = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Self::from_days(secs.div_euclid(86_400))
    }

    /// Days since 1970-01-01.
    pub fn to_days(self) -> i64 {
        // Howard Hinnant's days_from_civil.
        let y = self.year as i64 - if self.month <= 2 { 1 } else { 0 };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = self.month as i64;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + self.day as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date `days` after 1970-01-01.
    pub fn from_days(days: i64) -> Self {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        Self {
            year: (if m <= 2 { y + 1 } else { y }) as i32,
            month: m,
            day: d,
        }
    }

    /// The day of the week, 0 for Sunday to 6 for Saturday.
    ///
    /// ```
    /// use frus_widgets::CalendarDate;
    /// assert_eq!(CalendarDate::new(2026, 11, 8).weekday(), 0); // a Sunday
    /// ```
    pub fn weekday(self) -> usize {
        // 1970-01-01 was a Thursday.
        (self.to_days() + 4).rem_euclid(7) as usize
    }

    /// The date `n` days on (or back, for a negative `n`).
    pub fn add_days(self, n: i64) -> Self {
        Self::from_days(self.to_days() + n)
    }

    /// The same day `n` months on, or the month's last day where it is shorter.
    pub fn add_months(self, n: i32) -> Self {
        let total = self.year * 12 + self.month as i32 - 1 + n;
        let (year, month) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
        Self::new(year, month, self.day.min(days_in_month(year, month)))
    }

    /// Clamped between `first` and `last`.
    pub fn clamp_to(self, first: Self, last: Self) -> Self {
        self.max(first).min(last)
    }
}

/// Whether `year` is a leap year.
///
/// ```
/// use frus_widgets::is_leap_year;
/// assert!(is_leap_year(2024) && is_leap_year(2000));
/// assert!(!is_leap_year(1900) && !is_leap_year(2026));
/// ```
pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// The days in `month` (1..=12) of `year`.
///
/// ```
/// use frus_widgets::days_in_month;
/// assert_eq!(days_in_month(2024, 2), 29);
/// assert_eq!(days_in_month(2023, 2), 28);
/// ```
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 30,
    }
}

/// How many blank cells come before the 1st of `month` when the week starts on
/// `first_day_of_week` (0 = Sunday).
///
/// ```
/// use frus_widgets::month_lead_cells;
/// // 1 November 2026 is a Sunday: no blank cell from Sunday, six from Monday.
/// assert_eq!(month_lead_cells(2026, 11, 0), 0);
/// assert_eq!(month_lead_cells(2026, 11, 1), 6);
/// ```
pub fn month_lead_cells(year: i32, month: u32, first_day_of_week: usize) -> usize {
    let first = CalendarDate::new(year, month, 1).weekday();
    (first as isize - first_day_of_week as isize).rem_euclid(7) as usize
}

/// Reads a typed date in the order of `pattern` (`mm/dd/yyyy`, `dd.mm.yyyy`,
/// `yyyy/mm/dd` — what [`Localizations::date_input_format`] answers; French letters, `j` and
/// `a`, are read as day and year too). `/`, `-` and `.` all split, in the text and in the
/// pattern.
///
/// ```
/// use frus_widgets::{parse_date, CalendarDate};
/// assert_eq!(parse_date("8/17/2026", "mm/dd/yyyy"), Some(CalendarDate::new(2026, 8, 17)));
/// assert_eq!(parse_date("17.08.2026", "jj/mm/aaaa"), Some(CalendarDate::new(2026, 8, 17)));
/// assert_eq!(parse_date("17.8.2026", "dd.mm.yyyy"), Some(CalendarDate::new(2026, 8, 17)));
/// assert_eq!(parse_date("2026/8/17", "yyyy/mm/dd"), Some(CalendarDate::new(2026, 8, 17)));
/// assert_eq!(parse_date("2/30/2026", "mm/dd/yyyy"), None);
/// ```
///
/// [`Localizations::date_input_format`]: crate::Localizations::date_input_format
pub fn parse_date(text: &str, pattern: &str) -> Option<CalendarDate> {
    let order: Vec<char> = pattern
        .split(DATE_SEPARATORS)
        .filter_map(|p| p.chars().next())
        .map(|c| match c.to_ascii_lowercase() {
            'j' | 't' => 'd',
            'a' | 'y' => 'y',
            other => other,
        })
        .collect();
    let parts: Vec<&str> = text.trim().split(['/', '-', '.']).map(str::trim).collect();
    if parts.len() != 3 || order.len() != 3 {
        return None;
    }
    let (mut y, mut m, mut d) = (None, None, None);
    for (part, which) in parts.iter().zip(order) {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let n: i64 = part.parse().ok()?;
        match which {
            'y' => {
                if part.len() != 4 {
                    return None;
                }
                y = Some(n as i32)
            }
            'm' => m = Some(n as u32),
            'd' => d = Some(n as u32),
            _ => return None,
        }
    }
    let (y, m, d) = (y?, m?, d?);
    CalendarDate::is_valid(y, m, d).then(|| CalendarDate::new(y, m, d))
}

/// Writes a date in the order of `pattern`, zero-padded, with the pattern's own separator.
///
/// ```
/// use frus_widgets::{format_date, CalendarDate};
/// assert_eq!(format_date(CalendarDate::new(2026, 8, 7), "mm/dd/yyyy"), "08/07/2026");
/// assert_eq!(format_date(CalendarDate::new(2026, 8, 7), "jj/mm/aaaa"), "07/08/2026");
/// assert_eq!(format_date(CalendarDate::new(2026, 8, 7), "dd.mm.yyyy"), "07.08.2026");
/// ```
pub fn format_date(date: CalendarDate, pattern: &str) -> String {
    let separator = pattern
        .chars()
        .find(|c| DATE_SEPARATORS.contains(c))
        .unwrap_or('/');
    pattern
        .split(DATE_SEPARATORS)
        .map(|p| match p.chars().next().map(|c| c.to_ascii_lowercase()) {
            Some('y' | 'a') => format!("{:04}", date.year),
            Some('m') => format!("{:02}", date.month),
            _ => format!("{:02}", date.day),
        })
        .collect::<Vec<_>>()
        .join(separator.encode_utf8(&mut [0; 4]))
}

/// What splits a date's day, month and year, typed or in a pattern.
const DATE_SEPARATORS: [char; 3] = ['/', '-', '.'];

// ---------------------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------------------

/// Whether the picker shows its calendar or a text field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DatePickerMode {
    /// The month calendar.
    #[default]
    Calendar,
    /// A text field (two for a range).
    Input,
}

/// Something the person did in a [`DatePickerDialog`]; hand it to
/// [`DatePickerModel::update`].
#[derive(Clone, Debug, PartialEq)]
pub enum DatePickerEvent {
    /// A day was tapped.
    Select(CalendarDate),
    /// The month shown moved by this many months.
    ShiftMonth(i32),
    /// The list of years was opened or closed.
    ToggleYears,
    /// A year was picked from the list.
    PickYear(i32),
    /// The calendar / text field switch.
    ToggleMode,
    /// The keyboard cursor moved by this many days.
    MoveCursor(i64),
    /// The keyboard cursor moved by this many months.
    MoveCursorMonths(i32),
    /// The keyboard cursor went to the start (`false`) or the end (`true`) of its week.
    CursorToWeekEdge(bool),
    /// The day under the keyboard cursor was picked.
    SelectCursor,
    /// The text field (the start's, for a range) now reads this.
    Input(String),
    /// A range's end field now reads this.
    InputEnd(String),
    /// OK, or Save.
    Confirm,
    /// Cancel, the scrim, or Escape.
    Cancel,
}

/// How a picker ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatePickerOutcome {
    /// A single date was confirmed.
    Picked(CalendarDate),
    /// A range was confirmed: start, then end (the same day for a one-day range).
    PickedRange(CalendarDate, CalendarDate),
    /// The picker was dismissed.
    Cancelled,
}

/// What an open [`DatePickerDialog`] keeps between frames: the mode, the month shown, the
/// selection, what has been typed.
#[derive(Clone, Debug, PartialEq)]
pub struct DatePickerModel {
    /// Calendar or text field.
    pub mode: DatePickerMode,
    /// Picking a range rather than one date.
    pub range: bool,
    /// The earliest date that may be picked.
    pub first: CalendarDate,
    /// The latest date that may be picked.
    pub last: CalendarDate,
    /// Today, outlined in the calendar.
    pub today: CalendarDate,
    /// The month shown: its year and month.
    pub shown: (i32, u32),
    /// Is the list of years open?
    pub years: bool,
    /// The date picked so far (a range's start).
    pub selected: Option<CalendarDate>,
    /// A range's end.
    pub end: Option<CalendarDate>,
    /// The keyboard cursor.
    pub cursor: CalendarDate,
    /// Whether the cursor has been moved by the keyboard, and so is drawn.
    pub cursor_shown: bool,
    /// The text field (a range's start field).
    pub input: String,
    /// A range's end field.
    pub input_end: String,
    /// What is wrong with what was typed, once confirmed.
    pub error: Option<String>,
    /// A range's end field's error.
    pub error_end: Option<String>,
}

impl DatePickerModel {
    /// A picker for one date, opened on `initial` (else today), allowing `first..=last`.
    pub fn single(initial: Option<CalendarDate>, first: CalendarDate, last: CalendarDate) -> Self {
        let (first, last) = (first.min(last), first.max(last));
        let today = CalendarDate::today();
        let open = initial.unwrap_or(today).clamp_to(first, last);
        let pattern = crate::localizations::of().date_input_format().to_string();
        Self {
            mode: DatePickerMode::Calendar,
            range: false,
            first,
            last,
            today,
            shown: (open.year, open.month),
            years: false,
            selected: initial.map(|d| d.clamp_to(first, last)),
            end: None,
            cursor: open,
            cursor_shown: false,
            input: initial
                .map(|d| format_date(d, &pattern))
                .unwrap_or_default(),
            input_end: String::new(),
            error: None,
            error_end: None,
        }
    }

    /// A picker for a range, opened on `start..=end` if given.
    pub fn range(
        start: Option<CalendarDate>,
        end: Option<CalendarDate>,
        first: CalendarDate,
        last: CalendarDate,
    ) -> Self {
        let mut m = Self::single(start, first, last);
        m.range = true;
        m.end = end.map(|d| d.clamp_to(m.first, m.last));
        let pattern = crate::localizations::of().date_input_format().to_string();
        m.input_end = m.end.map(|d| format_date(d, &pattern)).unwrap_or_default();
        m
    }

    /// Opens in the text field rather than the calendar.
    pub fn input_mode(mut self) -> Self {
        self.mode = DatePickerMode::Input;
        self
    }

    /// Says what today is, for the outline (the system's clock unless told).
    pub fn with_today(mut self, today: CalendarDate) -> Self {
        self.today = today;
        self
    }

    /// Whether `date` may be picked.
    pub fn allows(&self, date: CalendarDate) -> bool {
        date >= self.first && date <= self.last
    }

    fn show(&mut self, date: CalendarDate) {
        self.shown = (date.year, date.month);
    }

    fn pick(&mut self, date: CalendarDate) {
        if !self.allows(date) {
            return;
        }
        self.cursor = date;
        let pattern = crate::localizations::of().date_input_format().to_string();
        if !self.range {
            self.selected = Some(date);
            self.input = format_date(date, &pattern);
            return;
        }
        match (self.selected, self.end) {
            (Some(start), None) if date >= start => {
                self.end = Some(date);
                self.input_end = format_date(date, &pattern);
            }
            _ => {
                self.selected = Some(date);
                self.end = None;
                self.input = format_date(date, &pattern);
                self.input_end.clear();
            }
        }
    }

    fn read(&self, text: &str) -> Result<CalendarDate, String> {
        let l10n = crate::localizations::of();
        match parse_date(text, l10n.date_input_format()) {
            None => Err(l10n.invalid_date_label().to_string()),
            Some(d) if !self.allows(d) => Err(l10n.date_out_of_range_label().to_string()),
            Some(d) => Ok(d),
        }
    }

    /// Applies one event; returns how the picker ended, if it did.
    ///
    /// ```
    /// use frus_widgets::{CalendarDate, DatePickerEvent, DatePickerModel, DatePickerOutcome};
    /// let mut m = DatePickerModel::range(None, None, CalendarDate::new(2026, 1, 1), CalendarDate::new(2026, 12, 31));
    /// m.update(DatePickerEvent::Select(CalendarDate::new(2026, 3, 4)));
    /// m.update(DatePickerEvent::Select(CalendarDate::new(2026, 3, 9)));
    /// assert_eq!(
    ///     m.update(DatePickerEvent::Confirm),
    ///     Some(DatePickerOutcome::PickedRange(CalendarDate::new(2026, 3, 4), CalendarDate::new(2026, 3, 9)))
    /// );
    /// ```
    pub fn update(&mut self, event: DatePickerEvent) -> Option<DatePickerOutcome> {
        match event {
            DatePickerEvent::Select(date) => self.pick(date),
            DatePickerEvent::ShiftMonth(n) => {
                let (y, m) = self.shown;
                let to = CalendarDate::new(y, m, 1).add_months(n);
                let lo = CalendarDate::new(self.first.year, self.first.month, 1);
                let hi = CalendarDate::new(self.last.year, self.last.month, 1);
                self.show(to.clamp_to(lo, hi));
            }
            DatePickerEvent::ToggleYears => self.years = !self.years,
            DatePickerEvent::PickYear(year) => {
                let year = year.clamp(self.first.year, self.last.year);
                let to = CalendarDate::new(year, self.shown.1, 1);
                let lo = CalendarDate::new(self.first.year, self.first.month, 1);
                let hi = CalendarDate::new(self.last.year, self.last.month, 1);
                self.show(to.clamp_to(lo, hi));
                self.cursor = CalendarDate::new(year, self.cursor.month, self.cursor.day)
                    .clamp_to(self.first, self.last);
                self.years = false;
            }
            DatePickerEvent::ToggleMode => {
                self.mode = match self.mode {
                    DatePickerMode::Calendar => DatePickerMode::Input,
                    DatePickerMode::Input => {
                        // What was typed, if it reads, is what the calendar shows.
                        if let Ok(d) = self.read(&self.input.clone()) {
                            self.selected = Some(d);
                            self.show(d);
                        }
                        if self.range {
                            if let Ok(d) = self.read(&self.input_end.clone()) {
                                self.end = Some(d);
                            }
                        }
                        DatePickerMode::Calendar
                    }
                };
                self.error = None;
                self.error_end = None;
                self.years = false;
            }
            DatePickerEvent::MoveCursor(n) => {
                self.cursor = self.cursor.add_days(n).clamp_to(self.first, self.last);
                self.cursor_shown = true;
                self.show(self.cursor);
            }
            DatePickerEvent::MoveCursorMonths(n) => {
                self.cursor = self.cursor.add_months(n).clamp_to(self.first, self.last);
                self.cursor_shown = true;
                self.show(self.cursor);
            }
            DatePickerEvent::CursorToWeekEdge(end) => {
                let first = crate::localizations::of().first_day_of_week_index() % 7;
                let into = (self.cursor.weekday() as i64 - first as i64).rem_euclid(7);
                let n = if end { 6 - into } else { -into };
                self.cursor = self.cursor.add_days(n).clamp_to(self.first, self.last);
                self.cursor_shown = true;
                self.show(self.cursor);
            }
            DatePickerEvent::SelectCursor => {
                let c = self.cursor;
                self.pick(c);
            }
            DatePickerEvent::Input(text) => {
                self.input = text;
                self.error = None;
            }
            DatePickerEvent::InputEnd(text) => {
                self.input_end = text;
                self.error_end = None;
            }
            DatePickerEvent::Confirm => return self.confirm(),
            DatePickerEvent::Cancel => return Some(DatePickerOutcome::Cancelled),
        }
        None
    }

    fn confirm(&mut self) -> Option<DatePickerOutcome> {
        if self.mode == DatePickerMode::Input {
            let start = self.read(&self.input.clone());
            if !self.range {
                return match start {
                    Ok(d) => {
                        self.selected = Some(d);
                        Some(DatePickerOutcome::Picked(d))
                    }
                    Err(e) => {
                        self.error = Some(e);
                        None
                    }
                };
            }
            let end = self.read(&self.input_end.clone());
            let end = match (&start, end) {
                (Ok(s), Ok(e)) if e < *s => Err(crate::localizations::of()
                    .date_out_of_range_label()
                    .to_string()),
                (_, end) => end,
            };
            return match (start, end) {
                (Ok(s), Ok(e)) => Some(DatePickerOutcome::PickedRange(s, e)),
                (s, e) => {
                    self.error = s.err();
                    self.error_end = e.err();
                    None
                }
            };
        }
        match (self.range, self.selected, self.end) {
            (false, Some(d), _) => Some(DatePickerOutcome::Picked(d)),
            (true, Some(s), e) => Some(DatePickerOutcome::PickedRange(s, e.unwrap_or(s))),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------
// The look
// ---------------------------------------------------------------------------------------

/// Theme defaults for [`DatePickerDialog`]; each `None` falls through to the default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DatePickerDialogTheme {
    /// The dialog's surface. Unset, `surface_container_high`.
    pub background: Option<Color>,
    /// The headline's type. Unset, `headline_large` (`headline_small` for a range).
    pub headline_style: Option<TextStyle>,
    /// The small heading's type. Unset, `label_large`.
    pub help_style: Option<TextStyle>,
    /// A picked day's fill. Unset, `primary`.
    pub selected_day_background: Option<Color>,
    /// A picked day's figure. Unset, `on_primary`.
    pub selected_day_foreground: Option<Color>,
    /// Today's outline and figure. Unset, `primary`.
    pub today_color: Option<Color>,
    /// The band between a range's ends. Unset, `secondary_container`.
    pub range_background: Option<Color>,
    /// How far the dialog is held off the window's edges (milestone 866). Unset,
    /// [`DATE_PICKER_INSET_PADDING`].
    pub inset_padding: Option<Insets>,
    /// The narrowest a day's column gets when the window is too narrow for the calendar's
    /// usual 48 (milestone 868). Unset, [`DATE_PICKER_MIN_DAY_WIDTH`].
    pub min_day_width: Option<f32>,
}

/// **The narrowest a day's column gets** (milestone 868), unless the theme says otherwise.
/// On a window too narrow for seven columns of 48, the columns share the room there is, down
/// to this: 32 still holds a two-figure day and a circle around it, and seven of them, with
/// the calendar's sides and the picker's inset, fit a window 280 wide.
pub const DATE_PICKER_MIN_DAY_WIDTH: f32 = 32.0;

/// **How far a date picker is held off the window's edges**, unless said otherwise
/// (milestone 866): sixteen across and twenty-four down, closer than a dialog's forty, so that
/// its 360-wide calendar fits a phone's window. At forty it needed 440, and a phone 423 wide
/// cut its sides off.
pub const DATE_PICKER_INSET_PADDING: Insets = Insets {
    top: 24.0,
    right: 16.0,
    bottom: 24.0,
    left: 16.0,
};

/// The date picker theme's inset, then [`DATE_PICKER_INSET_PADDING`].
fn themed_inset(theme: Option<&Theme>) -> Insets {
    theme
        .and_then(|t| t.widgets.date_picker_dialog.inset_padding)
        .unwrap_or(DATE_PICKER_INSET_PADDING)
}

/// A day cell's side.
const DAY: f32 = 40.0;
/// A day column's width where there is room: the dialog's 360 less 12 at each side, over
/// seven. Narrower windows share what they have (see [`DATE_PICKER_MIN_DAY_WIDTH`]).
const COLUMN: f32 = 48.0;
/// A year's cell in the list of years where there is room: three to the dialog's 360 less
/// 24 at each side.
const YEAR_CELL: f32 = 104.0;
/// The pill drawn around a year.
const YEAR_PILL: (f32, f32) = (72.0, 36.0);
/// A row of years (`calendar_date_picker.dart:49`).
const YEAR_ROW: f32 = 52.0;
/// A [`YearPicker`]'s columns, the room between them and either side of them (`:47-50`).
const YEAR_COLUMNS: usize = 3;
const YEAR_SPACING: f32 = 8.0;
const YEAR_PADDING: f32 = 16.0;
/// The fewest years a [`YearPicker`] shows, years out of range filling the rest (`:1436`).
const YEAR_MIN_SHOWN: i32 = 18;

/// A column of the calendar or of the list of years: `basis` wide where there is room,
/// narrower where there is not, never below `min` (milestone 868).
fn column_style(basis: f32, min: f32, height: f32) -> Style {
    Style {
        // A width, not a basis: it is also what the column asks for when its row is
        // measured, so a calendar with room is its 360 and not seven floors.
        width: Dimension::Length(basis),
        flex_shrink: 1.0,
        min_width: Dimension::Length(min.min(basis)),
        height: Dimension::Length(height),
        justify: Justify::Center,
        align: Align::Center,
        ..Default::default()
    }
}

/// A weekday's column, holding its initial centred in a box as wide as the column.
struct HeadCell<Msg> {
    min: f32,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for HeadCell<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            justify: Justify::Start,
            align: Align::Stretch,
            ..column_style(COLUMN, self.min, ROW)
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }
}
/// A day row's height.
const ROW: f32 = 42.0;
/// The dialog's width in calendar mode.
pub const DATE_PICKER_WIDTH: f32 = 360.0;

/// How a day cell is to be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DayLook {
    day: u32,
    selected: bool,
    today: bool,
    disabled: bool,
    cursor: bool,
    /// The range band: (from the cell's centre leftward, rightward).
    band: (bool, bool),
}

struct DayCell<Msg> {
    look: DayLook,
    message: Option<Msg>,
    /// The narrowest its column gets.
    min: f32,
}

impl<Msg: Clone> Widget<Msg> for DayCell<Msg> {
    fn style(&self) -> Style {
        column_style(COLUMN, self.min, ROW)
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let l = self.look;
        if l.day == 0 {
            return;
        }
        let t = theme.widgets.date_picker_dialog;
        let o = status.opacity;
        let cx = bounds.x + bounds.width * 0.5;
        let cy = bounds.y + bounds.height * 0.5;
        // As wide as the column leaves room for, in a narrow calendar.
        let side = DAY.min(bounds.width).min(bounds.height);
        let circle = Rect::new(cx - side * 0.5, cy - side * 0.5, side, side);
        let band_color = t
            .range_background
            .unwrap_or(theme.scheme.secondary_container)
            .fade(o);
        let (left, right) = l.band;
        if left {
            scene.fill_rect(
                Rect::new(bounds.x, circle.y, cx - bounds.x, side),
                band_color,
            );
        }
        if right {
            scene.fill_rect(
                Rect::new(cx, circle.y, bounds.x + bounds.width - cx, side),
                band_color,
            );
        }
        let primary = t.today_color.unwrap_or(theme.scheme.primary);
        let (fill, fg) = if l.selected {
            (
                Some(t.selected_day_background.unwrap_or(theme.scheme.primary)),
                t.selected_day_foreground.unwrap_or(theme.scheme.on_primary),
            )
        } else if l.disabled {
            (None, theme.scheme.on_surface.fade(0.38))
        } else if l.today {
            (None, primary)
        } else {
            (None, theme.scheme.on_surface)
        };
        if let Some(fill) = fill {
            scene.draw_rect(circle, fill.fade(o), side * 0.5, 0.0, Color::TRANSPARENT);
        } else if !l.disabled {
            let wash = theme.state_layer(Color::TRANSPARENT, theme.scheme.on_surface, &status);
            if wash.a > 0.0 {
                scene.draw_rect(circle, wash.fade(o), side * 0.5, 0.0, Color::TRANSPARENT);
            }
        }
        if l.today && !l.selected {
            scene.draw_rect(circle, Color::TRANSPARENT, side * 0.5, 1.0, primary.fade(o));
        }
        if l.cursor {
            let ring = Rect::new(circle.x - 2.0, circle.y - 2.0, side + 4.0, side + 4.0);
            scene.draw_rect(
                ring,
                Color::TRANSPARENT,
                side * 0.5 + 2.0,
                2.0,
                theme.scheme.secondary.fade(o),
            );
        }
        let label = l.day.to_string();
        let style = theme.text.body_large.resolved();
        let w = frus_text::measure_resolved(&label, &style).width;
        scene.text(
            Point::new(cx - w * 0.5, cy - style.line_height() * 0.5),
            label,
            &style,
            fg.fade(o),
        );
    }

    fn on_click(&self) -> Option<Msg> {
        self.message.clone()
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        if self.look.day == 0 {
            return None;
        }
        let mut s = frus_core::SemanticsProperties::new(frus_core::Role::Button)
            .label(self.look.day.to_string());
        if self.look.selected {
            s = s.toggled(true);
        }
        if self.look.disabled {
            s = s.disabled(true);
        }
        Some(s)
    }
}

/// The rows of a list of years, inside `padding` either side. The row holding the chosen
/// year asks the list around it to keep it in the middle (milestone 1002): the list opens on
/// it, as the reference's opens two rows above it, and glides to a year chosen from outside.
/// The scroll view asks only its content, so the rows ask rather than the year's cell.
struct YearRows<Msg> {
    padding: f32,
    /// The chosen year and its row.
    keep: Option<(i32, usize)>,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone> Widget<Msg> for YearRows<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align: Align::Stretch,
            padding: Insets::symmetric(self.padding, 0.0),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn keep_visible(
        &self,
        size: frus_core::Size,
        _theme: &Theme,
    ) -> Option<crate::ui::KeepVisible> {
        let (year, row) = self.keep?;
        Some(crate::ui::KeepVisible {
            key: year as u32 as u64,
            rect: Rect::new(0.0, row as f32 * YEAR_ROW, size.width, YEAR_ROW),
            centre: true,
        })
    }
}

/// A year in the list of years.
struct YearCell<Msg> {
    year: i32,
    selected: bool,
    current: bool,
    message: Option<Msg>,
    /// A share of its row, as a [`YearPicker`]'s tiles are, rather than the dialog's
    /// fixed column.
    fill: bool,
}

impl<Msg: Clone> Widget<Msg> for YearCell<Msg> {
    fn style(&self) -> Style {
        if self.fill {
            return Style {
                flex_grow: 1.0,
                flex_basis: Dimension::Length(0.0),
                min_width: Dimension::Length(YEAR_PILL.0),
                height: Dimension::Length(YEAR_ROW),
                justify: Justify::Center,
                align: Align::Center,
                ..Default::default()
            };
        }
        column_style(YEAR_CELL, YEAR_PILL.0, YEAR_ROW)
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let t = theme.widgets.date_picker_dialog;
        let o = status.opacity;
        let (pw, ph) = YEAR_PILL;
        let pill = Rect::new(
            bounds.x + (bounds.width - pw) * 0.5,
            bounds.y + (bounds.height - ph) * 0.5,
            pw,
            ph,
        );
        let primary = t.today_color.unwrap_or(theme.scheme.primary);
        let fg = if self.selected {
            scene.draw_rect(
                pill,
                t.selected_day_background
                    .unwrap_or(theme.scheme.primary)
                    .fade(o),
                18.0,
                0.0,
                Color::TRANSPARENT,
            );
            t.selected_day_foreground.unwrap_or(theme.scheme.on_primary)
        } else {
            let wash = theme.state_layer(Color::TRANSPARENT, theme.scheme.on_surface, &status);
            if wash.a > 0.0 {
                scene.draw_rect(pill, wash.fade(o), 18.0, 0.0, Color::TRANSPARENT);
            }
            if self.current {
                scene.draw_rect(pill, Color::TRANSPARENT, 18.0, 1.0, primary.fade(o));
                primary
            } else if self.message.is_none() {
                theme.scheme.on_surface.fade(0.38)
            } else {
                theme.scheme.on_surface_variant
            }
        };
        let label = self.year.to_string();
        let style = theme.text.body_large.resolved();
        let w = frus_text::measure_resolved(&label, &style).width;
        scene.text(
            Point::new(
                pill.x + (pill.width - w) * 0.5,
                pill.y + (pill.height - style.line_height()) * 0.5,
            ),
            label,
            &style,
            fg.fade(o),
        );
    }

    fn on_click(&self) -> Option<Msg> {
        self.message.clone()
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        let mut s = frus_core::SemanticsProperties::new(frus_core::Role::Button)
            .label(self.year.to_string());
        if self.selected {
            s = s.toggled(true);
        }
        if self.message.is_none() {
            s = s.disabled(true);
        }
        Some(s)
    }
}

/// The days of the shown month as cells, in rows of seven starting where the reader's week
/// starts. Pure, so the grid is tested on its own.
fn month_cells(model: &DatePickerModel) -> Vec<DayLook> {
    let (year, month) = model.shown;
    let first = crate::localizations::of().first_day_of_week_index() % 7;
    let lead = month_lead_cells(year, month, first);
    let mut cells = vec![
        DayLook {
            day: 0,
            selected: false,
            today: false,
            disabled: true,
            cursor: false,
            band: (false, false),
        };
        lead
    ];
    let (start, end) = (model.selected, if model.range { model.end } else { None });
    for day in 1..=days_in_month(year, month) {
        let date = CalendarDate::new(year, month, day);
        let selected = Some(date) == start || Some(date) == end;
        let band = match (start, end) {
            (Some(s), Some(e)) if s < e => (date > s && date <= e, date >= s && date < e),
            _ => (false, false),
        };
        cells.push(DayLook {
            day,
            selected,
            today: date == model.today,
            disabled: !model.allows(date),
            cursor: model.cursor_shown && date == model.cursor,
            band,
        });
    }
    cells
}

/// The full modal date picker: a heading, the date picked in big type, a switch between a
/// calendar and a text field, and Cancel / OK.
///
/// ```
/// use frus_widgets::{CalendarDate, DatePickerDialog, DatePickerModel, Text};
/// let model = DatePickerModel::single(None, CalendarDate::new(2020, 1, 1), CalendarDate::new(2030, 12, 31));
/// let _picker: DatePickerDialog<()> = DatePickerDialog::new(Some(&model), |_| ());
/// ```
///
/// [`body`](Self::body) puts it in a modal [`Dialog`](crate::Dialog) over a screen; on its
/// own it is the panel, for a picker docked in a page. **Themed** through
/// [`DatePickerDialogTheme`] (`theme.widgets.date_picker_dialog`).
pub struct DatePickerDialog<Msg = crate::callback::Callback> {
    open: bool,
    children: Vec<Box<dyn Widget<Msg>>>,
    dismiss: Option<Msg>,
    width: f32,
    inset_padding: Option<Insets>,
}

impl<Msg: Clone + 'static> DatePickerDialog<Msg> {
    /// The picker for `model` (`None` builds a closed picker), sending what the person does
    /// through `on_event`.
    pub fn new<R: crate::callback::IntoMsg<Msg>>(
        model: Option<&DatePickerModel>,
        on_event: impl Fn(DatePickerEvent) -> R + 'static,
    ) -> Self {
        let on: std::rc::Rc<dyn Fn(DatePickerEvent) -> Msg> =
            std::rc::Rc::new(crate::callback::handler1(on_event));
        let Some(model) = model else {
            return Self {
                open: false,
                children: Vec::new(),
                dismiss: None,
                width: DATE_PICKER_WIDTH,
                inset_padding: None,
            };
        };
        let dismiss = Some(on(DatePickerEvent::Cancel));
        let panel = crate::themebuilder::ThemeBuilder::boxed({
            let model = model.clone();
            move |theme| Box::new(panel(&model, &on, theme))
        });
        Self {
            open: true,
            children: vec![Box::new(panel)],
            dismiss,
            width: DATE_PICKER_WIDTH,
            inset_padding: None,
        }
    }

    /// How far the dialog is held off the window's edges, over the date picker theme's and
    /// [`DATE_PICKER_INSET_PADDING`] (milestone 866).
    #[must_use]
    pub fn inset_padding(mut self, padding: Insets) -> Self {
        self.inset_padding = Some(padding);
        self
    }

    /// The picker as a modal dialog over `body`.
    ///
    /// ```
    /// use frus_widgets::{CalendarDate, DatePickerDialog, DatePickerModel, Text};
    /// let model = DatePickerModel::single(None, CalendarDate::new(2020, 1, 1), CalendarDate::new(2030, 12, 31));
    /// let _screen = DatePickerDialog::<()>::new(Some(&model), |_| ()).body(Text::new("Page"));
    /// ```
    pub fn body(self, body: impl Widget<Msg> + 'static) -> crate::Dialog<Msg> {
        let mut dialog = crate::Dialog::new(self.open)
            .min_width(self.width)
            .max_width(self.width);
        dialog = match self.inset_padding {
            Some(padding) => dialog.inset_padding(padding),
            None => dialog.inset_fallback(themed_inset),
        };
        if let Some(dismiss) = self.dismiss.clone() {
            dialog = dialog.on_dismiss(dismiss);
        }
        if let Some(panel) = self.children.into_iter().next() {
            dialog = dialog.child(panel);
        }
        dialog.body(body)
    }
}

/// The panel: heading, headline, body (calendar, years or fields), actions.
fn panel<Msg: Clone + 'static>(
    model: &DatePickerModel,
    on: &std::rc::Rc<dyn Fn(DatePickerEvent) -> Msg>,
    theme: &Theme,
) -> Flex<Msg> {
    let t = theme.widgets.date_picker_dialog;
    let l10n = crate::localizations::of();
    let input = model.mode == DatePickerMode::Input;
    let help = if input {
        l10n.date_input_title()
    } else if model.range {
        l10n.date_range_picker_title()
    } else {
        l10n.date_picker_title()
    };
    let help_style = t.help_style.unwrap_or(theme.text.label_large);
    let mut headline_style = t.headline_style.unwrap_or(if model.range {
        theme.text.headline_small
    } else {
        theme.text.headline_large
    });
    if headline_style.color.is_none() {
        headline_style.color = Some(theme.scheme.on_surface_variant);
    }
    let say = |d: CalendarDate| l10n.medium_date(d.weekday(), d.month, d.day);
    // A range's ends without their weekdays, as the language writes a day of a month:
    // "Nov 3", "3 nov.", "11月3日".
    let short = |d: CalendarDate| l10n.short_month_day(d.month, d.day);
    let headline = match (model.range, model.selected, model.end) {
        (false, Some(d), _) => say(d),
        (false, None, _) => help.to_string(),
        (true, s, e) => format!(
            "{} – {}",
            s.map(short)
                .unwrap_or_else(|| l10n.start_label().to_string()),
            e.map(short).unwrap_or_else(|| l10n.end_label().to_string())
        ),
    };
    let toggle = crate::IconButton::new(if input {
        crate::icons::Icons::CALENDAR_TODAY
    } else {
        crate::icons::Icons::EDIT
    })
    .label(if input {
        l10n.calendar_mode_label()
    } else {
        l10n.input_mode_label()
    })
    .on_press(on(DatePickerEvent::ToggleMode));
    let header = Flex::column()
        .padding_each(16.0, 12.0, 12.0, 24.0)
        .gap(if model.range { 8.0 } else { 36.0 })
        .child(Text::styled(help, help_style).color(theme.scheme.on_surface_variant))
        .child(
            Flex::row()
                .align(Align::Center)
                .child(
                    Flex::row()
                        .flex(1.0)
                        .child(Text::styled(headline, headline_style)),
                )
                .child(toggle),
        );
    // As wide as the dialog: 360 where the window has room, the room where it has not
    // (milestone 868).
    let mut col = Flex::column().child(header).child(crate::Divider::new());
    col = if input {
        col.child(input_body(model, on, theme))
    } else if model.years {
        col.child(controls(model, on, theme))
            .child(year_grid(model, on))
    } else {
        col.child(controls(model, on, theme))
            .child(calendar(model, on, theme))
    };
    let ok = crate::Button::new(l10n.ok_button_label())
        .variant(crate::button::Variant::Text)
        .on_press(on(DatePickerEvent::Confirm));
    let cancel = crate::Button::new(l10n.cancel_button_label())
        .variant(crate::button::Variant::Text)
        .on_press(on(DatePickerEvent::Cancel));
    col.child(
        Flex::row()
            .justify(Justify::End)
            .gap(8.0)
            .padding_each(8.0, 12.0, 12.0, 12.0)
            .child(cancel)
            .child(ok),
    )
}

/// The month and year button and the two arrows.
fn controls<Msg: Clone + 'static>(
    model: &DatePickerModel,
    on: &std::rc::Rc<dyn Fn(DatePickerEvent) -> Msg>,
    theme: &Theme,
) -> Flex<Msg> {
    let l10n = crate::localizations::of();
    let (y, m) = model.shown;
    let label = l10n.month_year(m, y);
    let years = crate::Button::new(label)
        .variant(crate::button::Variant::Text)
        .icon(crate::Icon::new(if model.years {
            crate::icons::Icons::ARROW_DROP_UP
        } else {
            crate::icons::Icons::ARROW_DROP_DOWN
        }))
        .icon_alignment(crate::IconAlignment::End)
        .on_press(on(DatePickerEvent::ToggleYears));
    let shown = CalendarDate::new(y, m, 1);
    let can_back = shown > CalendarDate::new(model.first.year, model.first.month, 1);
    let can_fwd = shown < CalendarDate::new(model.last.year, model.last.month, 1);
    let mut back = crate::IconButton::new(crate::icons::Icons::CHEVRON_LEFT)
        .label(l10n.previous_month_label());
    if can_back {
        back = back.on_press(on(DatePickerEvent::ShiftMonth(-1)));
    }
    let mut fwd =
        crate::IconButton::new(crate::icons::Icons::CHEVRON_RIGHT).label(l10n.next_month_label());
    if can_fwd {
        fwd = fwd.on_press(on(DatePickerEvent::ShiftMonth(1)));
    }
    let _ = theme;
    let mut row = Flex::row()
        .align(Align::Center)
        .padding_each(4.0, 12.0, 0.0, 12.0)
        .child(years)
        .child(Flex::row().flex(1.0));
    if !model.years {
        row = row.child(back).child(fwd);
    }
    row
}

/// The weekday initials and the days, with the keyboard bound to the cursor.
fn calendar<Msg: Clone + 'static>(
    model: &DatePickerModel,
    on: &std::rc::Rc<dyn Fn(DatePickerEvent) -> Msg>,
    theme: &Theme,
) -> Box<dyn Widget<Msg>> {
    let l10n = crate::localizations::of();
    let first = l10n.first_day_of_week_index() % 7;
    let initials = l10n.narrow_weekdays();
    let min = theme
        .widgets
        .date_picker_dialog
        .min_day_width
        .unwrap_or(DATE_PICKER_MIN_DAY_WIDTH);
    let mut heads = Flex::row();
    for column in 0..7 {
        heads = heads.child(HeadCell {
            min,
            children: vec![Box::new(
                crate::Container::new()
                    .height(ROW)
                    .alignment(frus_core::Alignment::CENTER)
                    .child(
                        Text::styled(initials[(first + column) % 7], theme.text.body_large)
                            .color(theme.scheme.on_surface),
                    ),
            )],
        });
    }
    let mut grid = Flex::column().child(heads);
    let cells = month_cells(model);
    let (year, month) = model.shown;
    for week in cells.chunks(7) {
        let mut row = Flex::row();
        for look in week {
            let date = CalendarDate::new(year, month, look.day.max(1));
            let message =
                (look.day > 0 && !look.disabled).then(|| on(DatePickerEvent::Select(date)));
            row = row.child(DayCell {
                look: *look,
                message,
                min,
            });
        }
        grid = grid.child(row);
    }
    // Six rows always, so the dialog keeps its height from month to month.
    for _ in cells.len().div_ceil(7)..6 {
        grid = grid.child(crate::Container::<Msg>::new().height(ROW));
    }
    let rtl = theme.direction.is_rtl();
    let (back, fwd) = if rtl { (1, -1) } else { (-1, 1) };
    // The grid gives way with its columns where the panel is narrower than its 360.
    let grid = grid.padding_each(0.0, 12.0, 0.0, 12.0).shrink(1.0);
    let keys = crate::CallbackShortcuts::new(crate::Focus::new(grid))
        .bind(
            KeyStroke::new(ShortcutKey::Left),
            on(DatePickerEvent::MoveCursor(back)),
        )
        .bind(
            KeyStroke::new(ShortcutKey::Right),
            on(DatePickerEvent::MoveCursor(fwd)),
        )
        .bind(
            KeyStroke::new(ShortcutKey::Up),
            on(DatePickerEvent::MoveCursor(-7)),
        )
        .bind(
            KeyStroke::new(ShortcutKey::Down),
            on(DatePickerEvent::MoveCursor(7)),
        )
        .bind(
            KeyStroke::new(ShortcutKey::PageUp),
            on(DatePickerEvent::MoveCursorMonths(-1)),
        )
        .bind(
            KeyStroke::new(ShortcutKey::PageDown),
            on(DatePickerEvent::MoveCursorMonths(1)),
        )
        .bind(
            KeyStroke::new(ShortcutKey::Home),
            on(DatePickerEvent::CursorToWeekEdge(false)),
        )
        .bind(
            KeyStroke::new(ShortcutKey::End),
            on(DatePickerEvent::CursorToWeekEdge(true)),
        )
        .bind(
            KeyStroke::new(ShortcutKey::Enter),
            on(DatePickerEvent::SelectCursor),
        )
        .bind(
            KeyStroke::new(ShortcutKey::Space),
            on(DatePickerEvent::SelectCursor),
        )
        .bind(
            KeyStroke::new(ShortcutKey::Escape),
            on(DatePickerEvent::Cancel),
        );
    Box::new(keys)
}

/// The list of years, three to a row, the shown one picked.
fn year_grid<Msg: Clone + 'static>(
    model: &DatePickerModel,
    on: &std::rc::Rc<dyn Fn(DatePickerEvent) -> Msg>,
) -> Box<dyn Widget<Msg>> {
    let years: Vec<i32> = (model.first.year..=model.last.year).collect();
    let mut rows: Vec<Box<dyn Widget<Msg>>> = Vec::new();
    for row_years in years.chunks(3) {
        let mut row = Flex::row();
        for &year in row_years {
            row = row.child(YearCell {
                year,
                selected: year == model.shown.0,
                current: year == model.today.year,
                message: Some(on(DatePickerEvent::PickYear(year))),
                fill: false,
            });
        }
        rows.push(Box::new(row));
    }
    // Opened on the shown year, which the rows ask the list to keep in view.
    let keep = years
        .iter()
        .position(|y| *y == model.shown.0)
        .map(|i| (model.shown.0, i / 3));
    let col = YearRows {
        padding: 24.0,
        keep,
        children: rows,
    };
    let list = crate::SingleChildScrollView::new()
        .height(7.0 * ROW)
        .child(col);
    Box::new(list)
}

/// What a [`YearPicker`] was told, until it is laid out.
struct YearParts<Msg> {
    first: CalendarDate,
    last: CalendarDate,
    selected: Option<CalendarDate>,
    current: Option<CalendarDate>,
    on_changed: Option<std::rc::Rc<dyn Fn(CalendarDate) -> Msg>>,
}

/// **A scrolling grid of years to pick one from** (milestone 1002), three to a row: the
/// list of years a [`DatePickerDialog`] opens, on its own.
///
/// ```
/// use frus_widgets::{CalendarDate, YearPicker};
///
/// #[derive(Clone)]
/// enum Msg { Year(CalendarDate) }
/// let _years: YearPicker<Msg> = YearPicker::new(
///     CalendarDate::new(1990, 1, 1),
///     CalendarDate::new(2040, 12, 31),
///     Some(CalendarDate::new(2026, 8, 17)),
/// )
/// .on_changed(Msg::Year);
/// ```
///
/// It opens with the selected year in the middle, and the current year is ringed. A tap
/// sends the first of the selected date's month in the year tapped (January without a
/// selected date), moved into the range when that month falls outside it. A range of
/// fewer than 18 years is padded on either side with years that cannot be picked, so the
/// grid still fills its room. A divider runs above and below, and the grid takes the
/// height its parent gives it.
pub struct YearPicker<Msg = crate::callback::Callback> {
    inner: crate::lazy::Lazy<YearParts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> YearPicker<Msg> {
    /// The years from `first`'s to `last`'s, `selected`'s year chosen when there is one.
    pub fn new(first: CalendarDate, last: CalendarDate, selected: Option<CalendarDate>) -> Self {
        Self {
            inner: crate::lazy::Lazy::new(
                YearParts {
                    first,
                    last: last.max(first),
                    selected,
                    current: None,
                    on_changed: None,
                },
                build_year_picker,
            ),
        }
    }

    /// What picking a year sends, made from the date it picks. Without it the years show
    /// and none can be picked.
    pub fn on_changed<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_changed: impl Fn(CalendarDate) -> R + 'static,
    ) -> Self {
        self.inner.parts_mut().on_changed =
            Some(std::rc::Rc::new(crate::callback::handler1(on_changed)));
        self
    }

    /// The date whose year is ringed as the current one. Today by default.
    pub fn current_date(mut self, date: CalendarDate) -> Self {
        self.inner.parts_mut().current = Some(date);
        self
    }
}

crate::composite::composite_widget!(YearPicker);

/// The date a tap on `year` picks (`calendar_date_picker.dart:1556-1570`): the selected
/// month's first, moved to the first or last month of the range when it falls outside.
fn year_pick(year: i32, first: CalendarDate, last: CalendarDate, month: u32) -> CalendarDate {
    let date = CalendarDate::new(year, month, 1);
    if date < CalendarDate::new(first.year, first.month, 1) {
        CalendarDate::new(year, first.month, 1)
    } else if date > last {
        CalendarDate::new(year, last.month, 1)
    } else {
        date
    }
}

fn build_year_picker<Msg: Clone + 'static>(parts: YearParts<Msg>) -> Box<dyn Widget<Msg>> {
    let (first, last) = (parts.first, parts.last);
    let count = last.year - first.year + 1;
    let shown = count.max(YEAR_MIN_SHOWN);
    let before = if count < YEAR_MIN_SHOWN {
        (YEAR_MIN_SHOWN - count) / 2
    } else {
        0
    };
    let current = parts.current.unwrap_or_else(CalendarDate::today).year;
    let month = parts.selected.map_or(1, |d| d.month);
    let years: Vec<i32> = (0..shown).map(|i| first.year + i - before).collect();
    let mut rows: Vec<Box<dyn Widget<Msg>>> = Vec::new();
    for row_years in years.chunks(YEAR_COLUMNS) {
        let mut row = Flex::row().gap(YEAR_SPACING);
        for &year in row_years {
            let in_range = (first.year..=last.year).contains(&year);
            row = row.child(YearCell {
                year,
                selected: parts.selected.map(|d| d.year) == Some(year),
                current: year == current,
                message: parts
                    .on_changed
                    .as_ref()
                    .filter(|_| in_range)
                    .map(|make| make(year_pick(year, first, last, month))),
                fill: true,
            });
        }
        rows.push(Box::new(row));
    }
    let selected = parts.selected.map(|d| d.year);
    let keep = selected.and_then(|year| {
        years
            .iter()
            .position(|y| *y == year)
            .map(|i| (year, i / YEAR_COLUMNS))
    });
    let grid = YearRows {
        padding: YEAR_PADDING,
        keep,
        children: rows,
    };
    Box::new(
        Flex::column()
            .flex(1.0)
            .align(Align::Stretch)
            .child(crate::Divider::new())
            .child(crate::SingleChildScrollView::new().flex(1.0).child(grid))
            .child(crate::Divider::new()),
    )
}

/// The text field, or a range's two.
fn input_body<Msg: Clone + 'static>(
    model: &DatePickerModel,
    on: &std::rc::Rc<dyn Fn(DatePickerEvent) -> Msg>,
    theme: &Theme,
) -> Flex<Msg> {
    let l10n = crate::localizations::of();
    let _ = theme;
    let field =
        |value: &str, label: &str, error: &Option<String>, make: fn(String) -> DatePickerEvent| {
            let on = on.clone();
            let mut f = crate::TextField::new(value.to_string())
                .outlined()
                .label(label.to_string())
                .helper(l10n.date_input_pattern().to_string())
                .on_input(move |text| on(make(text)));
            if let Some(e) = error {
                f = f.error(e.clone());
            }
            f
        };
    let mut col = Flex::column().gap(16.0).padding_each(16.0, 24.0, 8.0, 24.0);
    if model.range {
        col = col
            .child(field(
                &model.input,
                l10n.start_label(),
                &model.error,
                DatePickerEvent::Input,
            ))
            .child(field(
                &model.input_end,
                l10n.end_label(),
                &model.error_end,
                DatePickerEvent::InputEnd,
            ));
    } else {
        col = col.child(field(
            &model.input,
            l10n.date_input_label(),
            &model.error,
            DatePickerEvent::Input,
        ));
    }
    col
}

impl<Msg: Clone + 'static> Widget<Msg> for DatePickerDialog<Msg> {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(self.width),
            // The panel is as wide as this, not as its content (milestone 868).
            flex_direction: FlexDirection::Column,
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        if !self.open {
            return;
        }
        let bg = theme
            .widgets
            .date_picker_dialog
            .background
            .unwrap_or(theme.scheme.surface_container_high);
        scene.draw_rect(
            bounds,
            bg.fade(status.opacity),
            28.0,
            0.0,
            Color::TRANSPARENT,
        );
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> CalendarDate {
        CalendarDate::new(y, m, day)
    }

    #[test]
    fn days_round_trip_and_weekdays_are_right() {
        for days in [-1_000_000i64, -1, 0, 1, 365, 10_957, 20_000, 2_000_000] {
            assert_eq!(CalendarDate::from_days(days).to_days(), days);
        }
        assert_eq!(d(1970, 1, 1).to_days(), 0);
        assert_eq!(d(2000, 3, 1).weekday(), 3); // a Wednesday
        assert_eq!(d(2026, 11, 8).weekday(), 0); // a Sunday
        assert_eq!(d(1900, 1, 1).weekday(), 1); // a Monday
    }

    #[test]
    fn leap_years_follow_the_gregorian_rule() {
        assert!(is_leap_year(2024));
        assert!(is_leap_year(2000));
        assert!(!is_leap_year(1900));
        assert!(!is_leap_year(2100));
        assert_eq!(d(2024, 2, 28).add_days(1), d(2024, 2, 29));
        assert_eq!(d(2023, 2, 28).add_days(1), d(2023, 3, 1));
        assert_eq!(d(2100, 2, 28).add_days(1), d(2100, 3, 1));
        // A month on from the 31st of January is the end of February.
        assert_eq!(d(2024, 1, 31).add_months(1), d(2024, 2, 29));
        assert_eq!(d(2023, 1, 31).add_months(1), d(2023, 2, 28));
        assert_eq!(d(2024, 3, 15).add_months(-3), d(2023, 12, 15));
        assert!(!CalendarDate::is_valid(2023, 2, 29));
    }

    #[test]
    fn the_week_starts_where_the_reader_s_does() {
        // 1 March 2026 is a Sunday.
        assert_eq!(month_lead_cells(2026, 3, 0), 0);
        assert_eq!(month_lead_cells(2026, 3, 1), 6);
        assert_eq!(month_lead_cells(2026, 3, 6), 1); // weeks from Saturday
                                                     // And the grid built for a Monday-first reader puts the 1st in the last column.
        struct Fr;
        impl crate::Localizations for Fr {
            fn first_day_of_week_index(&self) -> usize {
                1
            }
        }
        crate::localizations::scope(std::rc::Rc::new(Fr), || {
            let model =
                DatePickerModel::single(Some(d(2026, 3, 10)), d(2026, 1, 1), d(2026, 12, 31));
            let cells = month_cells(&model);
            assert_eq!(cells.iter().position(|c| c.day == 1), Some(6));
            // Home goes back to Monday the 9th, End on to Sunday the 15th.
            let mut m = model.clone();
            m.update(DatePickerEvent::CursorToWeekEdge(false));
            assert_eq!(m.cursor, d(2026, 3, 9));
            m.update(DatePickerEvent::CursorToWeekEdge(true));
            assert_eq!(m.cursor, d(2026, 3, 15));
        });
    }

    #[test]
    fn a_range_is_picked_start_then_end() {
        let mut m = DatePickerModel::range(None, None, d(2026, 1, 1), d(2026, 12, 31));
        m.update(DatePickerEvent::Select(d(2026, 5, 10)));
        assert_eq!((m.selected, m.end), (Some(d(2026, 5, 10)), None));
        // An earlier day starts again.
        m.update(DatePickerEvent::Select(d(2026, 5, 2)));
        assert_eq!((m.selected, m.end), (Some(d(2026, 5, 2)), None));
        m.update(DatePickerEvent::Select(d(2026, 5, 20)));
        assert_eq!(
            (m.selected, m.end),
            (Some(d(2026, 5, 2)), Some(d(2026, 5, 20)))
        );
        // A third tap starts a new range.
        m.update(DatePickerEvent::Select(d(2026, 6, 1)));
        assert_eq!((m.selected, m.end), (Some(d(2026, 6, 1)), None));
        m.update(DatePickerEvent::Select(d(2026, 6, 3)));
        // The band covers the days between, and half of each end.
        m.shown = (2026, 6);
        let cells = month_cells(&m);
        let day = |n: u32| *cells.iter().find(|c| c.day == n).unwrap();
        assert_eq!(day(1).band, (false, true));
        assert_eq!(day(2).band, (true, true));
        assert_eq!(day(3).band, (true, false));
        assert!(day(1).selected && day(3).selected && !day(2).selected);
        assert_eq!(
            m.update(DatePickerEvent::Confirm),
            Some(DatePickerOutcome::PickedRange(d(2026, 6, 1), d(2026, 6, 3)))
        );
    }

    #[test]
    fn days_outside_the_bounds_cannot_be_picked() {
        let mut m =
            DatePickerModel::single(None, d(2026, 3, 5), d(2026, 3, 20)).with_today(d(2026, 3, 1));
        m.update(DatePickerEvent::Select(d(2026, 3, 4)));
        assert_eq!(m.selected, None);
        let cells = month_cells(&m);
        assert!(cells.iter().find(|c| c.day == 4).unwrap().disabled);
        assert!(!cells.iter().find(|c| c.day == 5).unwrap().disabled);
        // The month cannot be moved past the bounds.
        m.update(DatePickerEvent::ShiftMonth(-1));
        assert_eq!(m.shown, (2026, 3));
        // Nor can the cursor.
        m.cursor = d(2026, 3, 19);
        m.update(DatePickerEvent::MoveCursor(7));
        assert_eq!(m.cursor, d(2026, 3, 20));
        assert_eq!(
            m.update(DatePickerEvent::Confirm),
            None,
            "nothing picked yet"
        );
    }

    #[test]
    fn the_keyboard_moves_the_cursor_and_picks() {
        let mut m = DatePickerModel::single(Some(d(2026, 1, 30)), d(2020, 1, 1), d(2030, 12, 31));
        m.update(DatePickerEvent::MoveCursor(3));
        assert_eq!(m.cursor, d(2026, 2, 2));
        assert_eq!(m.shown, (2026, 2), "the month follows the cursor");
        assert!(m.cursor_shown);
        m.update(DatePickerEvent::MoveCursorMonths(1));
        assert_eq!(m.cursor, d(2026, 3, 2));
        m.update(DatePickerEvent::SelectCursor);
        assert_eq!(
            m.update(DatePickerEvent::Confirm),
            Some(DatePickerOutcome::Picked(d(2026, 3, 2)))
        );
    }

    #[test]
    fn a_year_from_the_list_shows_that_year() {
        let mut m = DatePickerModel::single(Some(d(2026, 8, 17)), d(2000, 1, 1), d(2040, 12, 31));
        m.update(DatePickerEvent::ToggleYears);
        assert!(m.years);
        m.update(DatePickerEvent::PickYear(2031));
        assert_eq!((m.shown, m.years), ((2031, 8), false));
    }

    #[test]
    fn typed_dates_are_read_in_the_locale_s_order_and_checked() {
        let mut m = DatePickerModel::single(None, d(2000, 1, 1), d(2030, 12, 31)).input_mode();
        m.update(DatePickerEvent::Input("13/45/2026".into()));
        assert_eq!(m.update(DatePickerEvent::Confirm), None);
        assert_eq!(m.error.as_deref(), Some("Invalid format."));
        m.update(DatePickerEvent::Input("02/29/2031".into()));
        assert_eq!(m.update(DatePickerEvent::Confirm), None);
        m.update(DatePickerEvent::Input("12/24/2035".into()));
        m.update(DatePickerEvent::Confirm);
        assert_eq!(m.error.as_deref(), Some("Out of range."));
        m.update(DatePickerEvent::Input("02/29/2028".into()));
        assert_eq!(
            m.update(DatePickerEvent::Confirm),
            Some(DatePickerOutcome::Picked(d(2028, 2, 29)))
        );
        // Day first where the reader writes it so.
        assert_eq!(parse_date("29/02/2028", "jj/mm/aaaa"), Some(d(2028, 2, 29)));
        assert_eq!(
            parse_date("29/02/28", "dd/mm/yyyy"),
            None,
            "four-figure years"
        );
        // Switching back to the calendar shows what was typed.
        let mut m = DatePickerModel::single(None, d(2000, 1, 1), d(2030, 12, 31)).input_mode();
        m.update(DatePickerEvent::Input("07/04/2027".into()));
        m.update(DatePickerEvent::ToggleMode);
        assert_eq!(
            (m.mode, m.selected, m.shown),
            (DatePickerMode::Calendar, Some(d(2027, 7, 4)), (2027, 7))
        );
    }

    #[test]
    fn the_headline_follows_the_locale() {
        let l10n = crate::localizations::English;
        use crate::Localizations;
        let date = d(2026, 8, 17);
        assert_eq!(
            l10n.medium_date(date.weekday(), date.month, date.day),
            "Mon, Aug 17"
        );
        let fr = crate::localizations::French;
        assert_eq!(
            fr.medium_date(date.weekday(), date.month, date.day),
            "lun. 17 août"
        );
    }

    fn picker_rect(picker: DatePickerDialog<DatePickerEvent>, theme: &Theme) -> Rect {
        picker_rect_in(picker, theme, 423.0)
    }

    fn picker_rect_in(
        picker: DatePickerDialog<DatePickerEvent>,
        theme: &Theme,
        width: f32,
    ) -> Rect {
        let dialog = picker.body(crate::Container::new());
        let ui = crate::build_ui(
            &dialog,
            frus_core::Size::new(width, 900.0),
            &crate::Runtime::default(),
            theme,
        );
        ui.semantics()
            .iter()
            .find(|(_, _, s)| s.role == frus_core::Role::Dialog)
            .map(|(_, rect, _)| *rect)
            .expect("the picker is open")
    }

    /// **The calendar fits a phone** (milestone 866): held sixteen off the sides, not a
    /// dialog's forty, the 360-wide picker fits a window 423 wide whole; the theme and the
    /// picker can say otherwise.
    #[test]
    fn the_picker_fits_a_phone_and_its_inset_is_themeable() {
        let model = DatePickerModel::single(Some(d(2026, 3, 10)), d(2026, 1, 1), d(2026, 12, 31));
        let picker = || DatePickerDialog::new(Some(&model), |e: DatePickerEvent| e);
        let rect = picker_rect(picker(), &Theme::default());
        assert_eq!(rect.width, DATE_PICKER_WIDTH, "{rect:?}");
        assert!(
            rect.x >= DATE_PICKER_INSET_PADDING.left
                && rect.x + rect.width <= 423.0 - DATE_PICKER_INSET_PADDING.right,
            "{rect:?}"
        );
        // On a window 400 wide the inset decides: held 40 off the sides the room would be
        // 320 and the picker clamped to it; held 16 off, 368 is room enough for all 360.
        let rect = picker_rect_in(picker(), &Theme::default(), 400.0);
        assert_eq!((rect.x, rect.width), (20.0, DATE_PICKER_WIDTH), "{rect:?}");
        // A theme's inset that leaves no room squeezes it to the room there is.
        let mut theme = Theme::default();
        theme.widgets.date_picker_dialog.inset_padding = Some(Insets::symmetric(60.0, 24.0));
        let rect = picker_rect(picker(), &theme);
        assert_eq!((rect.x, rect.width), (60.0, 423.0 - 120.0), "{rect:?}");
        // The picker's own word beats the theme's.
        let rect = picker_rect(picker().inset_padding(Insets::symmetric(0.0, 0.0)), &theme);
        assert_eq!(rect.width, DATE_PICKER_WIDTH, "{rect:?}");
        assert_eq!(rect.x, (423.0 - DATE_PICKER_WIDTH) * 0.5, "{rect:?}");
    }

    /// The picker's dialog and what it announces, on a window `width` wide.
    fn picker_nodes(
        model: &DatePickerModel,
        theme: &Theme,
        width: f32,
    ) -> (Rect, Vec<(Rect, Option<String>)>) {
        let dialog = DatePickerDialog::new(Some(model), |e: DatePickerEvent| e)
            .body(crate::Container::new());
        let ui = crate::build_ui(
            &dialog,
            frus_core::Size::new(width, 900.0),
            &crate::Runtime::default(),
            theme,
        );
        let sem = ui.semantics();
        let panel = sem
            .iter()
            .find(|(_, _, s)| s.role == frus_core::Role::Dialog)
            .map(|(_, rect, _)| *rect)
            .expect("the picker is open");
        let nodes = sem
            .iter()
            .filter(|(_, r, s)| s.role != frus_core::Role::Dialog && r.width > 0.0)
            .map(|(_, r, s)| (*r, s.label.clone()))
            .collect();
        (panel, nodes)
    }

    fn day_rect(nodes: &[(Rect, Option<String>)], day: &str) -> Rect {
        nodes
            .iter()
            .find(|(_, l)| l.as_deref() == Some(day))
            .map(|(r, _)| *r)
            .unwrap_or_else(|| panic!("no day {day}: {nodes:?}"))
    }

    /// Everything the picker shows lies across inside its panel.
    fn assert_inside(panel: Rect, nodes: &[(Rect, Option<String>)], what: &str) {
        for (r, label) in nodes {
            assert!(
                r.x >= panel.x - 0.5 && r.x + r.width <= panel.x + panel.width + 0.5,
                "{what}: {label:?} at {r:?} spills out of the panel {panel:?}"
            );
        }
    }

    /// **The calendar shrinks to a narrow window** (milestone 868): on a window 320 or 360
    /// wide the picker is held 16 off the sides, its seven columns share the room, and the
    /// month, the arrows, the days and the buttons all lie inside it. Where the window has
    /// room the columns stay 48.
    #[test]
    fn the_calendar_shrinks_to_a_narrow_window() {
        // September: the longest month name, thirty days over five weeks.
        let model = DatePickerModel::single(Some(d(2026, 9, 30)), d(2020, 1, 1), d(2030, 12, 31));
        let theme = Theme::default();
        for width in [320.0, 360.0] {
            let (panel, nodes) = picker_nodes(&model, &theme, width);
            let room = width - 32.0;
            assert_eq!((panel.x, panel.width), (16.0, room), "{width}: {panel:?}");
            assert_inside(panel, &nodes, &format!("calendar at {width}"));
            let column = (room - 24.0) / 7.0;
            let (one, two) = (day_rect(&nodes, "1"), day_rect(&nodes, "2"));
            assert!((one.width - column).abs() < 0.5, "{width}: {one:?}");
            assert!(
                (two.x - one.x - column).abs() < 0.5,
                "{width}: {one:?} {two:?}"
            );
        }
        let (panel, nodes) = picker_nodes(&model, &theme, 423.0);
        assert_eq!(panel.width, DATE_PICKER_WIDTH, "{panel:?}");
        assert_eq!(day_rect(&nodes, "1").width, COLUMN);

        // The list of years and the typed date fit too.
        let mut years = model.clone();
        years.years = true;
        let (panel, nodes) = picker_nodes(&years, &theme, 320.0);
        assert_inside(panel, &nodes, "years at 320");
        let (panel, nodes) = picker_nodes(&model.clone().input_mode(), &theme, 320.0);
        assert_inside(panel, &nodes, "input at 320");

        // The floor is the theme's to move: at 48 the columns no longer shrink.
        let mut wide = Theme::default();
        wide.widgets.date_picker_dialog.min_day_width = Some(COLUMN);
        let (_, nodes) = picker_nodes(&model, &wide, 320.0);
        assert_eq!(day_rect(&nodes, "1").width, COLUMN);
        // And the default floor holds below 280.
        let (_, nodes) = picker_nodes(&model, &theme, 240.0);
        assert_eq!(day_rect(&nodes, "1").width, DATE_PICKER_MIN_DAY_WIDTH);

        // Docked in a page, out of any dialog, the panel is its own 360 wide: the columns
        // keep their 48 and do not hug the figures.
        let docked = DatePickerDialog::new(Some(&model), |e: DatePickerEvent| e);
        let ui = crate::build_ui(
            &crate::Flex::column().child(docked),
            frus_core::Size::new(600.0, 900.0),
            &crate::Runtime::default(),
            &theme,
        );
        let one = ui
            .semantics()
            .iter()
            .find(|(_, _, s)| s.label.as_deref() == Some("1"))
            .map(|(_, r, _)| *r)
            .expect("day 1");
        assert_eq!(one.width, COLUMN, "{one:?}");
    }

    #[derive(Clone, Debug, PartialEq)]
    enum YearMsg {
        Year(CalendarDate),
    }

    /// A year picker in a 360 by 400 column.
    fn year_frame(picker: YearPicker<YearMsg>, runtime: &crate::Runtime) -> crate::Ui<YearMsg> {
        let root = Flex::column().width(360.0).height(400.0).child(picker);
        crate::build_ui(
            &root,
            frus_core::Size::new(360.0, 400.0),
            runtime,
            &Theme::light(),
        )
    }

    /// Each year's box and whether it can be picked, in reading order.
    fn year_boxes(ui: &crate::Ui<YearMsg>) -> Vec<(i32, Rect, bool)> {
        ui.semantics()
            .iter()
            .filter(|(_, _, s)| s.role == frus_core::Role::Button)
            .filter_map(|(_, rect, s)| {
                let year = s.label.as_deref()?.parse().ok()?;
                Some((year, *rect, !s.disabled))
            })
            .collect()
    }

    /// **Three years to a row, 52 points high, 8 apart, inside 16 either side**, between
    /// two dividers.
    #[test]
    fn a_year_picker_lays_three_years_to_a_row() {
        let runtime = crate::Runtime::default();
        let picker = YearPicker::new(d(2000, 1, 1), d(2030, 12, 31), None)
            .current_date(d(2026, 1, 1))
            .on_changed(YearMsg::Year);
        let boxes = year_boxes(&year_frame(picker, &runtime));
        let tile = (360.0 - 32.0 - 16.0) / 3.0;
        let (y0, first, _) = boxes[0];
        let (y1, second, _) = boxes[1];
        let (y3, fourth, _) = boxes[3];
        assert_eq!((y0, y1, y3), (2000, 2001, 2003));
        assert!((first.x - 16.0).abs() < 0.01, "{first:?}");
        assert!((first.width - tile).abs() < 0.01, "{first:?}");
        assert!((second.x - (16.0 + tile + 8.0)).abs() < 0.01, "{second:?}");
        assert_eq!(first.height, 52.0);
        assert!((fourth.y - (first.y + 52.0)).abs() < 0.01, "{fourth:?}");
    }

    /// **A tap picks the selected month's first in that year**, moved into the range at
    /// either end, and January without a selected date.
    #[test]
    fn a_year_picks_the_selected_month_in_range() {
        let (first, last) = (d(2000, 6, 15), d(2030, 3, 10));
        assert_eq!(year_pick(2010, first, last, 8), d(2010, 8, 1));
        assert_eq!(
            year_pick(2000, first, last, 2),
            d(2000, 6, 1),
            "before the range"
        );
        assert_eq!(
            year_pick(2030, first, last, 8),
            d(2030, 3, 1),
            "after the range"
        );
        let picker = YearPicker::new(first, last, None).on_changed(YearMsg::Year);
        let root = Flex::column().width(360.0).height(400.0).child(picker);
        let ui = crate::build_ui(
            &root,
            frus_core::Size::new(360.0, 400.0),
            &crate::Runtime::default(),
            &Theme::light(),
        );
        let (_, rect, _) = year_boxes(&ui)[1];
        let at = Point::new(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
        let hit = ui.hit(at).expect("a year");
        assert_eq!(
            ui.msg_for(hit),
            Some(YearMsg::Year(d(2001, 1, 1))),
            "January, with no date selected"
        );
    }

    /// **A short range is padded to 18 years**, those outside it not to be picked.
    #[test]
    fn a_short_range_is_padded_with_years_out_of_reach() {
        let runtime = crate::Runtime::default();
        let picker =
            YearPicker::new(d(2020, 1, 1), d(2025, 12, 31), None).on_changed(YearMsg::Year);
        let boxes = year_boxes(&year_frame(picker, &runtime));
        assert_eq!(boxes.len(), 18);
        // Six years in range, six out of it on either side.
        assert_eq!(boxes[0].0, 2014);
        assert!(!boxes[0].2);
        assert!(boxes[6].2 && boxes[11].2);
        assert!(!boxes[12].2);
    }

    /// **It opens on the selected year, in the middle of the list**; the first years open at
    /// the start.
    #[test]
    fn a_year_picker_opens_on_the_selected_year() {
        let mut runtime = crate::Runtime::default();
        let picker = || {
            YearPicker::new(d(1900, 1, 1), d(2100, 12, 31), Some(d(2026, 5, 4)))
                .on_changed(YearMsg::Year)
        };
        let regions = year_frame(picker(), &runtime).scroll_regions().to_vec();
        assert_eq!(regions.len(), 1);
        runtime.sync_visible(&regions);
        let offset = runtime.scroll[&regions[0].id].1;
        // 2026 is on row 42; centred in a window of about 400 points, the list is scrolled
        // to within a row of 42 × 52 + 26 − half the window.
        let window = regions[0].viewport.height;
        let expected = 42.0 * 52.0 + 26.0 - window * 0.5;
        assert!(
            (offset - expected).abs() < 52.0,
            "{offset} against {expected}"
        );
        assert!(
            !runtime.scroll_target.contains_key(&regions[0].id),
            "a jump"
        );
    }
}

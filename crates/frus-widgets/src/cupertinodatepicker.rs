// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoDatePicker`]: the iOS wheels for a date (milestone 917) or a time (918).
//!
//! A row of [`CupertinoPicker`] columns — a day, a month and a year in the order the reader's
//! language writes a date, or an hour, a minute and AM/PM, with a date before them if asked —
//! leaning in towards the middle, their bands joined into one, the middle row magnified. The
//! day wheel has the month's days only (milestone 961). A row outside the bounds is grey; the
//! wheel may pass it but never stops on it.

use std::rc::Rc;

use frus_core::{AlignmentDirectional, Color, TextDirection, TextStyle};
use frus_layout::Justify;

use crate::cupertinocolors::CupertinoColors;
use crate::cupertinopicker::{CupertinoPicker, CupertinoPickerDefaultSelectionOverlay};
use crate::cupertinotheme::CupertinoTheme;
use crate::datepickerdialog::{days_in_month, CalendarDate};
use crate::lazy::Lazy;
use crate::localizations::{DatePickerDateOrder, DatePickerDateTimeOrder};
use crate::theme::Theme;
use crate::themebuilder::ThemeBuilder;
use crate::widget::Widget;
use crate::{Aligned, Container, Flex, Keyed, Padding, Text};

/// A row's height in a date picker, as the platform's.
pub const CUPERTINO_DATE_PICKER_ITEM_EXTENT: f32 = 32.0;

/// The narrowest a date picker lays its columns out over, as the platform's: wider than its
/// columns need, they are spread over this much, and the rest is left either side.
pub const CUPERTINO_DATE_PICKER_WIDTH: f32 = 320.0;

/// A date picker's height unless it is given one, as the platform's.
pub const CUPERTINO_DATE_PICKER_HEIGHT: f32 = 216.0;

/// How much larger the middle row is drawn, as the platform's.
pub const CUPERTINO_DATE_PICKER_MAGNIFICATION: f32 = 2.35 / 2.1;

/// How tightly a date picker's rows are packed, as the platform's: less than a plain
/// picker's.
pub const CUPERTINO_DATE_PICKER_SQUEEZE: f32 = 1.25;

/// The room either side of a column's widest row.
const PAD: f32 = 12.0;

/// What a [`CupertinoDatePicker`] shows.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CupertinoDatePickerMode {
    /// A day, a month and a year.
    #[default]
    Date,
    /// A month and a year.
    MonthYear,
    /// An hour and a minute, and AM/PM on a twelve-hour clock.
    Time,
    /// A date (weekday, month and day: "Fri Aug 31", or "Today"), an hour and a minute, and
    /// AM/PM on a twelve-hour clock.
    DateAndTime,
}

/// A date and a time of day to the minute, as a [`CupertinoDatePicker`] shows and reports
/// one.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DateAndTime {
    /// The date.
    pub date: CalendarDate,
    /// The hour, 0 to 23.
    pub hour: u32,
    /// The minute, 0 to 59.
    pub minute: u32,
}

impl DateAndTime {
    /// `date` at `hour`:`minute`, the hour clamped to 0..=23 and the minute to 0..=59.
    pub fn new(date: CalendarDate, hour: u32, minute: u32) -> Self {
        Self {
            date,
            hour: hour.min(23),
            minute: minute.min(59),
        }
    }

    /// Minutes since the calendar's day zero: what bounds are compared in.
    fn minutes(self) -> i64 {
        self.date.to_days() * 1440 + i64::from(self.hour) * 60 + i64::from(self.minute)
    }
}

/// One column of a date picker.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Column {
    Day,
    Month,
    Year,
    /// The date-and-time picker's date: one row a day.
    Date,
    Hour,
    Minute,
    Meridiem,
}

type OnChanged<Msg> = Rc<dyn Fn(CalendarDate) -> Msg>;
type OnDateTimeChanged<Msg> = Rc<dyn Fn(DateAndTime) -> Msg>;

/// The first and last day of a date-and-time picker's date wheel when no bound says
/// otherwise: two centuries, every day a row, short enough for a wheel's offset to stay exact.
const DATE_WHEEL_FROM: CalendarDate = CalendarDate {
    year: 1900,
    month: 1,
    day: 1,
};
const DATE_WHEEL_TO: CalendarDate = CalendarDate {
    year: 2100,
    month: 12,
    day: 31,
};

struct Parts<Msg> {
    mode: CupertinoDatePickerMode,
    value: DateAndTime,
    on_changed: Option<OnChanged<Msg>>,
    on_date_time: Option<OnDateTimeChanged<Msg>>,
    minimum: Option<DateAndTime>,
    maximum: Option<DateAndTime>,
    minute_interval: u32,
    use_24h: bool,
    today: Option<CalendarDate>,
    minimum_year: i32,
    maximum_year: Option<i32>,
    show_day_of_week: bool,
    order: Option<DatePickerDateOrder>,
    background: Option<Color>,
    item_extent: f32,
    height: f32,
}

/// **The iOS wheels for a date**: a day, a month and a year, side by side.
///
/// ```
/// use frus_widgets::{CalendarDate, CupertinoDatePicker};
///
/// #[derive(Clone)]
/// enum Msg { Birthday(CalendarDate) }
///
/// let birthday = CalendarDate::new(1990, 6, 15);
/// let _picker: CupertinoDatePicker<Msg> = CupertinoDatePicker::new(birthday)
///     .maximum_date(CalendarDate::new(2026, 12, 31))
///     .on_changed(Msg::Birthday);
/// ```
///
/// - The columns follow the reader's language: month, day, year in English, day, month,
///   year in French, year, month, day in Japanese
///   ([`Localizations::date_picker_date_order`](crate::Localizations)); `date_order` sets it.
/// - The columns lean in towards the middle, share one band, and draw their middle row a
///   little larger; the day and month wheels go round, the year wheel does not.
/// - The day wheel has the month's days and no more: 28 or 29 rows in February, 30 or 31
///   in the others, the 1st coming after the last.
/// - It is **controlled**: it shows the date it is given and sends [`on_changed`] with each
///   valid date a wheel reaches. A date outside [`minimum_date`] and [`maximum_date`] is
///   drawn grey, is passed without a message, and is never rested on: the wheel settles on
///   the nearest valid row. Turning the month or the year to one the day does not fit sends
///   the date with the day brought within it (the 31st of January becomes the 28th of
///   February), and the day wheel shows it.
///
/// [`on_changed`]: Self::on_changed
/// [`minimum_date`]: Self::minimum_date
/// [`maximum_date`]: Self::maximum_date
pub struct CupertinoDatePicker<Msg = crate::callback::Callback> {
    inner: Lazy<Parts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoDatePicker<Msg> {
    /// A picker showing `date`.
    pub fn new(date: CalendarDate) -> Self {
        Self {
            inner: Lazy::new(
                Parts {
                    mode: CupertinoDatePickerMode::Date,
                    value: DateAndTime::new(date, 0, 0),
                    on_changed: None,
                    on_date_time: None,
                    minimum: None,
                    maximum: None,
                    minute_interval: 1,
                    use_24h: false,
                    today: None,
                    minimum_year: 1,
                    maximum_year: None,
                    show_day_of_week: false,
                    order: None,
                    background: None,
                    item_extent: CUPERTINO_DATE_PICKER_ITEM_EXTENT,
                    height: CUPERTINO_DATE_PICKER_HEIGHT,
                },
                assemble::<Msg>,
            ),
        }
    }

    fn p(&mut self) -> &mut Parts<Msg> {
        self.inner.parts_mut()
    }

    /// What it shows: a date, a month and a year, a time, or a date and a time.
    #[must_use]
    pub fn mode(mut self, mode: CupertinoDatePickerMode) -> Self {
        self.p().mode = mode;
        self
    }

    /// The time of day it shows, in the time modes. Midnight by default.
    #[must_use]
    pub fn time(mut self, hour: u32, minute: u32) -> Self {
        let date = self.p().value.date;
        self.p().value = DateAndTime::new(date, hour, minute);
        self
    }

    /// What to send with each valid date and time a wheel reaches, in any mode. Set, it is
    /// sent in place of [`on_changed`](Self::on_changed).
    #[must_use]
    pub fn on_date_time_changed<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        message: impl Fn(DateAndTime) -> R + 'static,
    ) -> Self {
        let message = crate::callback::handler1(message);
        self.p().on_date_time = Some(Rc::new(message));
        self
    }

    /// The earliest date and time it lets rest, in the time modes to the minute.
    #[must_use]
    pub fn minimum_date_time(mut self, at: DateAndTime) -> Self {
        self.p().minimum = Some(at);
        self
    }

    /// The latest date and time it lets rest.
    #[must_use]
    pub fn maximum_date_time(mut self, at: DateAndTime) -> Self {
        self.p().maximum = Some(at);
        self
    }

    /// The minute wheel's step, a divisor of 60: 15 shows 00, 15, 30 and 45. 1 by default; a
    /// step that does not divide 60 is taken as 1.
    #[must_use]
    pub fn minute_interval(mut self, minutes: u32) -> Self {
        debug_assert!(
            minutes > 0 && 60 % minutes == 0,
            "a minute interval divides 60, not {minutes}"
        );
        self.p().minute_interval = if minutes > 0 && 60 % minutes == 0 {
            minutes
        } else {
            1
        };
        self
    }

    /// Tells the time on a twenty-four hour clock, with no AM/PM column. Off by default, as
    /// the platform's picker.
    #[must_use]
    pub fn use_24h_format(mut self, on: bool) -> Self {
        self.p().use_24h = on;
        self
    }

    /// The day the date-and-time picker calls "Today", in place of the device's: for a test,
    /// or a picker in another time zone.
    #[must_use]
    pub fn today(mut self, today: CalendarDate) -> Self {
        self.p().today = Some(today);
        self
    }

    /// What to send with each valid date a wheel reaches.
    #[must_use]
    pub fn on_changed<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        message: impl Fn(CalendarDate) -> R + 'static,
    ) -> Self {
        let message = crate::callback::handler1(message);
        self.p().on_changed = Some(Rc::new(message));
        self
    }

    /// The earliest date it lets rest, from its first minute.
    #[must_use]
    pub fn minimum_date(mut self, date: CalendarDate) -> Self {
        self.p().minimum = Some(DateAndTime::new(date, 0, 0));
        self
    }

    /// The latest date it lets rest, to its last minute.
    #[must_use]
    pub fn maximum_date(mut self, date: CalendarDate) -> Self {
        self.p().maximum = Some(DateAndTime::new(date, 23, 59));
        self
    }

    /// The first year on the year wheel. 1 by default.
    #[must_use]
    pub fn minimum_year(mut self, year: i32) -> Self {
        self.p().minimum_year = year;
        self
    }

    /// The last year on the year wheel. 9999 by default.
    #[must_use]
    pub fn maximum_year(mut self, year: i32) -> Self {
        self.p().maximum_year = Some(year);
        self
    }

    /// Writes the day of the week before each day: "Mon 15".
    #[must_use]
    pub fn show_day_of_week(mut self, show: bool) -> Self {
        self.p().show_day_of_week = show;
        self
    }

    /// The order of the columns, in place of the reader's language's.
    #[must_use]
    pub fn date_order(mut self, order: DatePickerDateOrder) -> Self {
        self.p().order = Some(order);
        self
    }

    /// A fill behind the wheels. Unset, none.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.p().background = Some(color);
        self
    }

    /// A row's height. [`CUPERTINO_DATE_PICKER_ITEM_EXTENT`] by default.
    #[must_use]
    pub fn item_extent(mut self, extent: f32) -> Self {
        self.p().item_extent = extent.max(1.0);
        self
    }

    /// Its height. [`CUPERTINO_DATE_PICKER_HEIGHT`] by default.
    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.p().height = height.max(1.0);
        self
    }
}

crate::composite::composite_widget!(CupertinoDatePicker);

/// What the columns need, resolved against the theme once.
struct Plan<Msg> {
    columns: Vec<Column>,
    widths: Vec<f32>,
    value: DateAndTime,
    on_changed: Option<OnChanged<Msg>>,
    on_date_time: Option<OnDateTimeChanged<Msg>>,
    minimum: Option<DateAndTime>,
    maximum: Option<DateAndTime>,
    minimum_year: i32,
    maximum_year: i32,
    show_day_of_week: bool,
    minute_interval: u32,
    use_24h: bool,
    today: CalendarDate,
    /// The date wheel's first day, and how many days it has.
    date_from: CalendarDate,
    date_count: usize,
    /// Whether the columns are a time's, which the platform lays out a little differently.
    timed: bool,
    background: Option<Color>,
    extent: f32,
    height: f32,
    style: TextStyle,
    valid: Color,
    invalid: Color,
    rtl: bool,
}

fn assemble<Msg: Clone + 'static>(p: Parts<Msg>) -> Box<dyn Widget<Msg>> {
    let p = Rc::new(p);
    Box::new(ThemeBuilder::boxed(move |theme: &Theme| {
        let l = crate::localizations::of();
        let order = p.order.unwrap_or_else(|| l.date_picker_date_order());
        let columns = match p.mode {
            CupertinoDatePickerMode::Date => columns_for(order, false),
            CupertinoDatePickerMode::MonthYear => columns_for(order, true),
            CupertinoDatePickerMode::Time => {
                time_columns_for(l.date_picker_date_time_order(), p.use_24h, false)
            }
            CupertinoDatePickerMode::DateAndTime => {
                time_columns_for(l.date_picker_date_time_order(), p.use_24h, true)
            }
        };
        let style = CupertinoTheme::of(theme)
            .text_theme
            .date_time_picker_text_style;
        let widths = columns
            .iter()
            .map(|&c| column_width(c, &style, p.show_day_of_week))
            .collect();
        let date = p.value.date;
        let date_from = p.minimum.map_or(DATE_WHEEL_FROM.min(date), |b| b.date);
        let date_to = p
            .maximum
            .map_or(DATE_WHEEL_TO.max(date), |b| b.date)
            .max(date_from);
        let plan = Rc::new(Plan {
            columns,
            widths,
            value: p.value,
            on_changed: p.on_changed.clone(),
            on_date_time: p.on_date_time.clone(),
            minimum: p.minimum,
            maximum: p.maximum,
            minimum_year: p.minimum_year,
            maximum_year: p.maximum_year.unwrap_or(9999).max(p.minimum_year),
            show_day_of_week: p.show_day_of_week,
            minute_interval: p.minute_interval,
            use_24h: p.use_24h,
            today: p.today.unwrap_or_else(CalendarDate::today),
            date_from,
            date_count: (date_to.to_days() - date_from.to_days() + 1).max(1) as usize,
            timed: matches!(
                p.mode,
                CupertinoDatePickerMode::Time | CupertinoDatePickerMode::DateAndTime
            ),
            background: p.background,
            extent: p.item_extent,
            height: p.height,
            style,
            valid: style
                .color
                .unwrap_or_else(|| CupertinoColors::LABEL.resolve(theme)),
            invalid: CupertinoColors::INACTIVE_GRAY.resolve(theme),
            rtl: theme.direction == TextDirection::Rtl,
        });
        lay_out(&plan)
    }))
}

/// The columns in `order`; a month and a year only, for `month_year`.
fn columns_for(order: DatePickerDateOrder, month_year: bool) -> Vec<Column> {
    use Column::*;
    use DatePickerDateOrder::*;
    if month_year {
        return match order {
            Ymd | Ydm => vec![Year, Month],
            Dmy | Mdy => vec![Month, Year],
        };
    }
    match order {
        Dmy => vec![Day, Month, Year],
        Mdy => vec![Month, Day, Year],
        Ymd => vec![Year, Month, Day],
        Ydm => vec![Year, Day, Month],
    }
}

/// A time's columns in `order`: the hour and the minute, AM/PM unless the clock is
/// twenty-four hour, and the date before or after them when `with_date`.
fn time_columns_for(order: DatePickerDateTimeOrder, use_24h: bool, with_date: bool) -> Vec<Column> {
    use DatePickerDateTimeOrder::*;
    let mut columns = vec![Column::Hour, Column::Minute];
    if !use_24h {
        match order {
            DateTimeDayPeriod | TimeDayPeriodDate => columns.push(Column::Meridiem),
            DateDayPeriodTime | DayPeriodTimeDate => columns.insert(0, Column::Meridiem),
        }
    }
    if with_date {
        match order {
            TimeDayPeriodDate | DayPeriodTimeDate => columns.push(Column::Date),
            DateTimeDayPeriod | DateDayPeriodTime => columns.insert(0, Column::Date),
        }
    }
    columns
}

/// The widest a column's rows are, as the reference measures it.
fn column_width(column: Column, style: &TextStyle, weekdays: bool) -> f32 {
    let l = crate::localizations::of();
    let resolved = style.resolved();
    let widest = |texts: &mut dyn Iterator<Item = String>| {
        texts
            .map(|t| frus_text::measure_resolved(&t, &resolved).width)
            .fold(0.0_f32, f32::max)
    };
    match column {
        Column::Day => widest(&mut (1..=31).flat_map(|d| {
            let days: Vec<String> = if weekdays {
                (0..7)
                    .map(|w| l.date_picker_day_of_month(d, Some(w)))
                    .collect()
            } else {
                vec![l.date_picker_day_of_month(d, None)]
            };
            days
        })),
        Column::Month => widest(&mut (1..=12).map(|m| l.date_picker_month(m))),
        Column::Year => widest(&mut std::iter::once(l.date_picker_year(2018))),
        Column::Date => widest(&mut (1..=12).map(|m| {
            let date = CalendarDate::new(2018, m, 25);
            l.date_picker_medium_date(date.weekday(), m, 25)
        })),
        Column::Hour => widest(&mut (0..24).map(|h| l.date_picker_hour(h))),
        Column::Minute => widest(&mut (0..60).map(|m| l.date_picker_minute(m))),
        Column::Meridiem => widest(
            &mut [l.ante_meridiem_label(), l.post_meridiem_label()]
                .into_iter()
                .map(str::to_string),
        ),
    }
}

/// The columns, as the reference lays them out: each its widest row and 12 either side,
/// the first and the last growing equally into what is left over, all within at most the
/// picker's own width, centred in the room it is given.
fn lay_out<Msg: Clone + 'static>(plan: &Rc<Plan<Msg>>) -> Box<dyn Widget<Msg>> {
    let needed: f32 = plan.widths.iter().map(|w| w + 2.0 * PAD).sum();
    // A time's columns are given a little more room round them than a date's.
    let round = if plan.timed { 4.0 } else { 2.0 } * PAD;
    let widest = (needed + round).max(CUPERTINO_DATE_PICKER_WIDTH);
    let count = plan.columns.len();
    let mut row = Flex::row().width_fraction(1.0).height(plan.height);
    for (i, (&column, &w)) in plan.columns.iter().zip(&plan.widths).enumerate() {
        let first = i == 0;
        let last = i + 1 == count;
        let wheel = column_picker(plan, column, i, w, first, last);
        let mut slot = Container::new().width(w + 2.0 * PAD).height(plan.height);
        if first || last {
            slot = slot.flex(1.0);
        }
        // The day wheel is as long as the month. A looping wheel keeps its place as an offset
        // whose row depends on the count, so a month of another length gets a new wheel,
        // opened on its day, rather than the old one jumping to whatever row that offset now
        // means.
        row = if column == Column::Day {
            row.child(slot.child(Keyed::new(rows(plan, column), wheel)))
        } else {
            row.child(slot.child(wheel))
        };
    }
    Box::new(
        Flex::row()
            .width_fraction(1.0)
            .height(plan.height)
            .justify(Justify::Center)
            .child(
                Container::new()
                    .max_width(widest)
                    .height(plan.height)
                    .flex(1.0)
                    .child(row),
            ),
    )
}

/// How far column `index` of `count` leans off the picker's axis, as the platform's: a
/// date's columns towards the middle one, a time's outer columns well out.
fn off_axis<Msg>(plan: &Plan<Msg>, index: usize, count: usize) -> f32 {
    let direction = if plan.rtl { -1.0 } else { 1.0 };
    if !plan.timed {
        return (index as f32 - 1.0) * 0.3 * direction;
    }
    const MAXIMUM: f32 = 0.45;
    if index == 0 {
        -MAXIMUM * direction
    } else if index >= 2 || count == 2 {
        MAXIMUM * direction
    } else {
        0.0
    }
}

/// The resting range and the message for a column, given the date it shows.
fn column_picker<Msg: Clone + 'static>(
    plan: &Rc<Plan<Msg>>,
    column: Column,
    index: usize,
    width: f32,
    first: bool,
    last: bool,
) -> CupertinoPicker<Msg> {
    let (count, selected, looping) = wheel_rows(plan, column);
    let built = plan.clone();
    let mut picker = CupertinoPicker::new(count, plan.extent, move |i| {
        row_widget(&built, column, i, width, first, last)
    })
    .centred(false)
    .selected(selected)
    .looping(looping)
    .height(plan.height)
    .squeeze(CUPERTINO_DATE_PICKER_SQUEEZE)
    .magnification(CUPERTINO_DATE_PICKER_MAGNIFICATION)
    .off_axis_fraction(off_axis(plan, index, plan.columns.len()))
    .band(
        CupertinoPickerDefaultSelectionOverlay::new()
            .cap_start_edge(first)
            .cap_end_edge(last),
    );
    if let Some(color) = plan.background {
        picker = picker.background_color(color);
    }
    let (rest_first, rest_last) = resting_rows(plan, column);
    picker = picker.rest_rows(rest_first, rest_last);
    let said = plan.clone();
    picker = picker.label(move |i| row_text(&said, column, i));
    let sent = plan.clone();
    picker.on_selected_if(move |i| {
        let value = changed(&sent, column, i)?;
        if let Some(f) = sent.on_date_time.as_ref() {
            Some(f(value))
        } else {
            sent.on_changed.as_ref().map(|f| f(value.date))
        }
    })
}

/// How many rows `column` has: for the day, the days of the month on show (the days it
/// lacks are not there at all).
fn rows<Msg>(plan: &Plan<Msg>, column: Column) -> usize {
    wheel_rows(plan, column).0
}

/// A column's rows: how many, the one showing, and whether the wheel goes round.
fn wheel_rows<Msg>(plan: &Plan<Msg>, column: Column) -> (usize, usize, bool) {
    let v = plan.value;
    match column {
        // The month's days only: no 29th to 31st in February (milestone 961).
        Column::Day => (
            days_in_month(v.date.year, v.date.month) as usize,
            v.date.day as usize - 1,
            true,
        ),
        Column::Month => (12, v.date.month as usize - 1, true),
        Column::Year => (
            (plan.maximum_year - plan.minimum_year + 1).max(1) as usize,
            (v.date.year - plan.minimum_year).max(0) as usize,
            false,
        ),
        Column::Date => (
            plan.date_count,
            (v.date.to_days() - plan.date_from.to_days()).clamp(0, plan.date_count as i64 - 1)
                as usize,
            false,
        ),
        // On a twelve-hour clock the wheel has twelve rows, 12 first; AM/PM is its own
        // column, and turning past 11 or back past 12 turns it too.
        Column::Hour if plan.use_24h => (24, v.hour as usize, true),
        Column::Hour => (12, v.hour as usize % 12, true),
        Column::Minute => (
            (60 / plan.minute_interval) as usize,
            (v.minute / plan.minute_interval) as usize,
            true,
        ),
        Column::Meridiem => (2, v.hour as usize / 12, false),
    }
}

/// The hour row `i` of the hour wheel stands for, AM or PM as the picker shows now.
fn hour_of_row<Msg>(plan: &Plan<Msg>, i: usize) -> u32 {
    if plan.use_24h {
        i as u32
    } else {
        i as u32 % 12 + 12 * (plan.value.hour / 12)
    }
}

/// Whether any minute from `from` to `to` is within the bounds.
fn meets_bounds<Msg>(plan: &Plan<Msg>, from: DateAndTime, to: DateAndTime) -> bool {
    plan.minimum.is_none_or(|b| to.minutes() >= b.minutes())
        && plan.maximum.is_none_or(|b| from.minutes() <= b.minutes())
}

/// `value` brought within the bounds.
fn bounded<Msg>(plan: &Plan<Msg>, value: DateAndTime) -> DateAndTime {
    match (plan.minimum, plan.maximum) {
        (Some(min), _) if value.minutes() < min.minutes() => min,
        (_, Some(max)) if value.minutes() > max.minutes() => max,
        _ => value,
    }
}

/// The date and time a column turned to row `i` makes, if it is one to send.
fn changed<Msg>(plan: &Plan<Msg>, column: Column, i: usize) -> Option<DateAndTime> {
    let v = plan.value;
    if !row_valid(plan, column, i) {
        return None;
    }
    let at = |date: CalendarDate| DateAndTime { date, ..v };
    let value = match column {
        Column::Day => at(CalendarDate::new(v.date.year, v.date.month, i as u32 + 1)),
        Column::Month => at(within(plan, v.date.year, i as u32 + 1, v.date.day)),
        Column::Year => at(within(
            plan,
            plan.minimum_year + i as i32,
            v.date.month,
            v.date.day,
        )),
        Column::Date => at(plan.date_from.add_days(i as i64)),
        Column::Hour if plan.use_24h => DateAndTime {
            hour: i as u32,
            ..v
        },
        Column::Hour => {
            // Which way the wheel went, the short way round: past 11 to 12 is the other
            // half of the day, and so is back past 12 to 11.
            let was = v.hour % 12;
            let now = i as u32 % 12;
            let ahead = (now + 12 - was) % 12;
            let crossed = ahead != 0 && if ahead <= 6 { now < was } else { now > was };
            let afternoon = (v.hour / 12 == 1) != crossed;
            let hour = now + if afternoon { 12 } else { 0 };
            let value = DateAndTime { hour, ..v };
            let first = DateAndTime { minute: 0, ..value };
            let last = DateAndTime {
                minute: 59,
                ..value
            };
            if !meets_bounds(plan, first, last) {
                return None;
            }
            value
        }
        Column::Minute => DateAndTime {
            minute: i as u32 * plan.minute_interval,
            ..v
        },
        Column::Meridiem => DateAndTime {
            hour: v.hour % 12 + 12 * i as u32,
            ..v
        },
    };
    Some(bounded(plan, value))
}

/// `year`, `month`, `day` with the day brought within the month, then within the bounds.
fn within<Msg>(plan: &Plan<Msg>, year: i32, month: u32, day: u32) -> CalendarDate {
    let day = day.min(days_in_month(year, month)).max(1);
    let mut date = CalendarDate::new(year, month, day);
    if let Some(min) = plan.minimum {
        if date.to_days() < min.date.to_days() {
            date = min.date;
        }
    }
    if let Some(max) = plan.maximum {
        if date.to_days() > max.date.to_days() {
            date = max.date;
        }
    }
    date
}

/// Whether row `i` of `column` is one the picker may rest on, given the other columns.
fn row_valid<Msg>(plan: &Plan<Msg>, column: Column, i: usize) -> bool {
    let (first, last) = resting_rows(plan, column);
    (first..=last).contains(&i)
}

/// Whether row `i` of a time column has a minute within the bounds, given the other columns.
fn time_row_in_bounds<Msg>(plan: &Plan<Msg>, column: Column, i: usize) -> bool {
    let v = plan.value;
    let hour = |hour: u32| {
        meets_bounds(
            plan,
            DateAndTime {
                hour,
                minute: 0,
                ..v
            },
            DateAndTime {
                hour,
                minute: 59,
                ..v
            },
        )
    };
    match column {
        Column::Hour => hour(hour_of_row(plan, i)),
        Column::Meridiem => hour(v.hour % 12 + 12 * i as u32),
        Column::Minute => {
            let at = DateAndTime {
                minute: i as u32 * plan.minute_interval,
                ..v
            };
            meets_bounds(plan, at, at)
        }
        _ => true,
    }
}

/// The rows of `column` the picker may rest on, given what the other columns show.
fn resting_rows<Msg>(plan: &Plan<Msg>, column: Column) -> (usize, usize) {
    let date = plan.value.date;
    let same_month = |bound: Option<DateAndTime>| {
        bound
            .map(|b| b.date)
            .filter(|b| b.year == date.year && b.month == date.month)
    };
    let same_year =
        |bound: Option<DateAndTime>| bound.map(|b| b.date).filter(|b| b.year == date.year);
    match column {
        Column::Day => {
            let first = same_month(plan.minimum).map_or(1, |b| b.day);
            let last = same_month(plan.maximum)
                .map_or(31, |b| b.day)
                .min(days_in_month(date.year, date.month));
            (first as usize - 1, last.max(first) as usize - 1)
        }
        Column::Month => {
            let first = same_year(plan.minimum).map_or(1, |b| b.month);
            let last = same_year(plan.maximum).map_or(12, |b| b.month);
            (first as usize - 1, last.max(first) as usize - 1)
        }
        Column::Year => {
            let lowest = plan
                .minimum
                .map_or(plan.minimum_year, |b| b.date.year.max(plan.minimum_year));
            let highest = plan
                .maximum
                .map_or(plan.maximum_year, |b| b.date.year.min(plan.maximum_year));
            (
                (lowest - plan.minimum_year).max(0) as usize,
                (highest.max(lowest) - plan.minimum_year).max(0) as usize,
            )
        }
        // The date wheel runs from the earliest date to the latest: every row is one.
        Column::Date => (0, plan.date_count - 1),
        Column::Hour | Column::Minute | Column::Meridiem => {
            let (count, selected, _) = wheel_rows(plan, column);
            let mut valid = (0..count).filter(|&i| time_row_in_bounds(plan, column, i));
            match valid.next() {
                Some(first) => (first, valid.next_back().unwrap_or(first)),
                // Nothing in bounds: the bounds are the application's mistake, and the wheel
                // stays where it is rather than run off.
                None => (selected, selected),
            }
        }
    }
}

/// What row `i` of `column` says.
fn row_text<Msg>(plan: &Plan<Msg>, column: Column, i: usize) -> String {
    let l = crate::localizations::of();
    let date = plan.value.date;
    match column {
        Column::Day => {
            let day = i as u32 + 1;
            let weekday = plan
                .show_day_of_week
                .then(|| CalendarDate::new(date.year, date.month, day).weekday());
            l.date_picker_day_of_month(day, weekday)
        }
        Column::Month => l.date_picker_month(i as u32 + 1),
        Column::Year => l.date_picker_year(plan.minimum_year + i as i32),
        Column::Date => {
            let day = plan.date_from.add_days(i as i64);
            if day == plan.today {
                l.today_label().to_string()
            } else {
                l.date_picker_medium_date(day.weekday(), day.month, day.day)
            }
        }
        Column::Hour => {
            let hour = hour_of_row(plan, i);
            l.date_picker_hour(if plan.use_24h {
                hour
            } else {
                (hour + 11) % 12 + 1
            })
        }
        Column::Minute => l.date_picker_minute(i as u32 * plan.minute_interval),
        Column::Meridiem if i == 0 => l.ante_meridiem_label().to_string(),
        Column::Meridiem => l.post_meridiem_label().to_string(),
    }
}

/// Row `i` of `column`, placed in its slot as the reference places it.
///
/// A date's columns: the first column's rows against its inner edge, the others' against the
/// edge towards the next, each within its widest row and 12. A time's: every column's rows
/// against the edge towards the next one, the last's against the edge towards the one before,
/// 12 in from it.
fn row_widget<Msg: Clone + 'static>(
    plan: &Plan<Msg>,
    column: Column,
    i: usize,
    width: f32,
    first: bool,
    last: bool,
) -> Box<dyn Widget<Msg>> {
    let color = if row_valid(plan, column, i) {
        plan.valid
    } else {
        plan.invalid
    };
    let text = Text::styled(row_text(plan, column, i), plan.style.color(color)).no_wrap();
    if plan.timed {
        let (align, padding) = if last {
            (
                AlignmentDirectional::CENTER_START,
                // (top, end, bottom, start): 12 in from the start.
                crate::InsetsDirectional::new(0.0, 0.0, 0.0, PAD),
            )
        } else {
            (
                AlignmentDirectional::CENTER_END,
                crate::InsetsDirectional::new(0.0, PAD, 0.0, 0.0),
            )
        };
        let text: Box<dyn Widget<Msg>> = if first || last {
            Box::new(Container::new().max_width(width + PAD).child(text))
        } else {
            Box::new(text)
        };
        return Box::new(Padding::new(padding, Aligned::new(align, text)));
    }
    let inner = if first {
        AlignmentDirectional::CENTER_START
    } else {
        AlignmentDirectional::CENTER_END
    };
    let outer = if last {
        AlignmentDirectional::CENTER_START
    } else {
        AlignmentDirectional::CENTER_END
    };
    let sized = Container::new()
        .width(width + PAD)
        .child(Aligned::new(inner, text));
    let placed = Aligned::new(outer, sized);
    if first {
        Box::new(placed)
    } else {
        Box::new(Padding::new(
            crate::InsetsDirectional::new(0.0, PAD, 0.0, 0.0),
            placed,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localizations::Localizations;
    use crate::{build_ui, Runtime, Ui};
    use frus_core::{Primitive, Size};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Date(CalendarDate),
    }

    fn lay(root: &dyn Widget<Msg>, theme: &Theme) -> Ui<Msg> {
        build_ui(root, Size::new(360.0, 300.0), &Runtime::default(), theme)
    }

    fn plan(date: CalendarDate) -> Plan<Msg> {
        Plan {
            columns: vec![Column::Month, Column::Day, Column::Year],
            widths: vec![0.0; 3],
            value: DateAndTime::new(date, 0, 0),
            on_changed: None,
            on_date_time: None,
            minimum: None,
            maximum: None,
            minimum_year: 1,
            maximum_year: 9999,
            show_day_of_week: false,
            minute_interval: 1,
            use_24h: false,
            today: CalendarDate::new(2026, 12, 9),
            date_from: DATE_WHEEL_FROM,
            date_count: (DATE_WHEEL_TO.to_days() - DATE_WHEEL_FROM.to_days() + 1) as usize,
            timed: false,
            background: None,
            extent: 32.0,
            height: 216.0,
            style: TextStyle::new(21.0),
            valid: Color::BLACK,
            invalid: Color::WHITE,
            rtl: false,
        }
    }

    /// The date `changed` sends, without its time.
    fn day(p: &Plan<Msg>, column: Column, i: usize) -> Option<CalendarDate> {
        changed(p, column, i).map(|v| v.date)
    }

    fn from(date: CalendarDate) -> Option<DateAndTime> {
        Some(DateAndTime::new(date, 0, 0))
    }

    fn until(date: CalendarDate) -> Option<DateAndTime> {
        Some(DateAndTime::new(date, 23, 59))
    }

    #[test]
    fn the_columns_follow_the_language() {
        use Column::*;
        assert_eq!(
            columns_for(DatePickerDateOrder::Mdy, false),
            vec![Month, Day, Year]
        );
        assert_eq!(
            columns_for(DatePickerDateOrder::Dmy, false),
            vec![Day, Month, Year]
        );
        assert_eq!(
            columns_for(DatePickerDateOrder::Ymd, false),
            vec![Year, Month, Day]
        );
        assert_eq!(
            columns_for(DatePickerDateOrder::Dmy, true),
            vec![Month, Year]
        );
        assert_eq!(
            columns_for(DatePickerDateOrder::Ymd, true),
            vec![Year, Month]
        );
        assert_eq!(
            crate::localizations::French.date_picker_date_order(),
            DatePickerDateOrder::Dmy
        );
        assert_eq!(
            crate::localizations::Japanese.date_picker_year(2026),
            "2026年"
        );
    }

    #[test]
    fn the_day_wheel_has_the_month_s_days_only() {
        let p = plan(CalendarDate::new(2026, 2, 10));
        assert_eq!(rows(&p, Column::Day), 28);
        assert_eq!(resting_rows(&p, Column::Day), (0, 27));
        let leap = plan(CalendarDate::new(2024, 2, 10));
        assert_eq!(rows(&leap, Column::Day), 29);
        assert_eq!(resting_rows(&leap, Column::Day), (0, 28));
        assert_eq!(rows(&plan(CalendarDate::new(2026, 4, 10)), Column::Day), 30);
        assert_eq!(rows(&plan(CalendarDate::new(2026, 1, 10)), Column::Day), 31);
        assert_eq!(
            day(&p, Column::Day, 27),
            Some(CalendarDate::new(2026, 2, 28))
        );
    }

    #[test]
    fn a_month_the_day_does_not_fit_brings_the_day_within_it() {
        let p = plan(CalendarDate::new(2026, 1, 31));
        assert_eq!(
            day(&p, Column::Month, 1),
            Some(CalendarDate::new(2026, 2, 28))
        );
        let leap_day = plan(CalendarDate::new(2024, 2, 29));
        assert_eq!(
            day(&leap_day, Column::Year, 2025 - 1),
            Some(CalendarDate::new(2025, 2, 28))
        );
    }

    #[test]
    fn the_bounds_keep_every_wheel_within_them() {
        let mut p = plan(CalendarDate::new(2026, 3, 15));
        p.minimum = from(CalendarDate::new(2026, 3, 10));
        p.maximum = until(CalendarDate::new(2027, 5, 20));
        assert_eq!(resting_rows(&p, Column::Day), (9, 30));
        assert_eq!(resting_rows(&p, Column::Month), (2, 11));
        assert_eq!(resting_rows(&p, Column::Year), (2025, 2026));
        assert_eq!(day(&p, Column::Day, 5), None, "before the minimum");
        assert_eq!(day(&p, Column::Month, 0), None, "a month before it");
        // A year that brings the date past the maximum brings it back to the maximum.
        let mut late = plan(CalendarDate::new(2026, 8, 30));
        late.maximum = until(CalendarDate::new(2027, 5, 20));
        assert_eq!(
            day(&late, Column::Year, 2027 - 1),
            Some(CalendarDate::new(2027, 5, 20))
        );
    }

    #[test]
    fn it_draws_three_wheels_with_one_band_and_no_missing_days() {
        let picker: CupertinoDatePicker<Msg> =
            CupertinoDatePicker::new(CalendarDate::new(2026, 2, 10)).on_changed(Msg::Date);
        let ui = lay(&picker, &Theme::light());
        let mut out = Vec::new();
        fn flat(ps: &[Primitive], out: &mut Vec<Primitive>) {
            for p in ps {
                match p {
                    Primitive::Layer { primitives, .. } => flat(primitives, out),
                    other => out.push(other.clone()),
                }
            }
        }
        flat(ui.scene().primitives(), &mut out);
        let bands: Vec<_> = out
            .iter()
            .filter_map(|p| match p {
                Primitive::Rect { rect, radius, .. } => Some((*rect, *radius)),
                _ => None,
            })
            .collect();
        assert_eq!(bands.len(), 3, "a band per column: {bands:?}");
        // Joined: rounded only at the picker's two ends, and edge to edge between.
        let mut sorted = bands.clone();
        sorted.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        assert_eq!(sorted[0].1.top_left, 8.0);
        assert_eq!(sorted[0].1.top_right, 0.0);
        assert_eq!(sorted[2].1.top_right, 8.0);
        assert!((sorted[0].0.x + sorted[0].0.width - sorted[1].0.x).abs() < 0.5);
        assert!((sorted[1].0.x + sorted[1].0.width - sorted[2].0.x).abs() < 0.5);
        // As tall as the magnified row, to the whole pixel the layout rounds it to.
        assert!(
            (sorted[1].0.height - 32.0 * CUPERTINO_DATE_PICKER_MAGNIFICATION).abs() < 0.5,
            "{sorted:?}"
        );

        let colour_of = |label: &str| {
            out.iter().find_map(|p| match p {
                Primitive::Text { text, color, .. } if text.as_str() == label => Some(*color),
                _ => None,
            })
        };
        assert_eq!(
            colour_of("February"),
            Some(CupertinoColors::LABEL.resolve(&Theme::light()))
        );
        // On the 27th of February the rows after the 28th are the 1st and the 2nd: the 29th,
        // the 30th and the 31st are not there at all.
        let late: CupertinoDatePicker<Msg> =
            CupertinoDatePicker::new(CalendarDate::new(2026, 2, 27));
        let ui = lay(&late, &Theme::light());
        let mut out = Vec::new();
        flat(ui.scene().primitives(), &mut out);
        let drawn = |label: &str| {
            out.iter()
                .any(|p| matches!(p, Primitive::Text { text, .. } if text.as_str() == label))
        };
        for missing in ["29", "30", "31"] {
            assert!(!drawn(missing), "the {missing}th of February is not drawn");
        }
        assert!(
            drawn("28") && drawn("1") && drawn("2"),
            "the 1st follows the 28th"
        );
        // A leap year has the 29th, and nothing after it.
        let leap: CupertinoDatePicker<Msg> =
            CupertinoDatePicker::new(CalendarDate::new(2024, 2, 27));
        let ui = lay(&leap, &Theme::light());
        out.clear();
        flat(ui.scene().primitives(), &mut out);
        let drawn = |label: &str| {
            out.iter()
                .any(|p| matches!(p, Primitive::Text { text, .. } if text.as_str() == label))
        };
        assert!(drawn("29") && !drawn("30") && !drawn("31"));
    }

    /// A time picker's plan: `hour`:`minute` on the 9th of December 2026.
    fn timed(hour: u32, minute: u32, use_24h: bool) -> Plan<Msg> {
        let mut p = plan(CalendarDate::new(2026, 12, 9));
        p.value = DateAndTime::new(p.value.date, hour, minute);
        p.use_24h = use_24h;
        p.timed = true;
        p.columns = time_columns_for(DatePickerDateTimeOrder::DateTimeDayPeriod, use_24h, false);
        p
    }

    fn at(p: &Plan<Msg>, column: Column, i: usize) -> Option<(u32, u32)> {
        changed(p, column, i).map(|v| (v.hour, v.minute))
    }

    #[test]
    fn a_time_s_columns_follow_the_language_and_the_clock() {
        use Column::*;
        use DatePickerDateTimeOrder::*;
        assert_eq!(
            time_columns_for(DateTimeDayPeriod, false, false),
            vec![Hour, Minute, Meridiem]
        );
        assert_eq!(
            time_columns_for(DateTimeDayPeriod, true, false),
            vec![Hour, Minute]
        );
        assert_eq!(
            time_columns_for(DateTimeDayPeriod, false, true),
            vec![Date, Hour, Minute, Meridiem]
        );
        assert_eq!(
            time_columns_for(DateDayPeriodTime, false, true),
            vec![Date, Meridiem, Hour, Minute]
        );
        assert_eq!(
            time_columns_for(TimeDayPeriodDate, false, true),
            vec![Hour, Minute, Meridiem, Date]
        );
        assert_eq!(
            crate::localizations::Japanese.date_picker_date_time_order(),
            DateDayPeriodTime
        );
        assert_eq!(
            crate::localizations::English.date_picker_medium_date(4, 8, 31),
            "Thu Aug 31"
        );
    }

    #[test]
    fn past_eleven_the_twelve_hour_wheel_turns_the_half_of_the_day() {
        let morning = timed(11, 30, false);
        assert_eq!(wheel_rows(&morning, Column::Hour), (12, 11, true));
        assert_eq!(at(&morning, Column::Hour, 0), Some((12, 30)), "on to noon");
        assert_eq!(
            at(&morning, Column::Hour, 1),
            Some((13, 30)),
            "two rows in a frame"
        );
        assert_eq!(
            at(&morning, Column::Hour, 9),
            Some((9, 30)),
            "back, still morning"
        );
        let noon = timed(12, 15, false);
        assert_eq!(
            at(&noon, Column::Hour, 11),
            Some((11, 15)),
            "back past noon"
        );
        let afternoon = timed(15, 0, false);
        assert_eq!(at(&afternoon, Column::Hour, 4), Some((16, 0)));
        // And AM/PM turns only its own half.
        assert_eq!(wheel_rows(&afternoon, Column::Meridiem), (2, 1, false));
        assert_eq!(at(&timed(9, 0, false), Column::Meridiem, 1), Some((21, 0)));
        // A twenty-four hour wheel is every hour.
        let day = timed(9, 0, true);
        assert_eq!(wheel_rows(&day, Column::Hour), (24, 9, true));
        assert_eq!(at(&day, Column::Hour, 23), Some((23, 0)));
    }

    #[test]
    fn the_minute_wheel_steps_by_its_interval() {
        let mut p = timed(9, 40, true);
        p.minute_interval = 15;
        assert_eq!(wheel_rows(&p, Column::Minute), (4, 2, true));
        assert_eq!(at(&p, Column::Minute, 3), Some((9, 45)));
        assert_eq!(row_text(&p, Column::Minute, 1), "15");
    }

    #[test]
    fn the_bounds_keep_the_hour_and_the_minute_within_them() {
        let mut p = timed(12, 15, true);
        let date = p.value.date;
        p.minimum = Some(DateAndTime::new(date, 10, 30));
        p.maximum = Some(DateAndTime::new(date, 18, 0));
        assert_eq!(resting_rows(&p, Column::Hour), (10, 18));
        assert_eq!(resting_rows(&p, Column::Minute), (0, 59));
        assert_eq!(
            at(&p, Column::Hour, 9),
            None,
            "an hour wholly before the minimum"
        );
        assert_eq!(at(&p, Column::Hour, 10), Some((10, 30)), "brought up to it");
        let mut early = timed(10, 45, true);
        early.minimum = p.minimum;
        assert_eq!(resting_rows(&early, Column::Minute), (30, 59));
        // On a twelve-hour clock: the afternoon's hours, and no morning at all.
        let mut twelve = timed(12, 0, false);
        twelve.minimum = p.minimum;
        twelve.maximum = p.maximum;
        twelve.minimum = Some(DateAndTime::new(date, 12, 0));
        assert_eq!(resting_rows(&twelve, Column::Hour), (0, 6));
        assert_eq!(resting_rows(&twelve, Column::Meridiem), (1, 1));
    }

    #[test]
    fn the_rows_say_the_time_and_the_date_as_the_platform_does() {
        let twelve = timed(0, 5, false);
        assert_eq!(row_text(&twelve, Column::Hour, 0), "12");
        assert_eq!(row_text(&twelve, Column::Hour, 1), "1");
        assert_eq!(row_text(&twelve, Column::Minute, 5), "05");
        assert_eq!(row_text(&twelve, Column::Meridiem, 0), "AM");
        assert_eq!(row_text(&timed(0, 0, true), Column::Hour, 0), "0");
        let mut dated = timed(9, 0, false);
        let today = dated.today;
        let row = (today.to_days() - dated.date_from.to_days()) as usize;
        assert_eq!(row_text(&dated, Column::Date, row), "Today");
        assert_eq!(row_text(&dated, Column::Date, row + 1), "Thu Dec 10");
        // Turning the date keeps the time.
        dated.value = DateAndTime::new(today, 9, 20);
        let next = changed(&dated, Column::Date, row + 1).unwrap();
        assert_eq!(next, DateAndTime::new(today.add_days(1), 9, 20));
    }

    #[test]
    fn a_time_picker_draws_its_hour_minute_and_meridiem() {
        let picker: CupertinoDatePicker<Msg> =
            CupertinoDatePicker::new(CalendarDate::new(2026, 12, 9))
                .mode(CupertinoDatePickerMode::Time)
                .time(21, 5)
                .on_changed(Msg::Date);
        let ui = lay(&picker, &Theme::light());
        let mut texts = Vec::new();
        fn flat(ps: &[Primitive], out: &mut Vec<String>) {
            for p in ps {
                match p {
                    Primitive::Layer { primitives, .. } => flat(primitives, out),
                    Primitive::Text { text, .. } => out.push(text.to_string()),
                    _ => {}
                }
            }
        }
        flat(ui.scene().primitives(), &mut texts);
        for shown in ["9", "05", "AM", "PM"] {
            assert!(texts.iter().any(|t| t == shown), "{shown} in {texts:?}");
        }
        assert!(
            !texts.iter().any(|t| t == "21"),
            "a twelve-hour clock: {texts:?}"
        );
    }
}

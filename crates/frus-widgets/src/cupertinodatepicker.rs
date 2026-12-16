// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoDatePicker`]: the iOS wheels for a date (milestone 917).
//!
//! A row of [`CupertinoPicker`] columns, a day, a month and a year in the order the reader's
//! language writes a date, leaning in towards the middle, their bands joined into one, the
//! middle row magnified. A day the month does not have, or one outside the bounds, is grey;
//! the wheel may pass it but never stops on it.

use std::rc::Rc;

use frus_core::{AlignmentDirectional, Color, TextDirection, TextStyle};
use frus_layout::Justify;

use crate::cupertinocolors::CupertinoColors;
use crate::cupertinopicker::{CupertinoPicker, CupertinoPickerDefaultSelectionOverlay};
use crate::cupertinotheme::CupertinoTheme;
use crate::datepickerdialog::{days_in_month, CalendarDate};
use crate::lazy::Lazy;
use crate::localizations::DatePickerDateOrder;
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
}

/// One column of a date picker.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Column {
    Day,
    Month,
    Year,
}

type OnChanged<Msg> = Rc<dyn Fn(CalendarDate) -> Msg>;

struct Parts<Msg> {
    mode: CupertinoDatePickerMode,
    date: CalendarDate,
    on_changed: Option<OnChanged<Msg>>,
    minimum: Option<CalendarDate>,
    maximum: Option<CalendarDate>,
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
                    date,
                    on_changed: None,
                    minimum: None,
                    maximum: None,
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

    /// What it shows: a date, or a month and a year.
    #[must_use]
    pub fn mode(mut self, mode: CupertinoDatePickerMode) -> Self {
        self.p().mode = mode;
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

    /// The earliest date it lets rest.
    #[must_use]
    pub fn minimum_date(mut self, date: CalendarDate) -> Self {
        self.p().minimum = Some(date);
        self
    }

    /// The latest date it lets rest.
    #[must_use]
    pub fn maximum_date(mut self, date: CalendarDate) -> Self {
        self.p().maximum = Some(date);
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
    date: CalendarDate,
    on_changed: Option<OnChanged<Msg>>,
    minimum: Option<CalendarDate>,
    maximum: Option<CalendarDate>,
    minimum_year: i32,
    maximum_year: i32,
    show_day_of_week: bool,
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
        let month_year = p.mode == CupertinoDatePickerMode::MonthYear;
        let columns = columns_for(order, month_year);
        let style = CupertinoTheme::of(theme)
            .text_theme
            .date_time_picker_text_style;
        let widths = columns
            .iter()
            .map(|&c| column_width(c, &style, p.show_day_of_week))
            .collect();
        let plan = Rc::new(Plan {
            columns,
            widths,
            date: p.date,
            on_changed: p.on_changed.clone(),
            minimum: p.minimum,
            maximum: p.maximum,
            minimum_year: p.minimum_year,
            maximum_year: p.maximum_year.unwrap_or(9999).max(p.minimum_year),
            show_day_of_week: p.show_day_of_week,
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
    }
}

/// The columns, as the reference lays them out: each its widest row and 12 either side,
/// the first and the last growing equally into what is left over, all within at most the
/// picker's own width, centred in the room it is given.
fn lay_out<Msg: Clone + 'static>(plan: &Rc<Plan<Msg>>) -> Box<dyn Widget<Msg>> {
    let needed: f32 = plan.widths.iter().map(|w| w + 2.0 * PAD).sum();
    let widest = (needed + 2.0 * PAD).max(CUPERTINO_DATE_PICKER_WIDTH);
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

/// The resting range and the message for a column, given the date it shows.
fn column_picker<Msg: Clone + 'static>(
    plan: &Rc<Plan<Msg>>,
    column: Column,
    index: usize,
    width: f32,
    first: bool,
    last: bool,
) -> CupertinoPicker<Msg> {
    let date = plan.date;
    let count = rows(plan, column);
    let (selected, looping) = match column {
        Column::Day => (date.day as usize - 1, true),
        Column::Month => (date.month as usize - 1, true),
        Column::Year => ((date.year - plan.minimum_year).max(0) as usize, false),
    };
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
    // Lean in towards the middle column, and the other way in right-to-left.
    .off_axis_fraction((index as f32 - 1.0) * 0.3 * if plan.rtl { -1.0 } else { 1.0 })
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
        let f = sent.on_changed.as_ref()?;
        changed(&sent, column, i).map(|d| f(d))
    })
}

/// How many rows `column` has: the days of the month on show (the days it lacks are not
/// there at all), the twelve months, or the years in range.
fn rows<Msg>(plan: &Plan<Msg>, column: Column) -> usize {
    match column {
        Column::Day => days_in_month(plan.date.year, plan.date.month) as usize,
        Column::Month => 12,
        Column::Year => (plan.maximum_year - plan.minimum_year + 1).max(1) as usize,
    }
}

/// The date a column turned to row `i` makes, if it is one to send.
fn changed<Msg>(plan: &Plan<Msg>, column: Column, i: usize) -> Option<CalendarDate> {
    let date = plan.date;
    match column {
        // A day out of bounds is passed in silence.
        Column::Day => {
            let day = i as u32 + 1;
            (row_valid(plan, column, i)).then(|| CalendarDate::new(date.year, date.month, day))
        }
        Column::Month => {
            if !row_valid(plan, column, i) {
                return None;
            }
            Some(within(plan, date.year, i as u32 + 1, date.day))
        }
        Column::Year => {
            if !row_valid(plan, column, i) {
                return None;
            }
            Some(within(
                plan,
                plan.minimum_year + i as i32,
                date.month,
                date.day,
            ))
        }
    }
}

/// `year`, `month`, `day` with the day brought within the month, then within the bounds.
fn within<Msg>(plan: &Plan<Msg>, year: i32, month: u32, day: u32) -> CalendarDate {
    let day = day.min(days_in_month(year, month)).max(1);
    let mut date = CalendarDate::new(year, month, day);
    if let Some(min) = plan.minimum {
        if date.to_days() < min.to_days() {
            date = min;
        }
    }
    if let Some(max) = plan.maximum {
        if date.to_days() > max.to_days() {
            date = max;
        }
    }
    date
}

/// Whether row `i` of `column` is one the picker may rest on, given the other columns.
fn row_valid<Msg>(plan: &Plan<Msg>, column: Column, i: usize) -> bool {
    let (first, last) = resting_rows(plan, column);
    (first..=last).contains(&i)
}

/// The rows of `column` the picker may rest on, given what the other columns show.
fn resting_rows<Msg>(plan: &Plan<Msg>, column: Column) -> (usize, usize) {
    let date = plan.date;
    let same_month = |bound: Option<CalendarDate>| {
        bound.filter(|b| b.year == date.year && b.month == date.month)
    };
    let same_year = |bound: Option<CalendarDate>| bound.filter(|b| b.year == date.year);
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
                .map_or(plan.minimum_year, |b| b.year.max(plan.minimum_year));
            let highest = plan
                .maximum
                .map_or(plan.maximum_year, |b| b.year.min(plan.maximum_year));
            (
                (lowest - plan.minimum_year).max(0) as usize,
                (highest.max(lowest) - plan.minimum_year).max(0) as usize,
            )
        }
    }
}

/// What row `i` of `column` says.
fn row_text<Msg>(plan: &Plan<Msg>, column: Column, i: usize) -> String {
    let l = crate::localizations::of();
    let date = plan.date;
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
    }
}

/// Row `i` of `column`, placed in its slot as the reference places it: the first column's
/// rows against its inner edge, the others' against the edge towards the next, each within
/// its widest row and 12.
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
            date,
            on_changed: None,
            minimum: None,
            maximum: None,
            minimum_year: 1,
            maximum_year: 9999,
            show_day_of_week: false,
            background: None,
            extent: 32.0,
            height: 216.0,
            style: TextStyle::new(21.0),
            valid: Color::BLACK,
            invalid: Color::WHITE,
            rtl: false,
        }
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
            changed(&p, Column::Day, 27),
            Some(CalendarDate::new(2026, 2, 28))
        );
    }

    #[test]
    fn a_month_the_day_does_not_fit_brings_the_day_within_it() {
        let p = plan(CalendarDate::new(2026, 1, 31));
        assert_eq!(
            changed(&p, Column::Month, 1),
            Some(CalendarDate::new(2026, 2, 28))
        );
        let leap_day = plan(CalendarDate::new(2024, 2, 29));
        assert_eq!(
            changed(&leap_day, Column::Year, 2025 - 1),
            Some(CalendarDate::new(2025, 2, 28))
        );
    }

    #[test]
    fn the_bounds_keep_every_wheel_within_them() {
        let mut p = plan(CalendarDate::new(2026, 3, 15));
        p.minimum = Some(CalendarDate::new(2026, 3, 10));
        p.maximum = Some(CalendarDate::new(2027, 5, 20));
        assert_eq!(resting_rows(&p, Column::Day), (9, 30));
        assert_eq!(resting_rows(&p, Column::Month), (2, 11));
        assert_eq!(resting_rows(&p, Column::Year), (2025, 2026));
        assert_eq!(changed(&p, Column::Day, 5), None, "before the minimum");
        assert_eq!(changed(&p, Column::Month, 0), None, "a month before it");
        // A year that brings the date past the maximum brings it back to the maximum.
        let mut late = plan(CalendarDate::new(2026, 8, 30));
        late.maximum = Some(CalendarDate::new(2027, 5, 20));
        assert_eq!(
            changed(&late, Column::Year, 2027 - 1),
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
}

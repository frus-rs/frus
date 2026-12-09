// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoTimerPicker`]: the iOS wheels for a duration (milestone 919).
//!
//! Hours, minutes and seconds side by side, each wheel's number with its unit written beside
//! the middle row ("hours", "min.", "sec."), the outer wheels leaning out, one band across all.

use std::rc::Rc;
use std::time::Duration;

use frus_core::{
    Alignment, AlignmentDirectional, AlignmentGeometry, Color, FontWeight, ResolvedTextStyle, Size,
    TextDirection, TextStyle,
};

use crate::cupertinocolors::CupertinoColors;
use crate::cupertinodatepicker::{
    CUPERTINO_DATE_PICKER_HEIGHT, CUPERTINO_DATE_PICKER_ITEM_EXTENT,
    CUPERTINO_DATE_PICKER_MAGNIFICATION, CUPERTINO_DATE_PICKER_SQUEEZE,
};
use crate::cupertinopicker::{CupertinoPicker, CupertinoPickerDefaultSelectionOverlay};
use crate::cupertinotheme::CupertinoTheme;
use crate::lazy::Lazy;
use crate::theme::Theme;
use crate::themebuilder::ThemeBuilder;
use crate::widget::Widget;
use crate::{
    Aligned, Container, Flex, InsetsDirectional, LayoutBuilder, Padding, Stack, StackFit, Text,
};

/// How much larger a timer picker draws its numbers than the theme's picker type, as the
/// platform's.
const NUMBER_MAGNIFICATION: f32 = 34.0 / 32.0;
/// The least room between a timer picker's outer columns and its edges.
const MIN_EDGE: f32 = 30.0;
/// Half the room between two columns of three.
const HALF_GAP: f32 = 4.0;
/// The room between a number and its unit.
const UNIT_GAP: f32 = 6.0;
/// The unit's type size.
const UNIT_SIZE: f32 = 17.0;
/// A column's own width, three columns side by side.
const COLUMN_WIDTH: f32 = 106.0;
/// A timer picker's width with two columns.
const TWO_COLUMN_WIDTH: f32 = 320.0;

/// Which wheels a [`CupertinoTimerPicker`] shows.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CupertinoTimerPickerMode {
    /// Hours and minutes.
    Hm,
    /// Minutes and seconds.
    Ms,
    /// Hours, minutes and seconds.
    #[default]
    Hms,
}

/// One wheel of a timer picker.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Unit {
    Hours,
    Minutes,
    Seconds,
}

type OnChanged<Msg> = Rc<dyn Fn(Duration) -> Msg>;

struct Parts<Msg> {
    mode: CupertinoTimerPickerMode,
    duration: Duration,
    on_changed: Option<OnChanged<Msg>>,
    minute_interval: u32,
    second_interval: u32,
    alignment: AlignmentGeometry,
    background: Option<Color>,
    item_extent: f32,
    height: f32,
}

/// **The iOS wheels for a duration**: hours, minutes and seconds, as a countdown is set.
///
/// ```
/// use std::time::Duration;
/// use frus_widgets::{CupertinoTimerPicker, CupertinoTimerPickerMode};
///
/// #[derive(Clone)]
/// enum Msg { Timer(Duration) }
///
/// let _picker: CupertinoTimerPicker<Msg> =
///     CupertinoTimerPicker::new(Duration::from_secs(5 * 60))
///         .mode(CupertinoTimerPickerMode::Hm)
///         .minute_interval(5)
///         .on_changed(Msg::Timer);
/// ```
///
/// - Hours run from 0 to 23 and stop at the ends; minutes and seconds go round, in steps of
///   [`minute_interval`] and [`second_interval`].
/// - Each wheel's unit is written beside its middle row, in the reader's language and number
///   ("hour" for one, "hours" otherwise).
/// - It is **controlled**: it shows the duration it is given and sends [`on_changed`] with the
///   duration each wheel reaches.
/// - Narrower than it would be (342 for three wheels, 320 for two), it shares the room it has;
///   wider, it sits where [`alignment`] puts it, the middle by default.
///
/// [`minute_interval`]: Self::minute_interval
/// [`second_interval`]: Self::second_interval
/// [`on_changed`]: Self::on_changed
/// [`alignment`]: Self::alignment
pub struct CupertinoTimerPicker<Msg = crate::callback::Callback> {
    inner: Lazy<Parts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoTimerPicker<Msg> {
    /// A picker showing `duration`, held under a day.
    pub fn new(duration: Duration) -> Self {
        Self {
            inner: Lazy::new(
                Parts {
                    mode: CupertinoTimerPickerMode::Hms,
                    duration: duration.min(Duration::from_secs(24 * 3600 - 1)),
                    on_changed: None,
                    minute_interval: 1,
                    second_interval: 1,
                    alignment: AlignmentGeometry::Physical(Alignment::CENTER),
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

    /// Which wheels it shows. Hours, minutes and seconds by default.
    #[must_use]
    pub fn mode(mut self, mode: CupertinoTimerPickerMode) -> Self {
        self.p().mode = mode;
        self
    }

    /// What to send with each duration a wheel reaches.
    #[must_use]
    pub fn on_changed<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        message: impl Fn(Duration) -> R + 'static,
    ) -> Self {
        let message = crate::callback::handler1(message);
        self.p().on_changed = Some(Rc::new(message));
        self
    }

    /// The minute wheel's step, a divisor of 60. 1 by default; one that does not divide 60 is
    /// taken as 1.
    #[must_use]
    pub fn minute_interval(mut self, minutes: u32) -> Self {
        self.p().minute_interval = divisor_of_sixty(minutes);
        self
    }

    /// The second wheel's step, a divisor of 60. 1 by default.
    #[must_use]
    pub fn second_interval(mut self, seconds: u32) -> Self {
        self.p().second_interval = divisor_of_sixty(seconds);
        self
    }

    /// Where the wheels sit in room wider than they need. The middle by default.
    #[must_use]
    pub fn alignment(mut self, alignment: impl Into<AlignmentGeometry>) -> Self {
        self.p().alignment = alignment.into();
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

crate::composite::composite_widget!(CupertinoTimerPicker);

fn divisor_of_sixty(n: u32) -> u32 {
    debug_assert!(n > 0 && 60 % n == 0, "an interval divides 60, not {n}");
    if n > 0 && 60 % n == 0 {
        n
    } else {
        1
    }
}

/// What the wheels need, resolved against the theme once.
struct Plan<Msg> {
    units: Vec<Unit>,
    hours: u32,
    minutes: u32,
    seconds: u32,
    on_changed: Option<OnChanged<Msg>>,
    minute_interval: u32,
    second_interval: u32,
    alignment: AlignmentGeometry,
    background: Option<Color>,
    extent: f32,
    height: f32,
    /// The numbers' type, and the units'.
    number: TextStyle,
    unit: TextStyle,
    /// The widest two-digit number, and each unit's widest word.
    number_width: f32,
    hour_unit_width: f32,
    minute_unit_width: f32,
    second_unit_width: f32,
    rtl: bool,
}

fn assemble<Msg: Clone + 'static>(p: Parts<Msg>) -> Box<dyn Widget<Msg>> {
    let p = Rc::new(p);
    Box::new(ThemeBuilder::boxed(move |theme: &Theme| {
        let l = crate::localizations::of();
        let base = CupertinoTheme::of(theme).text_theme.picker_text_style;
        let color = base
            .color
            .unwrap_or_else(|| CupertinoColors::LABEL.resolve(theme));
        let number = base
            .size(base.resolved().size * NUMBER_MAGNIFICATION)
            .color(color);
        let unit = base
            .size(UNIT_SIZE)
            .weight(FontWeight::SemiBold)
            .color(color);
        let resolved = number.resolved();
        let width_of =
            |text: &str, style: &ResolvedTextStyle| frus_text::measure_resolved(text, style).width;
        // The widest digit twice, as the reference measures a two-digit number.
        let widest_digit = (0..10)
            .map(|d| d.to_string())
            .max_by(|a, b| width_of(a, &resolved).total_cmp(&width_of(b, &resolved)))
            .unwrap_or_else(|| "0".to_string());
        let number_width = width_of(&format!("{widest_digit}{widest_digit}"), &resolved);
        let unit_resolved = unit.resolved();
        let widest = |words: &mut dyn Iterator<Item = String>| {
            words
                .map(|w| width_of(&w, &unit_resolved))
                .fold(0.0_f32, f32::max)
        };
        let secs = p.duration.as_secs();
        let units = match p.mode {
            CupertinoTimerPickerMode::Hm => vec![Unit::Hours, Unit::Minutes],
            CupertinoTimerPickerMode::Ms => vec![Unit::Minutes, Unit::Seconds],
            CupertinoTimerPickerMode::Hms => vec![Unit::Hours, Unit::Minutes, Unit::Seconds],
        };
        let plan = Rc::new(Plan {
            hours: if p.mode == CupertinoTimerPickerMode::Ms {
                0
            } else {
                (secs / 3600) as u32
            },
            minutes: (secs / 60 % 60) as u32,
            seconds: if p.mode == CupertinoTimerPickerMode::Hm {
                0
            } else {
                (secs % 60) as u32
            },
            units,
            on_changed: p.on_changed.clone(),
            minute_interval: p.minute_interval,
            second_interval: p.second_interval,
            alignment: p.alignment,
            background: p.background,
            extent: p.item_extent,
            height: p.height,
            number,
            unit,
            number_width,
            hour_unit_width: widest(&mut (0..24).map(|h| l.timer_picker_hour_label(h))),
            minute_unit_width: widest(&mut (0..60).map(|m| l.timer_picker_minute_label(m))),
            second_unit_width: widest(&mut (0..60).map(|s| l.timer_picker_second_label(s))),
            rtl: theme.direction == TextDirection::Rtl,
        });
        let height = plan.height;
        let picker: Box<dyn Widget<Msg>> = Box::new(
            LayoutBuilder::new(move |size: Size| lay_out(&plan, size.width))
                .filling()
                .height(height),
        );
        picker
    }))
}

/// The room before and after each column's number and unit, as the reference shares it.
fn paddings<Msg>(plan: &Plan<Msg>, column: f32) -> Vec<(f32, f32)> {
    let base = plan.number_width + UNIT_GAP;
    let minute = base + plan.minute_unit_width;
    let start_edge = |content: f32| (column - content - HALF_GAP).max(MIN_EDGE);
    let pair = |start: f32, end: f32| (start.max(0.0), end.max(0.0));
    match plan.units.as_slice() {
        [Unit::Hours, Unit::Minutes] => {
            let hour = base + plan.hour_unit_width;
            let hour_start = start_edge(hour);
            let minute_end = start_edge(minute);
            vec![
                pair(hour_start, column - hour_start - hour),
                pair(column - minute_end - minute, minute_end),
            ]
        }
        [Unit::Minutes, Unit::Seconds] => {
            let second = base + plan.second_unit_width;
            let second_end = start_edge(second);
            let minute_start = start_edge(minute);
            vec![
                pair(minute_start, column - minute_start - minute),
                pair(column - second_end - second, second_end),
            ]
        }
        _ => {
            let hour_end = column - base - plan.hour_unit_width - MIN_EDGE;
            let minute_pad = (column - minute) / 2.0;
            let second_start = column - base - plan.second_unit_width - MIN_EDGE;
            vec![
                pair(MIN_EDGE, hour_end),
                pair(minute_pad, minute_pad),
                pair(second_start, MIN_EDGE),
            ]
        }
    }
}

/// The wheels over `room`, as the reference lays them out.
fn lay_out<Msg: Clone + 'static>(plan: &Rc<Plan<Msg>>, room: f32) -> Box<dyn Widget<Msg>> {
    let count = plan.units.len();
    let mut total = if count == 3 {
        3.0 * (COLUMN_WIDTH + 2.0 * HALF_GAP)
    } else {
        TWO_COLUMN_WIDTH
    };
    if room > 0.0 && room < total {
        total = room;
    }
    let column = total / count as f32;
    let mut row = Flex::row().width(total).height(plan.height);
    for (position, (&unit, (start, end))) in
        plan.units.iter().zip(paddings(plan, column)).enumerate()
    {
        let first = position == 0;
        let last = position + 1 == count;
        let wheel = wheel(plan, unit, position, start, end, column, total, first, last);
        let label = Padding::new(
            InsetsDirectional::new(0.0, 0.0, 0.0, plan.number_width + UNIT_GAP + start),
            Aligned::new(
                AlignmentDirectional::CENTER_START,
                Text::styled(unit_label(plan, unit), plan.unit).no_wrap(),
            ),
        );
        row = row.child(
            Container::new()
                .width(column)
                .height(plan.height)
                .child(Stack::new().fit(StackFit::Expand).layer(wheel).layer(label)),
        );
    }
    let mut contents = Container::new().width(total).height(plan.height).child(row);
    if let Some(color) = plan.background {
        contents = contents.color(color);
    }
    Box::new(Aligned::new(plan.alignment, contents))
}

/// The word beside `unit`'s middle row, for the value it shows.
fn unit_label<Msg>(plan: &Plan<Msg>, unit: Unit) -> String {
    let l = crate::localizations::of();
    match unit {
        Unit::Hours => l.timer_picker_hour_label(plan.hours),
        Unit::Minutes => l.timer_picker_minute_label(plan.minutes),
        Unit::Seconds => l.timer_picker_second_label(plan.seconds),
    }
}

/// A wheel's rows: how many, the one showing, and the step between them.
fn rows<Msg>(plan: &Plan<Msg>, unit: Unit) -> (usize, usize, u32) {
    match unit {
        Unit::Hours => (24, plan.hours as usize, 1),
        Unit::Minutes => (
            (60 / plan.minute_interval) as usize,
            (plan.minutes / plan.minute_interval) as usize,
            plan.minute_interval,
        ),
        Unit::Seconds => (
            (60 / plan.second_interval) as usize,
            (plan.seconds / plan.second_interval) as usize,
            plan.second_interval,
        ),
    }
}

/// The duration a wheel turned to row `i` makes.
fn changed<Msg>(plan: &Plan<Msg>, unit: Unit, i: usize) -> Duration {
    let (_, _, step) = rows(plan, unit);
    let value = i as u32 * step;
    let (h, m, s) = match unit {
        Unit::Hours => (value, plan.minutes, plan.seconds),
        Unit::Minutes => (plan.hours, value, plan.seconds),
        Unit::Seconds => (plan.hours, plan.minutes, value),
    };
    Duration::from_secs(u64::from(h) * 3600 + u64::from(m) * 60 + u64::from(s))
}

/// How far a wheel leans off its column's axis so that, together, the wheels turn about the
/// picker's middle, as the reference works it out.
fn off_axis<Msg>(plan: &Plan<Msg>, start: f32, position: usize, column: f32, total: f32) -> f32 {
    let centre = start + plan.number_width / 2.0;
    let own = 0.5 - centre / column;
    let whole = 0.5 - (centre + column * position as f32) / total;
    (own - whole) * if plan.rtl { -1.0 } else { 1.0 }
}

#[allow(clippy::too_many_arguments)]
fn wheel<Msg: Clone + 'static>(
    plan: &Rc<Plan<Msg>>,
    unit: Unit,
    position: usize,
    start: f32,
    end: f32,
    column: f32,
    total: f32,
    first: bool,
    last: bool,
) -> CupertinoPicker<Msg> {
    let (count, selected, step) = rows(plan, unit);
    let built = plan.clone();
    let mut picker = CupertinoPicker::new(count, plan.extent, move |i| {
        // The number right-aligned in a box as wide as the widest, `start` in.
        let number = Text::styled((i as u32 * step).to_string(), built.number).no_wrap();
        Padding::new(
            InsetsDirectional::new(0.0, end, 0.0, start),
            Aligned::new(
                AlignmentDirectional::CENTER_START,
                Container::new()
                    .width(built.number_width)
                    .child(Aligned::new(AlignmentDirectional::CENTER_END, number)),
            ),
        )
    })
    .centred(false)
    .selected(selected)
    .looping(unit != Unit::Hours)
    .height(plan.height)
    .squeeze(CUPERTINO_DATE_PICKER_SQUEEZE)
    .magnification(CUPERTINO_DATE_PICKER_MAGNIFICATION)
    .off_axis_fraction(off_axis(plan, start, position, column, total))
    .band(
        CupertinoPickerDefaultSelectionOverlay::new()
            .cap_start_edge(first)
            .cap_end_edge(last),
    );
    let said = plan.clone();
    picker = picker.label(move |i| {
        let value = i as u32 * step;
        let l = crate::localizations::of();
        let word = match unit {
            Unit::Hours => l.timer_picker_hour_label(value),
            Unit::Minutes => l.timer_picker_minute_label(value),
            Unit::Seconds => l.timer_picker_second_label(value),
        };
        let _ = &said;
        format!("{value} {word}")
    });
    let sent = plan.clone();
    picker.on_selected_if(move |i| {
        let f = sent.on_changed.as_ref()?;
        Some(f(changed(&sent, unit, i)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localizations::Localizations;
    use crate::{build_ui, Runtime};
    use frus_core::Primitive;

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Timer(Duration),
    }

    fn plan(mode: CupertinoTimerPickerMode, secs: u64) -> Plan<Msg> {
        let units = match mode {
            CupertinoTimerPickerMode::Hm => vec![Unit::Hours, Unit::Minutes],
            CupertinoTimerPickerMode::Ms => vec![Unit::Minutes, Unit::Seconds],
            CupertinoTimerPickerMode::Hms => vec![Unit::Hours, Unit::Minutes, Unit::Seconds],
        };
        Plan {
            units,
            hours: (secs / 3600) as u32,
            minutes: (secs / 60 % 60) as u32,
            seconds: (secs % 60) as u32,
            on_changed: None,
            minute_interval: 1,
            second_interval: 1,
            alignment: AlignmentGeometry::Physical(Alignment::CENTER),
            background: None,
            extent: 32.0,
            height: 216.0,
            number: TextStyle::new(22.3),
            unit: TextStyle::new(17.0),
            number_width: 26.0,
            hour_unit_width: 40.0,
            minute_unit_width: 30.0,
            second_unit_width: 30.0,
            rtl: false,
        }
    }

    fn texts(root: &dyn Widget<Msg>, width: f32) -> Vec<(String, frus_core::Rect)> {
        let ui = build_ui(
            root,
            Size::new(width, 300.0),
            &Runtime::default(),
            &Theme::light(),
        );
        let mut out = Vec::new();
        fn flat(ps: &[Primitive], out: &mut Vec<(String, frus_core::Rect)>) {
            for p in ps {
                match p {
                    Primitive::Layer { primitives, .. } => flat(primitives, out),
                    Primitive::Text { text, position, .. } => out.push((
                        text.to_string(),
                        frus_core::Rect::new(position.x, position.y, 0.0, 0.0),
                    )),
                    _ => {}
                }
            }
        }
        flat(ui.scene().primitives(), &mut out);
        out
    }

    #[test]
    fn each_wheel_sets_its_own_part_of_the_duration() {
        let p = plan(CupertinoTimerPickerMode::Hms, 3600 + 2 * 60 + 3);
        assert_eq!(
            changed(&p, Unit::Hours, 5),
            Duration::from_secs(5 * 3600 + 123)
        );
        assert_eq!(
            changed(&p, Unit::Minutes, 59),
            Duration::from_secs(3600 + 59 * 60 + 3)
        );
        assert_eq!(
            changed(&p, Unit::Seconds, 0),
            Duration::from_secs(3600 + 120)
        );
        assert_eq!(rows(&p, Unit::Hours), (24, 1, 1));
        let mut stepped = plan(CupertinoTimerPickerMode::Hm, 25 * 60);
        stepped.minute_interval = 5;
        assert_eq!(rows(&stepped, Unit::Minutes), (12, 5, 5));
        assert_eq!(
            changed(&stepped, Unit::Minutes, 7),
            Duration::from_secs(35 * 60)
        );
    }

    #[test]
    fn the_columns_share_the_room_as_the_platform_does() {
        // Three wheels, 114 each: the hour 30 in from the start and the second 30 in from
        // the end, the minute in the middle of its column.
        let p = plan(CupertinoTimerPickerMode::Hms, 0);
        let pads = paddings(&p, 114.0);
        assert_eq!(pads[0].0, MIN_EDGE);
        assert_eq!(pads[2].1, MIN_EDGE);
        let minute = 26.0 + UNIT_GAP + 30.0;
        assert_eq!(pads[1], ((114.0 - minute) / 2.0, (114.0 - minute) / 2.0));
        // Two wheels, 160 each: each column's content against the middle, 4 from it.
        let two = plan(CupertinoTimerPickerMode::Hm, 0);
        let pads = paddings(&two, 160.0);
        let hour = 26.0 + UNIT_GAP + 40.0;
        assert_eq!(pads[0], (160.0 - hour - HALF_GAP, HALF_GAP));
        // The outer wheels lean out, the first towards the start; the middle one barely.
        let first = off_axis(&p, MIN_EDGE, 0, 114.0, 342.0);
        let middle = off_axis(&p, pads_minute_start(&p), 1, 114.0, 342.0);
        assert!(first < 0.0, "{first}");
        assert!(middle.abs() < first.abs() / 2.0, "{middle} against {first}");
        let mut rtl = plan(CupertinoTimerPickerMode::Hms, 0);
        rtl.rtl = true;
        assert!(off_axis(&rtl, MIN_EDGE, 0, 114.0, 342.0) > 0.0);
    }

    fn pads_minute_start(p: &Plan<Msg>) -> f32 {
        paddings(p, 114.0)[1].0
    }

    #[test]
    fn the_units_are_said_in_the_reader_s_words() {
        let en = crate::localizations::English;
        assert_eq!(en.timer_picker_hour_label(1), "hour");
        assert_eq!(en.timer_picker_hour_label(2), "hours");
        assert_eq!(en.timer_picker_minute_label(5), "min.");
        assert_eq!(
            crate::localizations::French.timer_picker_hour_label(0),
            "heure"
        );
        assert_eq!(
            crate::localizations::Japanese.timer_picker_second_label(3),
            "秒"
        );
    }

    #[test]
    fn it_draws_its_numbers_and_their_units() {
        let picker: CupertinoTimerPicker<Msg> =
            CupertinoTimerPicker::new(Duration::from_secs(3600 + 30 * 60 + 15))
                .on_changed(Msg::Timer);
        let shown = texts(&picker, 400.0);
        for word in ["1", "30", "15", "hour", "min.", "sec."] {
            assert!(shown.iter().any(|(t, _)| t == word), "{word} in {shown:?}");
        }
        // Each unit sits to the end of its number, in the middle row's band.
        let at = |label: &str| shown.iter().find(|(t, _)| t == label).unwrap().1;
        assert!(at("hour").x > at("1").x, "{shown:?}");
        assert!((at("hour").y - 108.0).abs() < 16.0, "{shown:?}");
        // 342 wide, in the middle of 400.
        let minutes = at("min.");
        assert!(minutes.x > 29.0 + 114.0, "{minutes:?}");
    }
}

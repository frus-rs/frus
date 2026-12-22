// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`TimePickerDialog`]: the full **modal time picker** (milestone 991) — a clock dial or two
//! text fields, an hour and a minute, AM and PM — over [`TimePickerModel`], the state it keeps.
//!
//! Like the date picker it is **controlled**. The application keeps a `TimePickerModel`
//! while the picker is open (an `Option` in its state: `Some` is open), hands each
//! [`TimePickerEvent`] the picker sends back to [`TimePickerModel::update`], and acts on the
//! [`TimePickerOutcome`] that comes back when the person confirms or cancels:
//!
//! ```
//! use frus_widgets::{Text, TimePickerDialog, TimePickerEvent, TimePickerModel, TimePickerOutcome};
//!
//! #[derive(Clone)]
//! enum Msg { Picker(TimePickerEvent) }
//!
//! let mut picker = Some(TimePickerModel::new(9, 30));
//! // In the view:
//! let _screen = TimePickerDialog::new(picker.as_ref(), Msg::Picker).body(Text::new("…"));
//! // In the update:
//! if let Some(model) = &mut picker {
//!     model.update(TimePickerEvent::StepHour(2));
//!     if let Some(TimePickerOutcome::Picked { hour, minute }) = model.update(TimePickerEvent::Confirm) {
//!         assert_eq!((hour, minute), (11, 30));
//!         picker = None;
//!     }
//! }
//! ```
//!
//! The clock is the reader's: twelve hours with AM and PM where their language tells time
//! that way, twenty-four on two rings where it does not
//! ([`Localizations::uses_24_hour_clock`](crate::Localizations::uses_24_hour_clock)), and
//! [`TimePickerModel::use_24_hour`] says otherwise for one picker. The time sent back is
//! always on the twenty-four hour clock.
//!
//! The hour and the minute boxes are what the keyboard and a screen reader use: each is a
//! focusable slider, right and left move it by one (as a screen reader's increment and
//! decrement do, which arrive as those arrows), up and down move the focus as they do
//! around any slider, and Enter or Space puts it on the dial. The dial itself is for the
//! pointer, as the reference's is.

use std::f32::consts::TAU;
use std::rc::Rc;

use frus_core::{
    BorderRadius, ClipShape, Color, Insets, LayerFilter, Path, Point, Primitive, Rect,
    ResolvedTextStyle, Scene,
};
use frus_layout::{Align, Dimension, FlexDirection, Justify, Style};

use crate::flex::Flex;
use crate::interaction::Status;
use crate::text::Text;
use crate::theme::Theme;
use crate::widget::Widget;

// ---------------------------------------------------------------------------------------
// The model
// ---------------------------------------------------------------------------------------

/// Whether the picker shows its dial or two text fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimePickerMode {
    /// The clock dial.
    #[default]
    Dial,
    /// An hour field and a minute field.
    Input,
}

/// What the dial shows: the hours or the minutes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeDialMode {
    /// The hours, twelve to a ring.
    #[default]
    Hour,
    /// The minutes, marked every five.
    Minute,
}

/// Something the person did in a [`TimePickerDialog`]; hand it to
/// [`TimePickerModel::update`]. Hours are always on the twenty-four hour clock.
#[derive(Clone, Debug, PartialEq)]
pub enum TimePickerEvent {
    /// The hour box was tapped: the dial shows the hours.
    ShowHours,
    /// The minute box was tapped: the dial shows the minutes.
    ShowMinutes,
    /// The dial was pressed or dragged to this time. The dial keeps showing what it shows.
    Dial {
        /// The hour under the finger.
        hour: u32,
        /// The minute under the finger.
        minute: u32,
    },
    /// A tap on the dial picked this time, the minutes rounded to five. After an hour, the
    /// dial moves on to the minutes.
    DialTap {
        /// The hour tapped.
        hour: u32,
        /// The minute tapped.
        minute: u32,
    },
    /// A drag on the dial ended. After an hour, the dial moves on to the minutes.
    DialReleased,
    /// AM (`false`) or PM (`true`) was picked.
    Period(bool),
    /// The hour moved by this many hours: the arrows on the hour box, a screen reader.
    /// It stays in its half of the day on a twelve-hour clock.
    StepHour(i32),
    /// The minute moved by this many minutes.
    StepMinute(i32),
    /// The dial / text field switch.
    ToggleMode,
    /// The hour field now reads this.
    HourInput(String),
    /// The minute field now reads this.
    MinuteInput(String),
    /// OK.
    Confirm,
    /// Cancel, the scrim, or Escape.
    Cancel,
}

/// How a time picker ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimePickerOutcome {
    /// A time was confirmed, on the twenty-four hour clock.
    Picked {
        /// `0..=23`.
        hour: u32,
        /// `0..=59`.
        minute: u32,
    },
    /// The picker was dismissed.
    Cancelled,
}

/// What an open [`TimePickerDialog`] keeps between frames: the time, the mode, what the dial
/// shows, what has been typed.
#[derive(Clone, Debug, PartialEq)]
pub struct TimePickerModel {
    /// The hour picked so far, `0..=23`.
    pub hour: u32,
    /// The minute picked so far, `0..=59`.
    pub minute: u32,
    /// Dial or text fields.
    pub mode: TimePickerMode,
    /// What the dial shows.
    pub dial: TimeDialMode,
    /// A twenty-four hour clock on two rings, rather than twelve hours and AM / PM.
    pub use_24_hour: bool,
    /// The hour field.
    pub hour_input: String,
    /// The minute field.
    pub minute_input: String,
    /// What is wrong with what was typed, once confirmed.
    pub error: Option<String>,
}

impl TimePickerModel {
    /// A picker opened on `hour` (`0..=23`) and `minute` (`0..=59`), on the reader's clock.
    pub fn new(hour: u32, minute: u32) -> Self {
        let mut model = Self {
            hour: hour.min(23),
            minute: minute.min(59),
            mode: TimePickerMode::Dial,
            dial: TimeDialMode::Hour,
            use_24_hour: crate::localizations::of().uses_24_hour_clock(),
            hour_input: String::new(),
            minute_input: String::new(),
            error: None,
        };
        model.refresh_inputs();
        model
    }

    /// Twenty-four hours on two rings (`true`) or twelve and AM / PM (`false`), whatever the
    /// reader's language does.
    pub fn use_24_hour(mut self, use_24_hour: bool) -> Self {
        self.use_24_hour = use_24_hour;
        self.refresh_inputs();
        self
    }

    /// Opens in the text fields rather than on the dial.
    pub fn input_mode(mut self) -> Self {
        self.mode = TimePickerMode::Input;
        self
    }

    /// Whether the time is in the afternoon.
    pub fn is_pm(&self) -> bool {
        self.hour >= 12
    }

    /// The hour as the boxes write it: `09` on a twenty-four hour clock, `9` on a twelve.
    pub fn hour_text(&self) -> String {
        if self.use_24_hour {
            format!("{:02}", self.hour)
        } else {
            crate::timepicker::digit12(self.hour).to_string()
        }
    }

    /// The minute as the boxes write it: `05`.
    pub fn minute_text(&self) -> String {
        format!("{:02}", self.minute)
    }

    fn refresh_inputs(&mut self) {
        self.hour_input = self.hour_text();
        self.minute_input = self.minute_text();
    }

    /// A typed hour, on this picker's clock, read into the twenty-four hour one.
    fn parse_hour(&self, text: &str) -> Option<u32> {
        let n: u32 = text.trim().parse().ok()?;
        if self.use_24_hour {
            (n < 24).then_some(n)
        } else {
            (1..=12)
                .contains(&n)
                .then(|| n % 12 + if self.is_pm() { 12 } else { 0 })
        }
    }

    fn parse_minute(text: &str) -> Option<u32> {
        let n: u32 = text.trim().parse().ok()?;
        (n < 60).then_some(n)
    }

    /// Applies one event; returns how the picker ended, if it did.
    ///
    /// ```
    /// use frus_widgets::{TimeDialMode, TimePickerEvent, TimePickerModel, TimePickerOutcome};
    /// let mut m = TimePickerModel::new(9, 0).use_24_hour(false);
    /// m.update(TimePickerEvent::DialTap { hour: 4, minute: 0 });
    /// assert_eq!(m.dial, TimeDialMode::Minute, "after the hour, the minutes");
    /// m.update(TimePickerEvent::Period(true));
    /// assert_eq!(
    ///     m.update(TimePickerEvent::Confirm),
    ///     Some(TimePickerOutcome::Picked { hour: 16, minute: 0 })
    /// );
    /// ```
    pub fn update(&mut self, event: TimePickerEvent) -> Option<TimePickerOutcome> {
        match event {
            TimePickerEvent::ShowHours => self.dial = TimeDialMode::Hour,
            TimePickerEvent::ShowMinutes => self.dial = TimeDialMode::Minute,
            TimePickerEvent::Dial { hour, minute } => self.set(hour, minute),
            TimePickerEvent::DialTap { hour, minute } => {
                self.set(hour, minute);
                self.dial = TimeDialMode::Minute;
            }
            TimePickerEvent::DialReleased => self.dial = TimeDialMode::Minute,
            TimePickerEvent::Period(pm) => {
                let hour = self.hour % 12 + if pm { 12 } else { 0 };
                self.set(hour, self.minute);
            }
            TimePickerEvent::StepHour(n) => {
                let hour = if self.use_24_hour {
                    (self.hour as i32 + n).rem_euclid(24) as u32
                } else {
                    let offset = if self.is_pm() { 12 } else { 0 };
                    offset + ((self.hour % 12) as i32 + n).rem_euclid(12) as u32
                };
                self.set(hour, self.minute);
            }
            TimePickerEvent::StepMinute(n) => {
                let minute = (self.minute as i32 + n).rem_euclid(60) as u32;
                self.set(self.hour, minute);
            }
            TimePickerEvent::ToggleMode => {
                self.mode = match self.mode {
                    TimePickerMode::Dial => {
                        self.refresh_inputs();
                        TimePickerMode::Input
                    }
                    TimePickerMode::Input => {
                        // What was typed, if it reads, is what the dial shows.
                        if let (Some(h), Some(m)) = (
                            self.parse_hour(&self.hour_input),
                            Self::parse_minute(&self.minute_input),
                        ) {
                            self.hour = h;
                            self.minute = m;
                        }
                        self.dial = TimeDialMode::Hour;
                        TimePickerMode::Dial
                    }
                };
                self.error = None;
            }
            TimePickerEvent::HourInput(text) => {
                if let Some(h) = self.parse_hour(&text) {
                    self.hour = h;
                }
                self.hour_input = text;
                self.error = None;
            }
            TimePickerEvent::MinuteInput(text) => {
                if let Some(m) = Self::parse_minute(&text) {
                    self.minute = m;
                }
                self.minute_input = text;
                self.error = None;
            }
            TimePickerEvent::Confirm => return self.confirm(),
            TimePickerEvent::Cancel => return Some(TimePickerOutcome::Cancelled),
        }
        None
    }

    /// Sets the time, and the fields with it.
    fn set(&mut self, hour: u32, minute: u32) {
        self.hour = hour.min(23);
        self.minute = minute.min(59);
        self.refresh_inputs();
        self.error = None;
    }

    fn confirm(&mut self) -> Option<TimePickerOutcome> {
        if self.mode == TimePickerMode::Input {
            match (
                self.parse_hour(&self.hour_input),
                Self::parse_minute(&self.minute_input),
            ) {
                (Some(hour), Some(minute)) => {
                    self.hour = hour;
                    self.minute = minute;
                }
                _ => {
                    self.error = Some(crate::localizations::of().invalid_time_label().to_string());
                    return None;
                }
            }
        }
        Some(TimePickerOutcome::Picked {
            hour: self.hour,
            minute: self.minute,
        })
    }
}

// ---------------------------------------------------------------------------------------
// The dial
// ---------------------------------------------------------------------------------------

/// The dial's side (the reference's `dialSize`).
pub const TIME_PICKER_DIAL_SIZE: f32 = 256.0;
/// How far in from the dial's rim the outer ring of figures sits.
const DIAL_PADDING: f32 = 28.0;
/// How far in from the outer ring the inner one sits, on a twenty-four hour dial.
const INNER_DIAL_OFFSET: f32 = 28.0;
/// The circle at the hand's tip.
const SELECTOR_RADIUS: f32 = 24.0;
/// The dot the hand turns about.
const CENTER_RADIUS: f32 = 4.0;
/// The hand's width.
const HAND_WIDTH: f32 = 2.0;

/// What the dial needs of the model to draw itself and read a point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DialState {
    hour: u32,
    minute: u32,
    dial: TimeDialMode,
    use_24_hour: bool,
}

impl DialState {
    fn of(model: &TimePickerModel) -> Self {
        Self {
            hour: model.hour,
            minute: model.minute,
            dial: model.dial,
            use_24_hour: model.use_24_hour,
        }
    }

    /// The radii of the outer and the inner ring of figures, on a dial `side` across.
    fn rings(side: f32) -> (f32, f32) {
        let outer = (side * 0.5 - DIAL_PADDING).max(0.0);
        (outer, (outer - INNER_DIAL_OFFSET).max(0.0))
    }

    /// The time at `point` (from the dial's corner) on a dial `side` across. A tap rounds
    /// the minutes to five, as the reference does; a drag does not.
    fn time_at(&self, point: Point, side: f32, round_minutes: bool) -> (u32, u32) {
        let c = side * 0.5;
        let (dx, dy) = (point.x - c, point.y - c);
        // Clockwise from twelve o'clock, as a fraction of a turn.
        let turn = (dx.atan2(-dy) / TAU).rem_euclid(1.0);
        match self.dial {
            TimeDialMode::Hour => {
                let on_ring = ((turn * 12.0).round() as u32) % 12;
                let hour = if self.use_24_hour {
                    // The inner ring is the afternoon: nearer it than the outer one.
                    let (outer, inner) = Self::rings(side);
                    let between = (dx.hypot(dy) - inner) / (outer - inner).max(1.0);
                    on_ring + if between < 0.5 { 12 } else { 0 }
                } else {
                    on_ring + if self.hour >= 12 { 12 } else { 0 }
                };
                (hour, self.minute)
            }
            TimeDialMode::Minute => {
                let mut minute = ((turn * 60.0).round() as u32) % 60;
                if round_minutes {
                    minute = ((minute + 2) / 5 * 5) % 60;
                }
                (self.hour, minute)
            }
        }
    }

    /// Where the hand points, as a fraction of a turn clockwise from twelve, and whether
    /// it reaches only the inner ring.
    fn hand(&self) -> (f32, bool) {
        match self.dial {
            TimeDialMode::Hour => (
                (self.hour % 12) as f32 / 12.0,
                self.use_24_hour && self.hour >= 12,
            ),
            TimeDialMode::Minute => (self.minute as f32 / 60.0, false),
        }
    }

    /// The figures around the dial: their words, where they sit as a fraction of a turn,
    /// and whether on the inner ring.
    fn labels(&self) -> Vec<(String, f32, bool)> {
        let mut labels = Vec::with_capacity(24);
        match self.dial {
            TimeDialMode::Hour if self.use_24_hour => {
                for i in 0..12u32 {
                    let outer = if i == 0 {
                        "00".to_string()
                    } else {
                        i.to_string()
                    };
                    labels.push((outer, i as f32 / 12.0, false));
                    labels.push(((i + 12).to_string(), i as f32 / 12.0, true));
                }
            }
            TimeDialMode::Hour => {
                for i in 0..12u32 {
                    let label = if i == 0 { 12 } else { i };
                    labels.push((label.to_string(), i as f32 / 12.0, false));
                }
            }
            TimeDialMode::Minute => {
                for i in 0..12u32 {
                    labels.push((format!("{:02}", i * 5), i as f32 / 12.0, false));
                }
            }
        }
        labels
    }
}

/// The point a fraction of a turn clockwise from twelve, `radius` from `center`.
fn on_circle(center: Point, radius: f32, turn: f32) -> Point {
    let a = turn * TAU;
    Point::new(center.x + radius * a.sin(), center.y - radius * a.cos())
}

/// The clock dial: a disc, its figures, a hand to the time.
struct Dial<Msg> {
    state: DialState,
    on: Rc<dyn Fn(TimePickerEvent) -> Msg>,
}

impl<Msg> Dial<Msg> {
    fn paint_labels(
        &self,
        scene: &mut Scene,
        center: Point,
        rings: (f32, f32),
        style: &ResolvedTextStyle,
        color: Color,
    ) {
        for (label, turn, inner) in self.state.labels() {
            let at = on_circle(center, if inner { rings.1 } else { rings.0 }, turn);
            let size = frus_text::measure_resolved(&label, style);
            scene.text(
                Point::new(at.x - size.width * 0.5, at.y - style.line_height() * 0.5),
                label,
                style,
                color,
            );
        }
    }
}

impl<Msg: Clone> Widget<Msg> for Dial<Msg> {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(TIME_PICKER_DIAL_SIZE),
            height: Dimension::Length(TIME_PICKER_DIAL_SIZE),
            flex_shrink: 0.0,
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let t = theme.widgets.time_picker;
        let o = status.opacity;
        let side = bounds.width.min(bounds.height);
        let disc = Rect::new(
            bounds.x + (bounds.width - side) * 0.5,
            bounds.y + (bounds.height - side) * 0.5,
            side,
            side,
        );
        let center = Point::new(disc.x + side * 0.5, disc.y + side * 0.5);
        let background = t
            .dial_background_color
            .unwrap_or(theme.scheme.surface_container_highest);
        scene.draw_rect(
            disc,
            background.fade(o),
            side * 0.5,
            0.0,
            Color::TRANSPARENT,
        );
        let rings = DialState::rings(side);
        let style = crate::timepicker::dial_style(None, Some(theme));
        let ink = t.dial_text_color.unwrap_or(theme.scheme.on_surface);
        let selected_ink = t
            .dial_selected_text_color
            .unwrap_or(theme.scheme.on_primary);
        self.paint_labels(scene, center, rings, &style, ink.fade(o));

        // The hand: a dot at the centre, a line, a circle at the tip over the figure.
        let hand = t.dial_hand_color.unwrap_or(theme.scheme.primary).fade(o);
        let (turn, inner) = self.state.hand();
        let tip = on_circle(center, if inner { rings.1 } else { rings.0 }, turn);
        let dot = |at: Point, r: f32| Rect::new(at.x - r, at.y - r, r * 2.0, r * 2.0);
        scene.draw_rect(
            dot(center, CENTER_RADIUS),
            hand,
            CENTER_RADIUS,
            0.0,
            Color::TRANSPARENT,
        );
        scene.stroke_path(&Path::new().move_to(center).line_to(tip), hand, HAND_WIDTH);
        let selector = dot(tip, SELECTOR_RADIUS);
        scene.draw_rect(selector, hand, SELECTOR_RADIUS, 0.0, Color::TRANSPARENT);
        // A minute between the marks has no figure under the circle: a small dot says
        // where the hand points.
        if self.state.dial == TimeDialMode::Minute && !self.state.minute.is_multiple_of(5) {
            scene.draw_rect(
                dot(tip, 2.0),
                selected_ink.fade(o),
                2.0,
                0.0,
                Color::TRANSPARENT,
            );
        }
        // The figures again, in the circle's ink and clipped to it: a figure half under the
        // circle is half in each ink, as the reference draws it.
        let mut inner_scene = Scene::new();
        inner_scene.set_clip(scene.current_clip());
        inner_scene.set_owner(scene.current_owner());
        self.paint_labels(
            &mut inner_scene,
            center,
            rings,
            &style,
            selected_ink.fade(o),
        );
        scene.push_primitive(Primitive::Layer {
            primitives: inner_scene.primitives().to_vec(),
            opacity: 1.0,
            clip: selector,
            clip_shape: ClipShape::Oval,
            transform: None,
            filter: LayerFilter::NONE,
            owner: scene.current_owner(),
        });
    }

    /// Only here so that a press on the dial is a press: the tap itself is
    /// [`positional_click`](Self::positional_click)'s.
    fn on_click(&self) -> Option<Msg> {
        Some((self.on)(TimePickerEvent::DialReleased))
    }

    fn positional_click(&self, x: f32, y: f32, width: f32, height: f32) -> Option<Msg> {
        let side = width.min(height);
        let local = Point::new(x - (width - side) * 0.5, y - (height - side) * 0.5);
        let (hour, minute) = self.state.time_at(local, side, true);
        Some((self.on)(TimePickerEvent::DialTap { hour, minute }))
    }

    fn pan_axis(&self) -> Option<crate::PanAxis> {
        Some(crate::PanAxis::Free)
    }

    fn on_pan(&self, event: crate::PanEvent) -> Option<Msg> {
        match event {
            crate::PanEvent::Start { local } | crate::PanEvent::Update { local, .. } => {
                let (hour, minute) = self.state.time_at(local, TIME_PICKER_DIAL_SIZE, false);
                Some((self.on)(TimePickerEvent::Dial { hour, minute }))
            }
            crate::PanEvent::End { .. } => Some((self.on)(TimePickerEvent::DialReleased)),
        }
    }

    /// Out of the focus order and out of the accessibility tree, as the reference's: the
    /// hour and minute boxes are the way in without a pointer.
    fn focusable(&self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------------------
// The hour and minute boxes, AM and PM
// ---------------------------------------------------------------------------------------

/// The hour or the minute, in big figures: on the dial, the switch between hours and
/// minutes; for the keyboard and a screen reader, a slider.
struct HourMinuteBox<Msg> {
    text: String,
    selected: bool,
    height: f32,
    /// What a screen reader is told it is, and its range: `(min, value, max)`.
    spoken: String,
    range: (f32, f32, f32),
    message: Msg,
    /// What right and left send: one later, one earlier.
    later: Msg,
    earlier: Msg,
}

impl<Msg: Clone> Widget<Msg> for HourMinuteBox<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_grow: 1.0,
            flex_basis: Dimension::Length(0.0),
            height: Dimension::Length(self.height),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let t = theme.widgets.time_picker;
        let o = status.opacity;
        let (base, ink) = if self.selected {
            (
                t.hour_minute_selected_color
                    .unwrap_or(theme.scheme.primary_container),
                t.hour_minute_selected_text_color
                    .unwrap_or(theme.scheme.on_primary_container),
            )
        } else {
            (
                t.hour_minute_color
                    .unwrap_or(theme.scheme.surface_container_highest),
                t.hour_minute_text_color.unwrap_or(theme.scheme.on_surface),
            )
        };
        let fill = theme.state_layer(base, ink, &status);
        scene.draw_rect(bounds, fill.fade(o), 8.0, 0.0, Color::TRANSPARENT);
        let style = t
            .hour_minute_text_style
            .unwrap_or(theme.text.display_large)
            .resolved();
        let w = frus_text::measure_resolved(&self.text, &style).width;
        scene.text(
            Point::new(
                bounds.x + (bounds.width - w) * 0.5,
                bounds.y + (bounds.height - style.line_height()) * 0.5,
            ),
            self.text.clone(),
            &style,
            ink.fade(o),
        );
    }

    fn on_click(&self) -> Option<Msg> {
        Some(self.message.clone())
    }

    fn focusable(&self) -> bool {
        true
    }

    /// Right is one later and left one earlier, in either direction of the text: the
    /// figures are a clock, not a line of words. A slider's keys, so a screen reader's
    /// increment and decrement reach the same place.
    fn on_key(&self, key: &crate::interaction::Key) -> crate::interaction::KeyResponse<Msg> {
        use crate::interaction::{Key, KeyResponse};
        match key {
            Key::Right { .. } => KeyResponse::Handled(Some(self.later.clone())),
            Key::Left { .. } => KeyResponse::Handled(Some(self.earlier.clone())),
            _ => KeyResponse::Ignored,
        }
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        let (min, value, max) = self.range;
        Some(
            frus_core::SemanticsProperties::new(frus_core::Role::Slider)
                .label(self.spoken.clone())
                .value(self.text.clone())
                .range(min, value, max),
        )
    }
}

/// The ":" between the hour and the minute.
fn separator<Msg: Clone + 'static>(height: f32, theme: &Theme) -> crate::Container<Msg> {
    let style = theme.text.display_large;
    crate::Container::new()
        .width(24.0)
        .height(height)
        .alignment(frus_core::Alignment::CENTER)
        .child(Text::styled(":", style).color(theme.scheme.on_surface))
}

/// AM over PM, in one outlined box.
struct DayPeriod<Msg> {
    pm: bool,
    height: f32,
    children: Vec<Box<dyn Widget<Msg>>>,
}

/// One half of the [`DayPeriod`] box.
struct PeriodHalf<Msg> {
    label: String,
    selected: bool,
    /// The lower half: its corners are the box's bottom ones.
    lower: bool,
    message: Msg,
}

/// The AM / PM box's corners.
const PERIOD_RADIUS: f32 = 8.0;
/// Its width (the reference's `dayPeriodPortraitSize`).
const PERIOD_WIDTH: f32 = 52.0;

impl<Msg: Clone> Widget<Msg> for DayPeriod<Msg> {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(PERIOD_WIDTH),
            height: Dimension::Length(self.height),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let t = theme.widgets.time_picker;
        let o = status.opacity;
        let half = bounds.height * 0.5;
        let picked = Rect::new(
            bounds.x,
            bounds.y + if self.pm { half } else { 0.0 },
            bounds.width,
            half,
        );
        let fill = t
            .day_period_color
            .unwrap_or(theme.scheme.tertiary_container);
        scene.draw_rect(
            picked,
            fill.fade(o),
            half_radius(self.pm),
            0.0,
            Color::TRANSPARENT,
        );
        let line = t.day_period_border_color.unwrap_or(theme.scheme.outline);
        scene.draw_rect(bounds, Color::TRANSPARENT, PERIOD_RADIUS, 1.0, line.fade(o));
        scene.fill_rect(
            Rect::new(bounds.x, bounds.y + half - 0.5, bounds.width, 1.0),
            line.fade(o),
        );
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }
}

/// The corners of one half of the AM / PM box.
fn half_radius(lower: bool) -> BorderRadius {
    let r = PERIOD_RADIUS;
    if lower {
        BorderRadius {
            top_left: 0.0,
            top_right: 0.0,
            bottom_right: r,
            bottom_left: r,
        }
    } else {
        BorderRadius {
            top_left: r,
            top_right: r,
            bottom_right: 0.0,
            bottom_left: 0.0,
        }
    }
}

impl<Msg: Clone> Widget<Msg> for PeriodHalf<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_grow: 1.0,
            flex_basis: Dimension::Length(0.0),
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let t = theme.widgets.time_picker;
        let o = status.opacity;
        let ink = if self.selected {
            t.day_period_selected_text_color
                .unwrap_or(theme.scheme.on_tertiary_container)
        } else {
            t.day_period_text_color
                .unwrap_or(theme.scheme.on_surface_variant)
        };
        let wash = theme.state_layer(Color::TRANSPARENT, ink, &status);
        if wash.a > 0.0 {
            scene.draw_rect(
                bounds,
                wash.fade(o),
                half_radius(self.lower),
                0.0,
                Color::TRANSPARENT,
            );
        }
        let style = theme.text.title_medium.resolved();
        let w = frus_text::measure_resolved(&self.label, &style).width;
        scene.text(
            Point::new(
                bounds.x + (bounds.width - w) * 0.5,
                bounds.y + (bounds.height - style.line_height()) * 0.5,
            ),
            self.label.clone(),
            &style,
            ink.fade(o),
        );
    }

    fn on_click(&self) -> Option<Msg> {
        Some(self.message.clone())
    }

    fn focusable(&self) -> bool {
        true
    }

    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        Some(
            frus_core::SemanticsProperties::new(frus_core::Role::Button)
                .label(self.label.clone())
                .toggled(self.selected),
        )
    }
}

fn day_period<Msg: Clone + 'static>(
    model: &TimePickerModel,
    on: &Rc<dyn Fn(TimePickerEvent) -> Msg>,
    height: f32,
) -> DayPeriod<Msg> {
    let l10n = crate::localizations::of();
    let pm = model.is_pm();
    DayPeriod {
        pm,
        height,
        children: vec![
            Box::new(PeriodHalf {
                label: l10n.ante_meridiem_label().to_string(),
                selected: !pm,
                lower: false,
                message: on(TimePickerEvent::Period(false)),
            }),
            Box::new(PeriodHalf {
                label: l10n.post_meridiem_label().to_string(),
                selected: pm,
                lower: true,
                message: on(TimePickerEvent::Period(true)),
            }),
        ],
    }
}

// ---------------------------------------------------------------------------------------
// The dialog
// ---------------------------------------------------------------------------------------

/// The dialog's width: the dial's 256, twelve on each side of it, and the dialog's
/// padding of 24.
pub const TIME_PICKER_WIDTH: f32 = 328.0;

/// **How far a time picker is held off the window's edges**, unless said otherwise: sixteen
/// across and twenty-four down, the reference's, so that the dialog fits a phone's window.
pub const TIME_PICKER_INSET_PADDING: Insets = Insets {
    top: 24.0,
    right: 16.0,
    bottom: 24.0,
    left: 16.0,
};

/// The time picker theme's inset, then [`TIME_PICKER_INSET_PADDING`].
fn themed_inset(theme: Option<&Theme>) -> Insets {
    theme
        .and_then(|t| t.widgets.time_picker.inset_padding)
        .unwrap_or(TIME_PICKER_INSET_PADDING)
}

/// The hour and minute boxes' height on the dial, and in the text fields.
const BOX_HEIGHT: f32 = 80.0;
const INPUT_HEIGHT: f32 = 72.0;

/// The full modal time picker: a heading, the hour and minute in big figures with AM / PM,
/// a clock dial or two text fields, a switch between them, and Cancel / OK.
///
/// ```
/// use frus_widgets::{TimePickerDialog, TimePickerModel};
/// let model = TimePickerModel::new(14, 5);
/// let _picker: TimePickerDialog<()> = TimePickerDialog::new(Some(&model), |_| ());
/// ```
///
/// [`body`](Self::body) puts it in a modal [`Dialog`](crate::Dialog) over a screen; on its
/// own it is the panel. **Themed** through
/// [`TimePickerTheme`](crate::TimePickerTheme) (`theme.widgets.time_picker`).
pub struct TimePickerDialog<Msg = crate::callback::Callback> {
    open: bool,
    children: Vec<Box<dyn Widget<Msg>>>,
    dismiss: Option<Msg>,
    inset_padding: Option<Insets>,
}

impl<Msg: Clone + 'static> TimePickerDialog<Msg> {
    /// The picker for `model` (`None` builds a closed picker), sending what the person does
    /// through `on_event`.
    pub fn new<R: crate::callback::IntoMsg<Msg>>(
        model: Option<&TimePickerModel>,
        on_event: impl Fn(TimePickerEvent) -> R + 'static,
    ) -> Self {
        let on: Rc<dyn Fn(TimePickerEvent) -> Msg> = Rc::new(crate::callback::handler1(on_event));
        let Some(model) = model else {
            return Self {
                open: false,
                children: Vec::new(),
                dismiss: None,
                inset_padding: None,
            };
        };
        let dismiss = Some(on(TimePickerEvent::Cancel));
        let panel = crate::themebuilder::ThemeBuilder::boxed({
            let model = model.clone();
            move |theme| Box::new(panel(&model, &on, theme))
        });
        Self {
            open: true,
            children: vec![Box::new(panel)],
            dismiss,
            inset_padding: None,
        }
    }

    /// How far the dialog is held off the window's edges, over the time picker theme's and
    /// [`TIME_PICKER_INSET_PADDING`].
    #[must_use]
    pub fn inset_padding(mut self, padding: Insets) -> Self {
        self.inset_padding = Some(padding);
        self
    }

    /// The picker as a modal dialog over `body`.
    ///
    /// ```
    /// use frus_widgets::{Text, TimePickerDialog, TimePickerModel};
    /// let model = TimePickerModel::new(14, 5);
    /// let _screen = TimePickerDialog::<()>::new(Some(&model), |_| ()).body(Text::new("Page"));
    /// ```
    pub fn body(self, body: impl Widget<Msg> + 'static) -> crate::Dialog<Msg> {
        let mut dialog = crate::Dialog::new(self.open)
            .min_width(TIME_PICKER_WIDTH)
            .max_width(TIME_PICKER_WIDTH);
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

/// The panel: heading, the time, the dial or the fields, the actions.
fn panel<Msg: Clone + 'static>(
    model: &TimePickerModel,
    on: &Rc<dyn Fn(TimePickerEvent) -> Msg>,
    theme: &Theme,
) -> Flex<Msg> {
    let t = theme.widgets.time_picker;
    let l10n = crate::localizations::of();
    let input = model.mode == TimePickerMode::Input;
    let help = if input {
        l10n.time_picker_input_title()
    } else {
        l10n.time_picker_dial_title()
    };
    let help_style = t.help_text_style.unwrap_or(theme.text.label_medium);
    let mut col = Flex::column().padding(24.0).child(
        Flex::row()
            .padding_each(0.0, 0.0, 12.0, 0.0)
            .child(Text::styled(help, help_style).color(theme.scheme.on_surface_variant)),
    );
    col = if input {
        col.child(input_body(model, on, theme))
    } else {
        col.child(dial_header(model, on, theme)).child(
            Flex::row()
                .justify(Justify::Center)
                .padding_each(28.0, 12.0, 0.0, 12.0)
                .child(Dial {
                    state: DialState::of(model),
                    on: on.clone(),
                }),
        )
    };
    let toggle = crate::IconButton::new(if input {
        crate::icons::Icons::ACCESS_TIME
    } else {
        crate::icons::Icons::KEYBOARD
    })
    .label(if input {
        l10n.dial_mode_label()
    } else {
        l10n.input_time_mode_label()
    })
    .icon_color(t.entry_mode_icon_color.unwrap_or(theme.scheme.on_surface))
    .on_press(on(TimePickerEvent::ToggleMode));
    let ok = crate::Button::new(l10n.ok_button_label())
        .variant(crate::button::Variant::Text)
        .on_press(on(TimePickerEvent::Confirm));
    let cancel = crate::Button::new(l10n.cancel_button_label())
        .variant(crate::button::Variant::Text)
        .on_press(on(TimePickerEvent::Cancel));
    col.child(
        Flex::row()
            .align(Align::Center)
            .padding_each(16.0, 0.0, 0.0, 0.0)
            .child(toggle)
            .child(Flex::row().flex(1.0))
            .child(cancel)
            .child(Flex::row().width(8.0))
            .child(ok),
    )
}

/// The hour and minute in figures, a ":" between them, AM / PM beside them.
fn dial_header<Msg: Clone + 'static>(
    model: &TimePickerModel,
    on: &Rc<dyn Fn(TimePickerEvent) -> Msg>,
    theme: &Theme,
) -> Flex<Msg> {
    let l10n = crate::localizations::of();
    let (hour_range, hour_value) = if model.use_24_hour {
        ((0.0, 23.0), model.hour as f32)
    } else {
        ((1.0, 12.0), crate::timepicker::digit12(model.hour) as f32)
    };
    let hour = HourMinuteBox {
        text: model.hour_text(),
        selected: model.dial == TimeDialMode::Hour,
        height: BOX_HEIGHT,
        spoken: l10n.time_picker_hour_mode_label().to_string(),
        range: (hour_range.0, hour_value, hour_range.1),
        message: on(TimePickerEvent::ShowHours),
        later: on(TimePickerEvent::StepHour(1)),
        earlier: on(TimePickerEvent::StepHour(-1)),
    };
    let minute = HourMinuteBox {
        text: model.minute_text(),
        selected: model.dial == TimeDialMode::Minute,
        height: BOX_HEIGHT,
        spoken: l10n.time_picker_minute_mode_label().to_string(),
        range: (0.0, model.minute as f32, 59.0),
        message: on(TimePickerEvent::ShowMinutes),
        later: on(TimePickerEvent::StepMinute(1)),
        earlier: on(TimePickerEvent::StepMinute(-1)),
    };
    // The hour stays left of the minute in a right-to-left language, as the reference keeps
    // it: the frame is mirrored as a whole, so this row is laid out reversed to come back.
    let mut figures = Flex::row()
        .flex(1.0)
        .child(hour)
        .child(separator(BOX_HEIGHT, theme))
        .child(minute);
    if theme.direction.is_rtl() {
        figures = figures.reverse();
    }
    let mut row = Flex::row().gap(12.0).child(figures);
    if !model.use_24_hour {
        row = row.child(day_period(model, on, BOX_HEIGHT));
    }
    row
}

/// The two fields, each with its name under it, AM / PM beside them, and the error.
fn input_body<Msg: Clone + 'static>(
    model: &TimePickerModel,
    on: &Rc<dyn Fn(TimePickerEvent) -> Msg>,
    theme: &Theme,
) -> Flex<Msg> {
    let t = theme.widgets.time_picker;
    let l10n = crate::localizations::of();
    let size = t
        .hour_minute_text_style
        .unwrap_or(theme.text.display_medium)
        .resolved()
        .size;
    let error = model.error.is_some();
    let field = |value: &str, make: fn(String) -> TimePickerEvent, label: &str| {
        let on_input = on.clone();
        let style = crate::TextFieldStyle {
            fill: Some(
                t.hour_minute_color
                    .unwrap_or(theme.scheme.surface_container_highest),
            ),
            border_color: Some(if error {
                theme.scheme.error
            } else {
                Color::TRANSPARENT
            }),
            focused_border_color: Some(if error {
                theme.scheme.error
            } else {
                theme.scheme.primary
            }),
            border_width: Some(if error { 2.0 } else { 0.0 }),
            focused_border_width: Some(2.0),
            radius: Some(8.0),
            text_color: Some(t.hour_minute_text_color.unwrap_or(theme.scheme.on_surface)),
            padding_y: Some(((INPUT_HEIGHT - frus_text::line_height(size)) * 0.5).max(0.0)),
            ..Default::default()
        };
        let field = crate::TextField::new(value.to_string())
            .outlined()
            .style(style)
            .size(size)
            .text_align(frus_core::TextAlign::Center)
            .digits_only()
            .max_length(2)
            // Two figures and no count of them, and named by the word under it rather than
            // a label over it, as the reference's field is (its `Semantics` label).
            .counter_text("")
            .semantics_label(label.to_string())
            .on_submit(on(TimePickerEvent::Confirm))
            .on_input(move |text| on_input(make(text)));
        Flex::column().flex(1.0).gap(10.0).child(field).child(
            Text::styled(label.to_string(), theme.text.body_small)
                .color(theme.scheme.on_surface_variant),
        )
    };
    let hour = field(
        &model.hour_input,
        TimePickerEvent::HourInput,
        l10n.hour_label(),
    );
    let minute = field(
        &model.minute_input,
        TimePickerEvent::MinuteInput,
        l10n.minute_label(),
    );
    let mut figures = Flex::row()
        .flex(1.0)
        .align(Align::Start)
        .child(hour)
        .child(separator(INPUT_HEIGHT, theme))
        .child(minute);
    if theme.direction.is_rtl() {
        figures = figures.reverse();
    }
    let mut row = Flex::row().align(Align::Start).gap(12.0).child(figures);
    if !model.use_24_hour {
        row = row.child(day_period(model, on, INPUT_HEIGHT));
    }
    let mut body = Flex::column().child(row);
    if let Some(message) = &model.error {
        body = body
            .child(Text::styled(message.clone(), theme.text.body_medium).color(theme.scheme.error));
    }
    body
}

impl<Msg: Clone + 'static> Widget<Msg> for TimePickerDialog<Msg> {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(TIME_PICKER_WIDTH),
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
            .time_picker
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

    fn state(hour: u32, minute: u32, dial: TimeDialMode, use_24_hour: bool) -> DialState {
        DialState {
            hour,
            minute,
            dial,
            use_24_hour,
        }
    }

    /// The point `radius` from the dial's centre, a fraction of a turn from twelve.
    fn at(radius: f32, turn: f32) -> Point {
        let c = TIME_PICKER_DIAL_SIZE * 0.5;
        on_circle(Point::new(c, c), radius, turn)
    }

    #[test]
    fn a_point_on_a_twelve_hour_dial_is_its_hour_in_the_half_of_the_day() {
        let morning = state(9, 30, TimeDialMode::Hour, false);
        let side = TIME_PICKER_DIAL_SIZE;
        assert_eq!(
            morning.time_at(at(100.0, 0.0), side, true),
            (0, 30),
            "12 AM"
        );
        assert_eq!(morning.time_at(at(100.0, 0.25), side, true), (3, 30));
        assert_eq!(
            morning.time_at(at(60.0, 0.5), side, true),
            (6, 30),
            "any radius"
        );
        let evening = state(21, 30, TimeDialMode::Hour, false);
        assert_eq!(
            evening.time_at(at(100.0, 0.0), side, true),
            (12, 30),
            "12 PM"
        );
        assert_eq!(evening.time_at(at(100.0, 0.75), side, true), (21, 30));
    }

    /// **The inner ring is the afternoon** on a twenty-four hour dial: 00 to 11 outside,
    /// 12 to 23 inside, as the reference's two rings.
    #[test]
    fn the_inner_ring_of_a_twenty_four_hour_dial_is_the_afternoon() {
        let s = state(9, 0, TimeDialMode::Hour, true);
        let side = TIME_PICKER_DIAL_SIZE;
        let (outer, inner) = DialState::rings(side);
        assert_eq!((outer, inner), (100.0, 72.0));
        assert_eq!(s.time_at(at(outer, 0.0), side, true).0, 0);
        assert_eq!(s.time_at(at(inner, 0.0), side, true).0, 12);
        assert_eq!(s.time_at(at(outer, 1.0 / 12.0), side, true).0, 1);
        assert_eq!(s.time_at(at(inner, 11.0 / 12.0), side, true).0, 23);
        // Halfway between the rings is the boundary; the centre is inner.
        assert_eq!(s.time_at(at(87.0, 0.25), side, true).0, 3);
        assert_eq!(s.time_at(at(85.0, 0.25), side, true).0, 15);
        assert_eq!(s.time_at(at(5.0, 0.25), side, true).0, 15);
    }

    #[test]
    fn a_tap_rounds_the_minutes_to_five_and_a_drag_does_not() {
        let s = state(9, 0, TimeDialMode::Minute, false);
        let side = TIME_PICKER_DIAL_SIZE;
        let seventeen = at(100.0, 17.0 / 60.0);
        assert_eq!(s.time_at(seventeen, side, false), (9, 17));
        assert_eq!(s.time_at(seventeen, side, true), (9, 15));
        let fifty_eight = at(100.0, 58.0 / 60.0);
        assert_eq!(
            s.time_at(fifty_eight, side, true),
            (9, 0),
            "rounds round the top"
        );
    }

    #[test]
    fn the_hand_points_at_the_time() {
        assert_eq!(state(15, 0, TimeDialMode::Hour, true).hand(), (0.25, true));
        assert_eq!(
            state(15, 0, TimeDialMode::Hour, false).hand(),
            (0.25, false)
        );
        assert_eq!(
            state(3, 45, TimeDialMode::Minute, true).hand(),
            (0.75, false)
        );
    }

    #[test]
    fn the_figures_are_the_reference_s() {
        let twelve: Vec<String> = state(9, 0, TimeDialMode::Hour, false)
            .labels()
            .into_iter()
            .map(|l| l.0)
            .collect();
        assert_eq!(twelve[0], "12");
        assert_eq!(twelve[3], "3");
        let both = state(9, 0, TimeDialMode::Hour, true).labels();
        assert_eq!(both.len(), 24);
        assert_eq!((both[0].0.as_str(), both[0].2), ("00", false));
        assert_eq!((both[1].0.as_str(), both[1].2), ("12", true));
        let minutes = state(9, 0, TimeDialMode::Minute, true).labels();
        assert_eq!(minutes[1].0, "05");
        assert_eq!(minutes[11].0, "55");
    }

    #[test]
    fn steps_wrap_and_keep_the_half_of_the_day() {
        let mut m = TimePickerModel::new(23, 59).use_24_hour(true);
        m.update(TimePickerEvent::StepHour(1));
        assert_eq!(m.hour, 0);
        m.update(TimePickerEvent::StepMinute(1));
        assert_eq!(m.minute, 0);
        let mut m = TimePickerModel::new(23, 0).use_24_hour(false);
        m.update(TimePickerEvent::StepHour(1));
        assert_eq!(m.hour, 12, "11 PM then 12 PM: the afternoon still");
        m.update(TimePickerEvent::StepHour(-1));
        assert_eq!(m.hour, 23);
        m.update(TimePickerEvent::Period(false));
        assert_eq!(m.hour, 11);
    }

    #[test]
    fn typing_a_time_reads_it_on_the_picker_s_clock() {
        let mut m = TimePickerModel::new(14, 0).use_24_hour(false).input_mode();
        assert_eq!(
            (m.hour_input.as_str(), m.minute_input.as_str()),
            ("2", "00")
        );
        m.update(TimePickerEvent::HourInput("7".into()));
        m.update(TimePickerEvent::MinuteInput("45".into()));
        assert_eq!(
            m.update(TimePickerEvent::Confirm),
            Some(TimePickerOutcome::Picked {
                hour: 19,
                minute: 45
            }),
            "7 in the afternoon"
        );
        let mut m = TimePickerModel::new(9, 0).use_24_hour(true).input_mode();
        assert_eq!(m.hour_input, "09");
        m.update(TimePickerEvent::HourInput("19".into()));
        m.update(TimePickerEvent::MinuteInput("5".into()));
        assert_eq!(
            m.update(TimePickerEvent::Confirm),
            Some(TimePickerOutcome::Picked {
                hour: 19,
                minute: 5
            })
        );
    }

    #[test]
    fn a_time_that_does_not_read_is_refused_with_a_message() {
        let mut m = TimePickerModel::new(9, 0).use_24_hour(false).input_mode();
        m.update(TimePickerEvent::HourInput("13".into()));
        assert_eq!(m.update(TimePickerEvent::Confirm), None);
        assert_eq!(m.error.as_deref(), Some("Enter a valid time"));
        m.update(TimePickerEvent::HourInput("1".into()));
        assert_eq!(m.error, None, "typing again clears it");
        m.update(TimePickerEvent::MinuteInput("60".into()));
        assert_eq!(m.update(TimePickerEvent::Confirm), None);
    }

    #[test]
    fn switching_modes_carries_the_time_both_ways() {
        let mut m = TimePickerModel::new(8, 15).use_24_hour(true);
        m.update(TimePickerEvent::ShowMinutes);
        m.update(TimePickerEvent::ToggleMode);
        assert_eq!(m.mode, TimePickerMode::Input);
        assert_eq!(
            (m.hour_input.as_str(), m.minute_input.as_str()),
            ("08", "15")
        );
        m.update(TimePickerEvent::HourInput("20".into()));
        m.update(TimePickerEvent::ToggleMode);
        assert_eq!(
            (m.mode, m.dial, m.hour),
            (TimePickerMode::Dial, TimeDialMode::Hour, 20)
        );
    }

    #[test]
    fn a_dial_drag_moves_the_time_and_its_release_moves_on_to_the_minutes() {
        let mut m = TimePickerModel::new(9, 0).use_24_hour(true);
        m.update(TimePickerEvent::Dial { hour: 4, minute: 0 });
        assert_eq!((m.hour, m.dial), (4, TimeDialMode::Hour), "still the hours");
        m.update(TimePickerEvent::DialReleased);
        assert_eq!(m.dial, TimeDialMode::Minute);
        assert_eq!(
            m.update(TimePickerEvent::Cancel),
            Some(TimePickerOutcome::Cancelled)
        );
    }

    /// The dial's own messages: a press and a drag send the time under the finger, a tap
    /// the time rounded, a lift the release.
    #[test]
    fn the_dial_reads_the_pointer() {
        let dial = Dial {
            state: state(9, 0, TimeDialMode::Minute, true),
            on: Rc::new(|e| e),
        };
        let p = at(100.0, 17.0 / 60.0);
        assert_eq!(
            Widget::on_pan(&dial, crate::PanEvent::Start { local: p }),
            Some(TimePickerEvent::Dial {
                hour: 9,
                minute: 17
            })
        );
        assert_eq!(
            Widget::positional_click(&dial, p.x, p.y, 256.0, 256.0),
            Some(TimePickerEvent::DialTap {
                hour: 9,
                minute: 15
            })
        );
        assert_eq!(
            Widget::on_pan(
                &dial,
                crate::PanEvent::End {
                    velocity: Point::new(0.0, 0.0)
                }
            ),
            Some(TimePickerEvent::DialReleased)
        );
        assert!(!Widget::focusable(&dial));
    }

    /// **A widget inside a dialog is found by its identity** (milestone 991). The dialog's
    /// panel is an overlay, walked as `child(1)` beside the body, and `find_widget` looked only
    /// among the children: the shell, which asks for the widget under a drag or a tap by
    /// identity, found nothing there, and the dial neither turned nor took a tap.
    #[test]
    fn the_dial_inside_the_dialog_is_found_by_its_identity() {
        let model = TimePickerModel::new(9, 0);
        let screen = TimePickerDialog::new(Some(&model), |e: TimePickerEvent| e)
            .body(crate::Container::new().width(400.0).height(760.0));
        let ui = crate::build_ui(
            &screen,
            crate::Size::new(400.0, 760.0),
            &crate::Runtime::default(),
            &Theme::default(),
        );
        let (id, rect) = ui
            .pan_at(Point::new(200.0, 420.0))
            .expect("the dial takes a drag in the middle of the window");
        assert_eq!(rect.width, TIME_PICKER_DIAL_SIZE);
        let found = crate::find_widget(&screen, id).expect("found by its identity");
        assert!(found.pan_axis().is_some(), "and it is the dial");
    }
}

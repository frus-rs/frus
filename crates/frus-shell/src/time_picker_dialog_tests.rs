// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The time picker dialog through the shell (milestone 991): a finger dragged round the dial
//! moves the hand, a tap picks the figure under it, a drag that ends between two marks keeps
//! its minute, the arrows step the hour and the minute, and a time typed in the fields is the
//! time confirmed.

use crate::app::testing::Driver;
use crate::{Application, Command};
use frus_widgets::{
    Container, KeyStroke, Point, Rect, ShortcutKey, Text, Theme, TimeDialMode, TimePickerDialog,
    TimePickerEvent, TimePickerModel, TimePickerOutcome, Widget,
};

const W: f32 = 400.0;
const H: f32 = 760.0;

struct Clock {
    picker: Option<TimePickerModel>,
    picked: Option<(u32, u32)>,
}

impl Application for Clock {
    type Message = TimePickerEvent;

    fn update(&mut self, event: TimePickerEvent) -> Command<TimePickerEvent> {
        if let Some(model) = &mut self.picker {
            match model.update(event) {
                Some(TimePickerOutcome::Picked { hour, minute }) => {
                    self.picked = Some((hour, minute));
                    self.picker = None;
                }
                Some(TimePickerOutcome::Cancelled) => self.picker = None,
                None => {}
            }
        }
        Command::none()
    }

    fn view(&self, _theme: &Theme) -> Box<dyn Widget<TimePickerEvent>> {
        Box::new(
            TimePickerDialog::new(self.picker.as_ref(), |e| e)
                .body(Container::new().width(W).height(H).child(Text::new("Page"))),
        )
    }
}

fn open(model: TimePickerModel) -> Driver<Clock> {
    let mut d = Driver::new(
        Clock {
            picker: Some(model),
            picked: None,
        },
        W,
        H,
    );
    d.run(0.5);
    d
}

fn model(d: &Driver<Clock>) -> &TimePickerModel {
    d.app().picker.as_ref().expect("the picker is open")
}

/// Where `label` is drawn: the last match, so that the dial's figure wins over a box that
/// happens to show the same number.
fn spot(d: &Driver<Clock>, label: &str) -> Rect {
    d.texts()
        .into_iter()
        .rev()
        .find(|(text, _)| text == label)
        .map(|(_, at)| at)
        .unwrap_or_else(|| panic!("{label:?} is on screen: {:?}", d.texts()))
}

/// A point inside a figure: the screen gives where its text starts, at its top left.
fn middle(r: Rect) -> Point {
    Point::new(r.x + 6.0, r.y + 12.0)
}

/// The dial's centre: halfway between two opposite figures.
fn centre(d: &Driver<Clock>, top: &str, bottom: &str) -> Point {
    let (a, b) = (middle(spot(d, top)), middle(spot(d, bottom)));
    Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

fn tap(d: &mut Driver<Clock>, at: Point) {
    d.press(at);
    d.run(0.05);
    d.release(at);
    d.run(0.3);
}

/// A finger drawn from `from` to `to` in a few steps, then lifted.
fn drag(d: &mut Driver<Clock>, from: Point, to: Point) {
    d.press(from);
    d.run(0.05);
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        d.move_to(Point::new(
            from.x + (to.x - from.x) * t,
            from.y + (to.y - from.y) * t,
        ));
        d.run(0.02);
    }
    d.release(to);
    d.run(0.3);
}

/// **Dragging round a twelve-hour dial sets the hour, and lifting moves on to the minutes**;
/// a tap on a minute picks it, and OK sends the time back on the twenty-four hour clock.
#[test]
fn a_drag_on_the_dial_sets_the_hour_and_a_tap_the_minute() {
    let mut d = open(TimePickerModel::new(21, 0).use_24_hour(false));
    assert_eq!(model(&d).dial, TimeDialMode::Hour);
    let (three, five) = (middle(spot(&d, "3")), middle(spot(&d, "5")));
    drag(&mut d, three, five);
    assert_eq!(model(&d).hour, 17, "5 PM: the afternoon kept");
    assert_eq!(model(&d).dial, TimeDialMode::Minute, "the lift moves on");
    let here = middle(spot(&d, "30"));
    tap(&mut d, here);
    assert_eq!(model(&d).minute, 30);
    assert_eq!(model(&d).dial, TimeDialMode::Minute);
    let ok = middle(spot(&d, "OK"));
    tap(&mut d, ok);
    assert_eq!(d.app().picked, Some((17, 30)));
}

/// **A drag keeps the minute it ends on**, between the marks: only a tap rounds to five. A
/// press that became a drag is not also a tap when it lifts.
#[test]
fn a_drag_ends_between_the_marks_and_a_tap_rounds() {
    let mut d = open(TimePickerModel::new(10, 0).use_24_hour(true));
    d.update(TimePickerEvent::ShowMinutes);
    d.run(0.3);
    let c = centre(&d, "00", "30");
    let radius = middle(spot(&d, "15")).x - c.x;
    // Seventeen minutes: a little past the "15".
    let a = 17.0 / 60.0 * std::f32::consts::TAU;
    let seventeen = Point::new(c.x + radius * a.sin(), c.y - radius * a.cos());
    let here = middle(spot(&d, "15"));
    drag(&mut d, here, seventeen);
    assert_eq!(model(&d).minute, 17);
    tap(&mut d, seventeen);
    assert_eq!(model(&d).minute, 15, "a tap there is the nearest mark");
}

/// **The inner ring is the afternoon** on a twenty-four hour dial.
#[test]
fn the_inner_ring_picks_an_afternoon_hour() {
    let mut d = open(TimePickerModel::new(8, 0).use_24_hour(true));
    let here = middle(spot(&d, "15"));
    tap(&mut d, here);
    assert_eq!(model(&d).hour, 15);
    assert_eq!(model(&d).dial, TimeDialMode::Minute, "the tap moves on too");
}

/// **Right and left step the box that has the focus**, as a slider's do: the hour box,
/// then the minute box.
#[test]
fn the_arrows_step_the_hour_and_the_minute() {
    let mut d = open(TimePickerModel::new(9, 58).use_24_hour(true));
    let hour_box = middle(spot(&d, "09"));
    tap(&mut d, hour_box);
    d.key(KeyStroke::new(ShortcutKey::Right));
    d.run(0.1);
    d.key(KeyStroke::new(ShortcutKey::Right));
    d.run(0.1);
    assert_eq!(model(&d).hour, 11);
    d.key(KeyStroke::new(ShortcutKey::Left));
    d.run(0.1);
    assert_eq!(model(&d).hour, 10);
    let minute_box = middle(spot(&d, "58"));
    tap(&mut d, minute_box);
    assert_eq!(model(&d).dial, TimeDialMode::Minute);
    d.key(KeyStroke::new(ShortcutKey::Right));
    d.run(0.1);
    d.key(KeyStroke::new(ShortcutKey::Right));
    d.run(0.1);
    assert_eq!(model(&d).minute, 0, "past 59 is 00");
}

/// **A time typed in the fields is the time confirmed**, read on the picker's clock; one
/// that is not a time stays open with the reason under the fields.
#[test]
fn a_typed_time_is_confirmed_and_a_wrong_one_refused() {
    let mut d = open(TimePickerModel::new(9, 0).use_24_hour(false));
    assert!(d.assistive_click("Switch to text input mode"));
    d.run(0.3);
    assert!(d.assistive_set_value("Hour", "13"));
    d.run(0.2);
    let ok = middle(spot(&d, "OK"));
    tap(&mut d, ok);
    assert!(
        d.app().picker.is_some(),
        "13 is no hour on a twelve-hour clock"
    );
    assert!(
        d.texts().iter().any(|(t, _)| t == "Enter a valid time"),
        "the reason is shown: {:?}",
        d.texts()
    );
    assert!(d.assistive_set_value("Hour", "7"));
    d.run(0.2);
    assert!(d.assistive_set_value("Minute", "45"));
    d.run(0.2);
    let here = middle(spot(&d, "PM"));
    tap(&mut d, here);
    let ok = middle(spot(&d, "OK"));
    tap(&mut d, ok);
    assert_eq!(d.app().picked, Some((19, 45)));
}

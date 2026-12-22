// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Pixel tests for milestone 991: the time picker dialog on its dial, twelve hours and
//! twenty-four, light and dark, and in its text fields.
//!
//! With no GPU adapter the tests skip themselves, the harness returning `None`.

use frus_test::render_widget;
use frus_widgets::{Theme, TimePickerDialog, TimePickerEvent, TimePickerModel, Widget};

fn golden(name: &str) -> String {
    format!("{}/tests/goldens/{name}.png", env!("CARGO_MANIFEST_DIR"))
}

fn check(name: &str, height: u32, theme: &Theme, model: TimePickerModel) {
    let picker: TimePickerDialog<()> = TimePickerDialog::new(Some(&model), |_| ());
    let root: &dyn Widget<()> = &picker;
    let Some(snapshot) = render_widget(root, 328, height, theme) else {
        eprintln!("no GPU adapter available: {name} skipped");
        return;
    };
    assert!(snapshot.lit_pixels(48) > 40, "{name}: the frame is empty");
    snapshot.assert_golden(golden(name));
}

/// **The twelve-hour dial, on the hours**: 10:25 in big figures with the hour box lit, AM
/// picked, the hand from the centre to the 10, which is drawn in the circle's ink.
#[test]
fn time_picker_dial_twelve_hour() {
    let model = TimePickerModel::new(10, 25).use_24_hour(false);
    check("time_picker_dial_12h", 520, &Theme::light(), model);
}

/// **The twenty-four hour dial, dark, on the minutes**: no AM / PM, and 17:37 has the hand
/// between two marks, so a dot in its circle says where it points.
#[test]
fn time_picker_dial_twenty_four_hour_dark() {
    let mut model = TimePickerModel::new(17, 37).use_24_hour(true);
    model.update(TimePickerEvent::ShowMinutes);
    check("time_picker_dial_24h_dark", 520, &Theme::dark(), model);
}

/// **The twenty-four hour dial on the hours**: the afternoon on the inner ring, the hand
/// short to reach it.
#[test]
fn time_picker_dial_inner_ring() {
    let model = TimePickerModel::new(15, 0).use_24_hour(true);
    check("time_picker_dial_inner_ring", 520, &Theme::light(), model);
}

/// **The text fields**: the hour and the minute in two filled boxes, their names under
/// them, AM / PM beside them, and a clock to go back to the dial.
#[test]
fn time_picker_input() {
    let model = TimePickerModel::new(19, 5).use_24_hour(false).input_mode();
    check("time_picker_input", 280, &Theme::light(), model);
}

/// **A time that does not read**: both boxes outlined in the error colour and the reason
/// under them.
#[test]
fn time_picker_input_error() {
    let mut model = TimePickerModel::new(19, 5).use_24_hour(false).input_mode();
    model.update(TimePickerEvent::HourInput("13".into()));
    model.update(TimePickerEvent::Confirm);
    check("time_picker_input_error", 280, &Theme::light(), model);
}

# Milestone 991 — A time picker dialog with a dial

Issue #601: `TimePicker` is a grid of hour and minute cells. The usual way to pick a time on a
phone is a modal dialog with a clock dial, an hour and a minute mode, AM and PM, and a switch to
typed input. Dates had `DatePickerDialog`; times had no counterpart.

## The shape

`TimePickerDialog` follows `DatePickerDialog`. It is **controlled**: the application keeps a
`TimePickerModel` while the picker is open (an `Option`, `Some` is open), hands every
`TimePickerEvent` to `TimePickerModel::update`, and acts on the `TimePickerOutcome` that comes
back, `Picked { hour, minute }` or `Cancelled`. `.body(screen)` puts it in a modal `Dialog`;
on its own it is the panel.

The time sent back is always on the twenty-four hour clock, as `TimePicker`'s messages are.

## The dial

The geometry is the reference's:

- a 256-pixel disc, with the figures 28 pixels in from its rim;
- the hand: a dot of radius 4 at the centre, a 2-pixel line, and a circle of radius 24 at
  the tip.

The figures under that circle are drawn a second time in its ink, clipped to it. A figure half
under the circle is therefore half in each ink, as the reference draws it. A minute between the
marks has no figure under the circle, so a small dot says where the hand points.

- **Twelve hours:** 12, 1 … 11 on one ring. The dial keeps the half of the day it is in.
- **Twenty-four hours:** two rings, 00 to 11 outside and 12 to 23 inside. A point nearer the
  inner ring than the outer one is the afternoon, and the hand shortens to reach it.
- **Minutes:** 00, 05 … 55.

A press or a drag sets the time under the finger, and the minutes are not rounded. A tap rounds
them to five, as the reference does. Lifting after an hour, whether a tap or a drag, moves the
dial on to the minutes.

The dial takes the drag through `pan_axis` and `on_pan`, and the tap through
`positional_click`. A press that became a drag is not also a tap.

## The rest of the dialog

- **The header.** The hour and the minute sit in two 80-pixel boxes, in `display_large`, with
  a ":" between them. The box the dial shows is lit (`primary_container`). A tap on a box puts
  the dial on it. AM over PM sits beside them in an outlined box, with the picked half in
  `tertiary_container`. In a right-to-left language the hour stays left of the minute, as in
  the reference.
- **The text fields.** Two filled boxes in `display_medium`, digits only, two at most, each
  with its name under it. The hour is read on the picker's clock: 1 to 12 with AM / PM,
  0 to 23 otherwise. A time that does not read leaves the dialog open. The boxes are then
  outlined in the error colour, with the reference's message ("Enter a valid time") under
  them.
- **The bottom row.** On the left, a button switches between the dial (a clock) and the
  fields (a keyboard). Cancel and OK sit on the right. Switching carries the time both ways.

## Clock, keyboard, reader

- **The clock is the reader's.** `TimePickerModel::new` reads
  `Localizations::uses_24_hour_clock`, and `.use_24_hour(bool)` overrides it for one picker.
- **The keyboard and screen readers use the hour and minute boxes.** Each box is focusable and
  is a slider to a screen reader, with the reference's "Select hours" / "Select minutes" label,
  the figure as its value, and its range. Right moves it one later and left one earlier, as on
  any slider, and a screen reader's increment and decrement arrive as those keys. Up and down
  move the focus, as they do around a slider. A twelve-hour hour stays in its half of the day.
  Enter or Space puts the box on the dial. AM and PM are toggle buttons.
- **The dial is out of the focus order and the accessibility tree**, as the reference's is.

## A widget in a dialog was found by nothing

Driving the dialog through the shell showed a fault older than this milestone. A tap on the dial
picked nothing, a drag did not turn it, and the arrows on a focused box did nothing, yet the
dialog was on screen and its plain taps got through.

The shell finds the widget a drag, a positional tap or a key is for by its identity, through
`find_widget`. A dialog's panel is not one of its children: it is its **overlay**, which the
frame walks as `child(1)` beside the body, and `find_widget` looked only among the children. So
nothing inside a dialog could be found that way. A tap still worked when the message was stored
with the hit; everything that asks the widget itself did not.

`find_widget`, and the same walk over what a frame built, now also go into a widget's overlay
under that identity, once the layout has prepared it. That pass builds an overlay's content
under the theme and scope it opens in; a tree rebuilt between two frames holds content no walk
has built yet, and reading it would read builders still empty. The fix is not specific to this picker: a slider, a field's clear button
or any other widget that needs to be asked works in a dialog now.

## A field named for screen readers only

The input mode's fields are named "Hour" and "Minute" by the words under them, as the
reference's are. A label on the field would have drawn the name a second time, and an outlined
field keeps half a label's height above its box for one, which pushed the fields 21 pixels
below the ":" and AM / PM. `TextField::semantics_label` names the field for a screen reader and
draws nothing. `counter_text("")` hides the "1/2" count that the two-figure limit put under
each field; the reference's limit shows none.

## Words

Seven new `Localizations` entries, with the reference's translations in all seven languages:

- `time_picker_dial_title` and `time_picker_input_title`;
- `time_picker_hour_mode_label` and `time_picker_minute_mode_label`;
- `invalid_time_label`;
- `dial_mode_label` and `input_time_mode_label`.

## Theme

`TimePickerTheme` keeps its four fields and gains the dialog's:

- `background`;
- the dial: `dial_background_color`, `dial_hand_color`, `dial_text_color`,
  `dial_selected_text_color`;
- the boxes: `hour_minute_color`, `hour_minute_selected_color`, `hour_minute_text_color`,
  `hour_minute_selected_text_color`, `hour_minute_text_style`;
- AM / PM: `day_period_color`, `day_period_text_color`, `day_period_selected_text_color`,
  `day_period_border_color`;
- `entry_mode_icon_color` and `inset_padding`.

Each one that is unset is the reference's default, named in its documentation. The figures on
the dial take the existing `dial_text_style`, and the heading takes `help_text_style`.

## Not done

- The landscape layout, where the header sits beside the dial.
- Locales that write the day period before the hour. The seven languages frus ships either use
  a twenty-four hour clock or put AM / PM after it.

## The example

`cargo run -p frus-demo --example m3_expressive`. The date page has a "Pick a time" button, and
`FRUS_M3_PICKER=time` or `time-input` opens the picker directly.

## Tests

- `timepickerdialog::tests` (12) cover:
  - the hour under a point on a twelve-hour dial, in either half of the day;
  - the two rings of a twenty-four hour dial, and the boundary between them;
  - minutes rounded on a tap and not on a drag;
  - where the hand points, and the figures on each dial;
  - steps that wrap and keep the half of the day;
  - typed times on both clocks, refused ones, and switching modes both ways;
  - the dial's own messages;
  - the dial inside the dialog, found by its identity.
- `frus-shell`'s `time_picker_dialog_tests` (5) drive the dialog through the shell:
  - a finger dragged from 3 to 5 sets 5 PM, and the lift moves on to the minutes;
  - a tap on 30 picks it, and OK sends back 17:30;
  - a drag that ends at 17 minutes keeps 17, and a tap there rounds to 15;
  - a tap on the inner ring picks 15;
  - right and left step the hour box and the minute box;
  - a typed 13 is refused with the message, and 7:45 PM typed is confirmed as 19:45.
- **Goldens:** `crates/frus-test/tests/time_picker_dialog.rs` covers five cases, made under WSL,
  whose mesa is CI's:
  - the twelve-hour dial (`time_picker_dial_12h`);
  - the twenty-four hour dial, dark, on the minutes between two marks
    (`time_picker_dial_24h_dark`);
  - the inner ring (`time_picker_dial_inner_ring`);
  - the fields (`time_picker_input`), and refusing a typed time (`time_picker_input_error`).

# Milestone 918 — The date picker tells the time

Part of the Cupertino family in the stability audit (T-54), after the date modes (917). The
timer picker comes next (919).

## Objective

`CupertinoDatePicker`'s time modes, matching the reference's:

- `Time`: an hour, a minute and, on a twelve-hour clock, AM/PM; `DateAndTime`: a date column
  as well, one row a day, "Today" for today and the short weekday, month and day otherwise;
- the columns in the order the language puts them (`date_picker_date_time_order`: the date
  first and AM/PM last in English, AM/PM before the time in Japanese);
- the hour and the minute wheels going round, AM/PM not; on a twelve-hour clock, turning the
  hour past 11 to 12, or back past 12 to 11, turns the morning into the afternoon or back;
- a minute step (`minute_interval`, a divisor of 60), a twenty-four hour clock
  (`use_24h_format`), and bounds to the minute (`minimum_date_time`, `maximum_date_time`);
- the time columns laid out as the platform's: each column's rows against the edge towards the
  next one, the outer columns leaning out by 0.45 of their width, a little more room round the
  whole than a date's.

## Design

The same row of `CupertinoPicker` columns as the date modes, with four new column kinds. The
value is a `DateAndTime` (a `CalendarDate`, an hour and a minute), which the picker shows and
sends; `on_changed` still sends the date alone, and `on_date_time_changed` the whole value.

- **The twelve-hour wheel has twelve rows.** The reference's has 24 and remaps which half of
  the day each physical half means, because its wheel holds its own position. Here the picker
  is controlled: a wheel of 24 would glide twelve rows when AM/PM is turned. With twelve rows
  the AM/PM column is the only thing that moves, and the hour wheel's report says which half it
  is in: the turn is read the short way round the twelve, so a move from 11 to 12, or to 1 when
  two rows pass in one frame, is the afternoon.
- **Bounds are kept by the resting rows**, as for the date: an hour with no minute in range,
  a minute out of range, the half of the day with no hour in range, are grey and never rested
  on. A row in range that makes a time out of range (10 o'clock when the minimum is 10:30) sends
  the time brought within the bounds, and the minute wheel glides there.
- **The date column** runs from the minimum date to the maximum, or over 1900 to 2100 when
  unbounded (and the shown date, if it is outside them). The reference's runs unbounded from
  the initial date; a wheel's offset is a float, and two centuries of rows keep it exact to
  a fraction of a pixel.

`Localizations` gained the date-time order, the hour and minute rows and the medium date, with
English defaults and every built-in language overriding each.

## Alternatives weighed

- **A wheel of 24 hours showing 1 to 12 twice**, the reference's. Turning AM/PM would make the
  hour wheel glide half a turn, since the shown hour moves by twelve rows.
- **AM/PM as part of the hour rows** ("11 AM"): not the platform's look.
- **Correcting an out-of-range time after the wheels stop**, as the reference does: the
  resting rows already send the wheel straight to the nearest valid row.

## Left out

- `showTimeSeparator` (a ":" column) and `selectableDayPredicate`.
- The reference's `changeReportingBehavior`: frus reports each row as it passes the middle.
- The reference's spoken labels for the hour and minute rows ("9 o'clock", "5 minutes"): a
  screen reader here reads the row as it is written.

## Tests

`frus-widgets`, `cupertinodatepicker::tests`: the time columns per language and clock; the
twelve-hour wheel turning the half of the day past 11 and back past 12, also with two rows in a
frame, AM/PM turning its own half, the twenty-four hour wheel; the minute step; the bounds on the
hours, the minutes and the half of the day; the rows' words ("12", "05", "AM", "Today",
"Thu Dec 10") and the date column keeping the time; a time picker drawing its hour, minute and
AM/PM.

`frus-shell`, `cupertino_date_picker_tests::turning_the_hour_past_eleven_turns_the_morning_into_the_afternoon`:
through the driver, a drag of the hour wheel from 11 to 12 sends 12:30.

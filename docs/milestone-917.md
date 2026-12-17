# Milestone 917 — An Apple-style date picker

Part of the Cupertino family in the stability audit (T-54), after the picker (916). This
milestone covers the date and the month-and-year modes; the time and the date-and-time modes
come next (918), then the timer picker (919).

## Objective

`CupertinoDatePicker`, matching the reference's date modes:

- columns for the day, the month and the year in the locale's order (`date_picker_date_order`:
  month first in English, day first in French, German, Spanish, Thai and Vietnamese, year first
  in Japanese), or a month and a year;
- each column as wide as its widest row plus 12 either side, the first and the last sharing the
  room left over, the whole at most the picker's width (320 or what the columns need) and
  centred;
- the columns tilted off the picker's axis (`offAxisFraction` −0.3, 0, 0.3, mirrored right to
  left), squeezed 1.25 times, the middle row magnified 2.35/2.1 times, one grey band across all
  of them, the row type the theme's date-and-time picker type;
- a day wheel with the month's days only (28 or 29 in February, then the 1st again; milestone
  961), and a date outside `minimum_date`/`maximum_date` drawn in the inactive grey; the wheel
  passes such a date but never comes to rest on it, and never reports it;
- a month the day does not fit (the 31st, then February) bringing the day within it;
- the weekday before the day (`show_day_of_week`), a year range, a background, the row height and
  the picker's height.

## Design

The picker is a row of `CupertinoPicker` columns, each told what it may rest on and which
date a row means. The date is the application's: a column turning sends `on_changed` with the
date it now shows, and the application sending it back is what moves the other columns.

`ListWheel` (and so `CupertinoPicker`) needed four things.

- **Rows it may rest on** (`rest_rows`). A fling's natural end is computed as before, then
  moved to the nearest row in range (`RestRows::clamp`, one period per turn for a looping
  wheel); the fling then settles there through `ScrollPhysics::item_ballistic_resting`, which
  springs back when the target is behind the velocity. The range travels to the runtime on
  `PagedView::rest`, the same path the snap already takes.
- **A report only for valid rows** (`on_selected_if`): a turn past the 30th of February is not a
  date, so nothing is sent until the wheel rests.
- **Off-axis tilt**: the cylinder's axis moved across the viewport by a fraction of its width.
- **Magnification**: the rows touching the band drawn twice, flat and magnified about the axis
  within the band, and on the cylinder at the dimmed opacity outside it, as 916 already did for
  the dimming alone. The band is the row height times the magnification.

`Localizations` gained the four methods the picker reads, with English defaults; every built-in
language overrides each explicitly, as the guard test requires.

### A lookup the shell missed

The first layout built the columns in a `LayoutBuilder` (the slot widths depend on the room
offered). A drag on a column then turned the wheel but the application heard nothing. The
shell looked up the widget behind a page change in the retained tree alone; a wheel a
`LayoutBuilder` builds is not there, only among what the frame built. `frame_widget` already
looked in both places, and its comment said every lookup went through it. The page-change,
scroll and dismissal reports did not. They now go through `widget_in`, the same lookup for a
tree already borrowed. A shell test drives a `CupertinoPicker` inside a sized `LayoutBuilder`,
and it failed before the change.

The date picker no longer needs a `LayoutBuilder`: a `Flex` row with the outer slots growing
from their base width, inside a box capped at the picker's width and centred, gives the same
split.

## Alternatives weighed

- **Letting the wheel rest anywhere and correcting it after**, as the reference does: it
  animates to the last valid day once the scroll ends. Here the target is known when the fling
  starts, so the wheel goes straight there; the reference's two motions look like one slower
  one, and frus's is that one.
- **Greying the days a month lacks**, as the reference and the platform do: the first version
  did this, and a 30th of February on screen read as a bug. Milestone 961 hides them (see
  below).
- **One wheel for the whole date**: not how the platform looks, and three columns are what the
  locale reorders.

## Left out

- The time modes and the timer picker (918, 919).
- The reference keeps the picker's type from scaling with the text-scale setting
  (`MediaQuery.withNoTextScaling`); frus scales it like any other text.
- The dismissal reports go through the new lookup, but the test driver does not run
  dismissals, so that path is not tested through the shell.

## Tests

`frus-widgets`, `cupertinodatepicker::tests`: the column order per language and in
month-and-year mode; February resting on its own days only; a month the day does not fit
bringing the day within it; the bounds keeping every wheel within them; three wheels drawn with
one band, its height the magnified row, and no 29th to 31st in February (the 29th in a leap
year).
`physics::tests::a_fling_rests_only_on_an_allowed_row`: rolling on to the last allowed row,
sprung back from past it, and the plain rule unchanged when every row is allowed.
`pageview::tests::rest_rows_clamp_within_each_turn`: the range held on every turn of a looping
wheel. The tilt and the magnification are checked through the date picker's drawing, not on
their own.

`frus-shell`: `cupertino_date_picker_tests` — February brings the 31st back to the 28th with
the day wheel February's; a fling past the 28th never sends a day February lacks; a slow drag
four rows past the 26th comes round to the 2nd.
`cupertino_picker_tests::a_drag_turns_a_wheel_a_layout_builder_built` — the lookup fix.

## On a phone

Checked on an Android 10 phone with a picker from 2025-03-10 to 2027-09-20, starting on the
31st of January 2026. The columns read month, day, year; the outer two lean in, one grey band
crosses all three, and the years outside the range are grey.

- Turning the month to February brought the day to the 28th, the 29th to the 31st grey (hidden
  since milestone 961).
- A slow drag of the day onto the 30th, and flicks of two or three rows past the 28th, all came
  to rest on the 28th; a drag the other way rested on the 26th.
- With the year at 2025, the month dragged back towards January rested on March, January and
  February grey; the day dragged below the 10th rested on the 10th, the 7th to the 9th grey.
- The label echoed each date the picker sent and never a grey one.

## Milestone 961: the days a month lacks are not shown

The 29th to the 31st of February were on the wheel in grey, as the reference and the platform
draw them, passed but never rested on. On the phone they read as a bug: a February should end at
the 28th, or the 29th in a leap year. The day wheel now has the month's days and no more, and
goes round on them: after the 28th of February comes the 1st.

A looping wheel keeps its place as an offset, and which row an offset shows depends on the
count. Changing the count under the same wheel would have shown another day and then glided
back. The day wheel is keyed on its length instead, so a month of another length gets a new
wheel, opened on its day; turning the 31st of January to February shows the 28th at once rather
than gliding from a 31st that is no longer there. Months of the same length keep the wheel, and
a fling on it carries on.

Dates outside `minimum_date`/`maximum_date` stay on the wheel in grey: they are real dates, and
the wheel settles on the nearest allowed one as before.

Checked on the phone from the 31st of January 2026: February showed the 28th with the 1st after
it; 2024 brought the 29th, the 1st after it; 2025 brought the 29th back to the 28th; a drag of
two rows from the 28th came round to the 2nd; and April went 29, 30, 1. No 31st in a month of
30, and no day after the last in February.

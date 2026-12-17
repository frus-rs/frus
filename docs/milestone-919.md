# Milestone 919 — An Apple-style timer picker

Part of the Cupertino family in the stability audit (T-54), after the date picker's date and
time modes (917, 918).

## Objective

`CupertinoTimerPicker`, matching the reference's:

- hours, minutes and seconds (`Hms`, the default), hours and minutes (`Hm`), or minutes and
  seconds (`Ms`);
- hours from 0 to 23, stopping at the ends; minutes and seconds going round, in steps of
  `minute_interval` and `second_interval` (divisors of 60);
- each wheel's number right-aligned in a box as wide as the widest two-digit number, in the
  picker type drawn 34/32 larger, and its unit ("hour" or "hours", "min.", "sec.") written
  beside the middle row in 17-pixel semibold, fixed while the wheel turns;
- three wheels 114 wide (342 in all) or two 160 wide (320), the room before and after each
  column's content shared as the platform does, the wheels leaning so that together they turn
  about the picker's middle, one band across all of them;
- narrower room shared between the wheels; wider room left either side, the picker placed by
  `alignment`; a fill behind it.

## Design

A row of `CupertinoPicker` wheels, each in a stack with its unit laid over the middle row. The
picker is controlled by a `Duration`; a wheel reaching a row sends the duration with that
part changed.

The column widths depend on the room offered when it is less than the picker's own width, so
the row is built in a `LayoutBuilder` that fills its box. This is the case milestone 917 found
broken (a wheel built at layout time never reported its choice) and fixed; the shell test here
drives a wheel through that path.

`Localizations` gained the three unit words, each taking the value so a language can say "1
hour" and "2 hours"; English, French, German and Spanish differ in the singular, the others do
not.

## Alternatives weighed

- **A fixed width only**, without the `LayoutBuilder`: simpler, but a timer picker in a narrow
  sheet would overflow it, where the platform's shares the room.
- **The unit on every row** ("5 min." on each): easier to lay out, but the platform writes it
  once, beside the middle row, and the wheel turns under it.

## Left out

- The unit's baseline is not matched to the number's: it is centred on the middle row, which at
  these sizes is within a pixel or two.
- The reference reports a wheel's unit word only once the wheel stops ("1 hour" while it turns
  past 2); here the word follows the value the application holds, which changes as rows pass.
- `selectionOverlayBuilder` and `changeReportingBehavior`, as for the other pickers.

## Tests

`frus-widgets`, `cupertinotimerpicker::tests`: each wheel sets its own part of the duration,
with and without a step; the room before and after each column's content for three and two
wheels, and the outer wheels leaning out, mirrored right to left; the unit words in English,
French and Japanese; the picker drawing its numbers and units, each unit after its number in the
middle row, centred in wider room.

`frus-shell`, `cupertino_timer_picker_tests::a_drag_on_the_minutes_sets_the_minutes`: through
the driver, a drag of one row on the minute wheel sends the duration a minute longer.

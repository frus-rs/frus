# Milestone 1002: a year picker and two Apple-style widgets

Issue #603 lists smaller widgets the reference has and frus did not. This milestone takes
three of them.

## The API

- **`YearPicker::new(first, last, selected)`** is a scrolling grid of years, three to a
  row. It is the list of years a `DatePickerDialog` opens, on its own. It has
  `on_changed(Fn(CalendarDate))` and `current_date`.
- **`CupertinoSegmentedControl::new(selected)`** is the Apple-style segmented control in
  the style of before the sliding one: segments side by side in outlined boxes, the chosen
  one filled. It has `segment`, `on_value_changed`, `disabled_segments`, `padding`, and the
  six colours `unselected_color`, `selected_color`, `border_color`, `pressed_color`,
  `disabled_color` and `disabled_text_color`.
- **`CupertinoLinearActivityIndicator::new(progress)`** is the Apple-style progress bar: a
  rounded track with the done share filled from the left. It has `height`, `color`,
  `width` and `semantics_label`.

## YearPicker

The reference's grid has three columns of tiles 52 points high, 8 points apart, inside 16
points either side, with a divider above and below. Each year is a 72 by 36 pill: filled
in the primary colour when selected, ringed when it is the current year.

- **What a tap sends.** A tap sends the first of the selected date's month in the year
  tapped, or January without a selected date. A month before the range's first month, or
  after its last, is replaced by that first or last month, as the reference does.
- **Short ranges.** A range of fewer than 18 years is padded on either side with years
  that cannot be picked, so the grid still fills its room.
- **Where it opens.** The reference opens two rows above the selected year. Here the rows
  ask the scroll view to keep the selected year's row in the middle, through the existing
  `keep_visible` hook that keeps a selected tab in view. The first time, the list is put
  there without moving. When the application selects another year, the list glides to it.

**Fixed: the dialog's list of years now opens on the shown year.** Its code worked out
the row of the shown year and then dropped it, so the list always opened on the first
year of the range. The dialog's rows now ask the same way.

## CupertinoSegmentedControl

- **Sizes.** Every segment is as wide as the widest one's content, and at least 28 tall.
  Handed a width, the control spreads its segments across it. It stands inside 16 points
  either side unless told otherwise.
- **Outline.** Each segment is outlined in 1 point of the border colour. The outer ends
  are rounded by 3 points: the left end on the segment drawn leftmost, the right end on the
  one drawn rightmost, so a right-to-left layout keeps them at the outside.
- **Colours.** They default to the Apple-style theme's. The primary colour fills the
  chosen segment, draws the outline and, at 20%, fills a held segment. The primary
  contrasting colour fills the others. A chosen segment's label takes the unselected
  colour, and the others' labels the selected one. Text and icons both follow.
- **Disabled segments.** A disabled segment's label is a translucent grey. Its fill is
  half the selected colour when it is chosen, and the unselected colour when it is not.
- **Animation.** When the selection changes, the fills turn in 165 ms. A segment being
  chosen turns from the pressed colour, and one being left turns back to the unselected
  colour, as the reference's two colour tweens do.

**One difference:** the reference fades the labels' colour along with the fill. Here the
label changes colour at once. A label's colour reaches the text through the theme at
build time, and the fade's progress is only known at paint time.

## CupertinoLinearActivityIndicator

The track is the system fill, and the done share is the active blue unless `color` says
otherwise. Both adapt to the dark, where the reference's track keeps its light value.
Both ends are rounded by half the height, which is 4.5 points unless told. The bar takes
the width on offer unless given one. As the reference's, it fills from the left in a
right-to-left layout too. It reports itself as a progress bar with its percentage, which
the reference's does not.

Layout is in whole logical pixels, so the 4.5 is laid out as 5.

## Testing

- **YearPicker:**
  - `a_year_picker_lays_three_years_to_a_row`;
  - `a_year_picks_the_selected_month_in_range`;
  - `a_short_range_is_padded_with_years_out_of_reach`;
  - `a_year_picker_opens_on_the_selected_year`.
- **CupertinoSegmentedControl:**
  - `the_segments_are_equal_outlined_boxes`;
  - `right_to_left_the_first_segment_is_at_the_right`;
  - `a_label_stands_out_from_its_fill`;
  - `a_tap_on_another_segment_sends_it`;
  - `the_fills_turn_as_the_reference_does`;
  - `colours_of_the_callers_replace_the_themes`.
- **CupertinoLinearActivityIndicator:**
  - `the_linear_bar_fills_its_share_from_the_left`;
  - `the_linear_bar_takes_the_width_on_offer`.

# Milestone 868 — A narrow calendar, a palette above the keyboard, a portable golden

## Objective

Three things left over from milestone 866 ("a centred panel fits the window it is shown in"):

1. The `DatePickerDialog` was clamped to a narrow window but its calendar was not: below a
   window of 392 (the picker's 360 plus its 16 on each side) the panel came down to the
   room while the calendar inside kept its 360, and the days, the arrows and the buttons ran
   past the panel's edge.
2. On a phone in landscape with the soft keyboard up, the `CommandPalette` started under the
   status bar but its list ran on under the keyboard.
3. The `shader_gradient_noise` golden failed on a hardware GPU while passing under the
   software rasteriser the goldens are blessed under.

## 1. The date picker's calendar shrinks to the room

### What was wrong

Where 392 came from: the panel's column asked for `width: DATE_PICKER_WIDTH` (360) of its own,
every day and weekday column for a fixed 48 (seven of them, with 12 on each side, are the
360), the list of years for cells of a fixed 104, and the typed date's field for 312. The
dialog round them is clamped since milestone 866; none of these listened. On a window 320
wide the dialog was 288 and the calendar still 360: the Saturday column, the forward arrow
and OK were cut off.

### The fix

- The panel's column has **no width of its own**: it is as wide as the dialog, which is 360
  where the window has room (`min_width` = `max_width` = 360, as before) and the room where
  it has not.
- A day's and a weekday's column is 48 wide and **shrinks** with the others
  (`flex_shrink: 1`), down to a floor: `DATE_PICKER_MIN_DAY_WIDTH`, 32, which a theme moves
  with `DatePickerDialogTheme::min_day_width`. A width and not a `flex_basis`: a row is
  measured by what its items ask for, and with a basis alone a picker docked in a page
  measured its calendar at seven floors (the first try drew `m3_date_picker` 248 wide). The
  grid round the rows shrinks with them, and a picker docked in a page lays its panel out as
  a column, so the panel is its 360 and not the width of its words. Thirty-two still holds a two-figure day and a
  circle round it; seven of them with the calendar's sides fit a 248-wide panel, so a
  window 280 wide. Below that the columns stay at the floor and the panel clips them, which
  is the honest answer for a window no phone has.
- The day's circle (and the selected fill, today's ring, the focus ring, a range's band) is
  40 where the column has room and as wide as the column where it has not.
- The years' cells shrink the same way, from 104 down to the 72 of their pill.
- The typed date's field has no width of its own and takes the room (an unsized `TextField`
  fills what it is offered).
- The headline, the month button and the actions needed nothing: on 320 the longest month
  ("September 2026") and the two arrows fit, and Cancel and OK do.

The reference's calendar does the same: its day grid divides the width it is given by seven.

## 2. The command palette fits above the keyboard

### What was wrong

Milestone 866 held a centred panel inside what the window shows and started one taller than
that at the room's top, deliberately leaving its height alone: a dialog's text and buttons
cannot give way, and squashing it "would only move the spill inside the surface". The
palette is different: its height is mostly a list (320 by default) that scrolls. In landscape
with the keyboard up, a phone shows about 110 of height under the status bar; the palette
(about 390 tall) started there and the keyboard covered all of its list but the first row.

### The fix

An overlay's content can now say it **can give way** in height:
`Widget::overlay_fits_height` (default `false`). For such content, shown `Placement::Center`
and not the whole window, `Ui::process_overlays` lays it out again **forced** to the height of
what the window shows when it is taller than that, exactly as milestone 866 does for the width.
What gives way is the content's own business; for the palette it is the list:
`ListHeight` keeps its height where there is room and shrinks (`flex_shrink: 1`,
`min_height: 0`) where there is not, while the field keeps its own. The list scrolls in what
is left, and its scroll keeps the highlighted row in view as before.

The palette's vertical margin is **kept where it fits and given up where it does not**. The
panel is only laid out again when it is taller than the whole room, so a panel that fits
inside the room but not inside room less its 24 + 24 is centred with less margin, and one
that does not fit at all fills the room. Across, the margin stays (milestone 866). The
difference is deliberate: in landscape with the keyboard up, the 48 of vertical margin would
be the whole of the list.

The new hook is forwarded by every transparent wrapper (`Box`, the `transparent!` macro,
`Responsive`); the guard test that lists the trait's hooks caught the macro's missing one.

Only the palette opts in. A dialog keeps milestone 866's behaviour (starts at the room's top),
and letting an `AlertDialog`'s content scroll when it is taller than the window is still a
question of its own.

## 3. The `shader_gradient_noise` golden

### What was wrong

Not a rendering regression. The golden draws a test shader (milestone 792) whose value noise
is hashed with the usual `fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453)`. WGSL leaves
the precision of `sin` to the implementation, the arguments here run into the hundreds, and the
result is multiplied by 43758: the noise *is* the driver's last bits of `sin`. The golden was
blessed under lavapipe (WSL, the CI pin); there it still passes (milestone 866's run, on
the current mesa). On the Windows hardware adapter the same shader draws 1098 pixels of
different grain (first seen in milestone 861's run, which ran on Windows), every one of them
grain; the gradient under it matches.

### The fix

The test's hash works on the cell's integers instead (a PCG-style mix of `u32`s, then 24 bits
to a float): integer arithmetic is exact on every GPU, so the golden pins the shader path and
not one driver's `sin`. The golden was re-blessed under WSL (lavapipe, mesa 25.2.8), and the
same golden then **passes on the Windows hardware adapter** too (`custom_shaders`, 10 of 10):
the grain is the same on both. The other tests in the file (colours as written, the clip,
the uniforms, masks, GPU passes) were untouched and pass on both.

## Tests

- `datepickerdialog::the_calendar_shrinks_to_a_narrow_window`: on windows 320 and 360 wide the
  picker is at 16 and the room wide, its columns are (room − 24) / 7 and every node it
  announces (days, arrows, month button, Cancel, OK) lies inside the panel; on 423 the columns
  are 48; the list of years and the typed date fit on 320; a theme `min_day_width` of 48 stops
  the columns shrinking; on 240 they stop at 32.
- `commandpalette::fits_window_tests::in_landscape_with_the_keyboard_up_the_list_shrinks_above_it`:
  800 × 360 with a 24 status bar and a 200 keyboard: the palette lies between 24 and 160, its
  field whole inside it, its list shorter than 320 and above the keyboard; with the keyboard
  down it fills the 336 under the status bar; on 800 × 800 the list keeps its height.
- The same test checks a picker docked in a page, out of a dialog: its columns stay 48.
- The milestone 866 tests still pass (`fits_window_tests`, the dialog and date picker tests).

The calendar test was written with the fix and was not run against the build before it,
where every column is 48 at any width, which its assertion on 320 (columns of 37.7) cannot
accept; its docked case did catch a regression of the fix itself (see the goldens). The landscape palette test
failed on the first version of the fix (the panel was 136 tall, its list still 287 and
running past it: the column holding the field and the list kept its content's height), which
is how the `PaletteBody` that gives way came in.

## Goldens

`cargo test -p frus-test --tests --no-fail-fast` under WSL with `CARGO_INCREMENTAL=0`:
after the fix, one golden moved, `m3_date_picker` (a picker docked in a page), and it was a
regression of the fix, not accepted. The first version measured the calendar's row by its
columns' floors and drew the calendar 248 wide (fixed: a width, not a basis, above); the
second moved the weekday initials by a fraction of a pixel (443 pixels on the initials' row
only), because they were centred by the cell's flex alignment rather than the `Container`
they had been centred by; they are again. With both fixed, `m3_expressive` and
`custom_shaders` pass and match the goldens, and the full run before them had every other
target green (287 tests). `shader_gradient_noise` is the one golden re-blessed (above).

## Device check

Release APK of the demo, on the Huawei STK-L21 (Android 10, 1080 × 2340, density 408),
"Overlays and panels", the command palette opened from its button, which focuses its field
and brings the keyboard up (SwiftKey):

- **Landscape, keyboard up**: the palette sits between the status bar and the keyboard, its
  bottom edge on the keyboard's top. The field shows whole, then the "File" heading and
  "New file"; a swipe on the list scrolls it ("Open file", "Save") under a field that stays.
  In milestone 866 the same screen showed the field and "New file" and the keyboard covered
  the rest of a list 320 tall.
- **Portrait, keyboard up**: unchanged from milestone 866: the whole list, 24 off each side,
  between the status bar and the keyboard.

The narrow date picker was not looked at on a phone (no phone here is under 392 wide); its
evidence is the test at 320 and 360.

# Milestone 866 — A centred panel fits the window it is shown in

## Objective

On a Huawei phone about 423 dp wide in portrait, the `CommandPalette` was wider than the
screen and cut off on both sides: "earch people…", "ovelace", and the short rows and the
group heading gone entirely. A panel shown over the window must fit what the window shows,
whatever width it would like, and stay clear of the status bar, a cutout and the keyboard.

## What was wrong

The palette's surface asked for `width: 560` and nothing bounded it. Its docs said "never
wider than the window", and the overlay walk (`Ui::process_overlays`) did have a clamp —
"nothing wider than the window": when an overlay's natural width passed the window less its
own margin, it was laid out again with the window's width *offered* (`Constraints::scroll`).
That folds a dialog whose width comes from its words, but a box with a width **of its own**
outranks an offered width in the layout engine, so the palette came back 560 wide, was centred
at `(423 - 560) / 2 = -68`, and lost 68 dp off each side.

Three neighbours had the same shape:

- The palette had **no margin**, so even a working clamp would have put it flat against both
  edges.
- A `Dialog` given a floor (`min_width`) wider than the window kept it: the floor outranks
  a width too.
- The `DatePickerDialog` is a `Dialog` with `min_width = max_width = 360`, held 40 off the
  sides by the dialog's inset: it needed 440, and spilled 8 off each side of the same phone.

And the centred placement used the whole window: a panel centred over the keyboard or under a
landscape cutout was centred there, partly hidden.

## The reference

A dialog is padded by `viewInsets + insetPadding` (40 across, 24 down by default) and the
route is wrapped in a safe area; inside that, the panel's own width is honoured *up to the
constraints*: a box asking for 560 in 343 of room is 343 wide. The date picker passes its own
inset, 16 across and 24 down, precisely so its 360-wide calendar fits a phone.

## The fix

**In the shared path, not the palette.** Every centred overlay goes through
`process_overlays`, so the clamp lives there:

1. **The room is what the window shows.** For `Placement::Center`, the bounds are the window
   less `MediaQuery::safe()` — the status and navigation bars, a cutout, the keyboard
   (`contextmenu::safe_window`, already used by the menu at the pointer since J860). A panel
   whose natural size is the whole window (a full-screen `SearchView`, a `FullScreenDialog`)
   is exempt: it is the window, and deals with the bars itself.
2. **A chosen width is a wish.** When the content is wider than the bounds less its margin, it
   is laid out again **forced** to that room (`Constraints { tight: true, .. }`), so a width
   of its own no longer outranks it. `Layout::compute_tight` now overrules a floor too: a
   `min_width` above the forced width comes down to it.
3. **Centred in the bounds**, and a panel taller than them starts at their top rather than
   above it.
4. **The keyboard is not counted twice.** A centred panel is placed above the keyboard, so its
   content is told the keyboard covers none of it: the overlay's description has its
   `view_insets` removed as well as its padding (J860 removed only the padding, and installed
   nothing when the padding was zero). A `Scaffold` or a `SafeArea` built inside a dialog
   shrank for the keyboard a second time. The reference does the same inside a dialog.

**What counts as the window.** A panel is the window only when it is the window's size to
within half a pixel on both axes, laid out (for placing it) or as its root asks (for the
keyboard, decided before it is built): a full-screen `SearchView`, an open `OpenContainer`. A
panel merely *bigger* than the window — a 560-wide palette in a split-screen window 360 × 380
— is not, and is held inside what the window shows. A `FullScreenDialog` builds its panel on
the page, with the page's insets, and is unaffected.

**Every placement is clamped, not only `Center`.** The forced relayout applies to whatever
overlay is wider than the window less its margin: a drawer, an anchored menu or a hover card
wider than the window is now as wide as the window, where before its own width won and it ran
off the edge. That is what the reference's constraints do too.

**What happens when the application asks for more than fits: it is clamped.** The width the
application gives is honoured exactly where the window has room for it, and becomes the room
where it has not; the rows fold their labels into it. A spill is never the better answer on a
touch screen, where a button drawn at a negative x is a button nobody can press.

### The palette's margin

`CommandPaletteTheme::inset_padding` and `CommandPalette::inset_padding`, defaulting to
`COMMAND_PALETTE_INSET_PADDING`, 24 on every side. It goes on the shared `Surface` as its layout
margin, which is how an overlay tells the clamp how far off the edges it wants to be held.

Why 24 and not a dialog's 40: a dialog hugs a few lines of text, while the palette is a list
whose rows carry an icon, a label and keys. On a phone 360 wide, 40 would leave 280 for that.
24 is the reference's vertical dialog inset and the margin of a medium-width layout. Where
the window is wide enough for 560 the margin is never felt: the palette is centred.

### The date picker's inset

`DatePickerDialogTheme::inset_padding` and `DatePickerDialog::inset_padding`, defaulting to
`DATE_PICKER_INSET_PADDING` (16 across, 24 down), the reference's. A `Dialog` learned a
crate-private fallback (`inset_fallback`) that answers from the widget's own theme before the
dialog theme, since the date picker builds its dialog before any theme is known. On a window
narrower than 392 the calendar's columns are still 48 each; the panel is clamped to the room,
and the calendar inside it is not yet made to shrink (left for a later step).

### The others checked

- `AlertDialog`, `SimpleDialog`, `Dialog`: auto width with a 40 inset; already folded by the
  clamp, and a `min_width` wider than the window is now clamped (tested).
- `CupertinoAlertDialog`: 270 wide; fits every phone, and is now held inside the safe area.
- `SearchView`: full screen on a phone (exempt, it is the window); a floating panel under the
  bar on a desktop.
- Menus (220), dropdown menus (240), hover cards (320), rich tooltips (320): anchored
  placements, already nudged inside the window; the forced relayout applies to them too.
- Bottom sheets and side sheets: full width / against an edge, unchanged.

## Tests

- `commandpalette::fits_window_tests::a_palette_in_a_small_window_stays_under_the_status_bar`:
  in a window 360 × 380 with a 24 status bar the palette is at x = 24, 312 wide, below the bar.
- `dialog::a_scaffold_in_a_dialog_does_not_make_room_for_the_keyboard_again`: a 200-tall
  scaffold built inside a dialog keeps its 200-tall body with a 400 keyboard up, and the dialog
  sits between the status bar and the keyboard.

- `commandpalette::fits_window_tests`: on a 400-wide window the palette is at x = 24 and
  352 wide; on a 1000-wide window it keeps 560, centred; `width(900)` on 600 is clamped to
  552, `width(300)` is kept and centred; the margin is the palette's, then the theme's; with
  a 300 cutout on the left in landscape it sits clear of it, and with the keyboard up it sits
  between the status bar and the keyboard.
- `dialog::a_dialog_wider_than_the_window_is_clamped_inside_its_inset`: a `min_width(600)`
  alert on 400 is at 40, 320 wide; on 1000 it is 600.
- `datepickerdialog::the_picker_fits_a_phone_and_its_inset_is_themeable`: on 423 the picker
  is 360 wide inside its 16, and on 400 it is at x = 20, 360 wide (held 40 off, it would be
  clamped to 320); a theme inset of 60 squeezes it to 303; the picker's own inset
  beats the theme's.

## Goldens

`cargo test -p frus-test --tests` under WSL (CI's mesa): one golden moved,
`dialog_actions_stacked`. That alert, at twice the font size, is 356 tall in a window 340
tall: it used to spill 8 off the top and 8 off the bottom, and now starts at the top and
spills 16 off the bottom. Accepted: the start of a panel (a title, a palette's field) is
what is read first, and a panel too tall for its room is the separate question of letting
its content scroll. Every other golden is unchanged.

## Device check

Release APK of the demo on the Huawei (Android 10, 1080 × 2340), "Overlays and panels":
the command palette and "Search people" both open whole, in portrait and in landscape.

- Portrait, keyboard up: the palette sits 24 dp off each side, between the status bar and the
  keyboard; with the keyboard down it is centred again. Every row, the group headings and the
  placeholder ("Search people…", "Ada Lovelace") are whole.
- Landscape (about 890 dp wide): 560 wide, centred in the room left of the navigation bar,
  its top under the status bar.
- Landscape with the keyboard up leaves about 110 dp of height: the palette starts at the top
  of that room, its field and first row showing, and the keyboard covers the rest of its
  list. The height is not squashed (see above); a palette whose list shrinks to the room left
  is a later step.

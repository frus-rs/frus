# Milestone 990 — Apple-style checkbox and radio, and adaptive ones

Issue #595: `Checkbox` and `Radio` drew only their Material look. There was no Apple-style
checkbox or radio button, and no `adaptive` form that picks the look from the theme's platform,
as `Switch::adaptive` and `CircularProgressIndicator::adaptive` already do.

## The widgets

- **`CupertinoCheckbox`** (`new(checked)`, `maybe(Option<bool>)` for three answers). The
  reference's box: 14 pixels with a 4-pixel corner, white with a light grey outline when off,
  filled in the system blue with a white tick when on, a dash when partly on. The tick and the
  dash are 2-pixel strokes with round ends through the reference's points.
- **`CupertinoRadio`** (`new(selected)`). A 14-pixel disc in an 18-pixel box, white with a
  0.3-pixel hairline when not chosen, blue with a white dot of radius 2.975 when chosen.
  `.checkmark_style(true)` draws a chosen radio as a blue tick and an unchosen one as nothing, as
  an Apple list does.
- **The states are the reference's.**
  - Unavailable: white at half strength, with a faint outline and a grey mark.
  - Pressed: a 15 % black shade (white in the dark).
  - Focused: Apple's focus ring, made from the fill colour as `CupertinoButton` and
    `CupertinoSwitch` make theirs. The outline goes while the keyboard is on the control.
  - Dark: the blue is deeper (rgb 50, 100, 215) and the mark pale blue. A box or disc that is
    not filled is its colour as a gradient, 14 % at the top and 29 % at the bottom (8 % and 14 %
    when unavailable).
- **Neither animates, as the reference's do not.** Apple's checkbox ticks at once. The issue's
  "animate as the reference's do" is therefore met by not animating.
- **The tap square follows the reference.** The checkbox reserves 44 pixels on a touch platform
  and its own 14 on a desktop; `.tap_size()` sets another. The radio's box is 18 pixels
  everywhere.
- **Every colour can be set.** The checkbox has `active_color`, `inactive_color`,
  `check_color`, `focus_color` and `side`. The radio has `active_color`, `inactive_color`,
  `fill_color` and `focus_color`.

The radio, like frus's `Radio`, sends one message when pressed (`on_select`) and does not
know how to turn itself off.

## Adaptive

`Checkbox::adaptive(checked)`, `Checkbox::adaptive_maybe(value)` and `Radio::adaptive(selected)`
return `AdaptiveCheckbox` and `AdaptiveRadio`. They build the Apple-style widget under a theme
whose platform is iOS or macOS, and the Material one everywhere else. This is `AdaptiveSwitch`'s
pattern: the parts are kept until the theme is known, then a `ThemeBuilder` picks the widget.
Only what both looks share can be set on them: the messages, `enabled`, the active colour, the
check colour and the semantic label.

## The gallery

The demo's Apple-style screen has a new "Checkboxes and radios" section. It shows a checkbox, a
three-answer one, an unavailable one, three radios, the checkmark style, and the adaptive pair
labelled with the theme's platform.

## Tests

- `cupertinocheckbox::tests` (8) cover:
  - the box's size, corner and colours, and the 44- and 14-pixel squares;
  - the tick's points and round caps, and the dash;
  - the dark look and the unavailable look;
  - the pressed shade and the focus ring;
  - the click order with three answers, and `mixed` for a reader;
  - the adaptive checkbox's choice on iOS, macOS, Android and Windows.
- `cupertinoradio::tests` (7) do the same for the radio, including the checkmark style.
- **Goldens:** `crates/frus-test/tests/cupertino_toggles.rs` renders every state, light and dark
  (`cupertino_toggles_light`, `cupertino_toggles_dark`), and the adaptive pair on iOS and on
  Android (`adaptive_toggles_ios`, `adaptive_toggles_android`). They were made under WSL, whose
  mesa is CI's.

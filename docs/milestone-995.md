# Milestone 995: the Apple-style pull-down menu

Issue #598, second part. `MenuAnchor` draws a Material menu: a card with a shadow and square
rows. On Apple's platforms a button that offers choices opens a pull-down menu instead: a
translucent panel over a blur of the screen, with continuous corners, rows split by
hairlines, groups split by a band, and a panel that grows out of the button. This milestone
adds that menu, ported from the reference's `CupertinoMenuAnchor` (`menu_anchor.dart` in its
Cupertino library).

## The API

```rust
CupertinoMenuAnchor::new(button, model.menu_open, Msg::CloseMenu)
    .item(CupertinoMenuItem::text("Copy").trailing_icon(Icons::CONTENT_COPY).on_pressed(Msg::Copy))
    .item(CupertinoMenuItem::text("Share").subtitle(Text::new("With people nearby")).on_pressed(Msg::Share))
    .divider()
    .item(CupertinoMenuItem::text("Delete").destructive().on_pressed(Msg::Delete))
```

- **Where "is it open" lives.** As with `MenuAnchor`, the application holds the flag, and a
  press outside the panel sends the dismiss message. A row sends its own message. The
  application acts on it and closes the menu, as the reference's rows close their menu and
  then run their action.
- **`CupertinoMenuItem`** is a title, with optional:
  - a paler subtitle;
  - a leading picture in a 32-point column;
  - a trailing picture in a 44-point column;
  - `destructive()`, which turns the title and the icons red.

  A row without `on_pressed` is disabled, its title grey. `leading_icon` and `trailing_icon`
  take the title's colour when the row is built, so the order the row is described in does
  not matter. If any row has a leading picture, every row keeps the column, so the titles
  line up.
- **`CupertinoMenuDivider`** (or `.divider()`) is the eight-point band between groups. No
  hairline is drawn next to it.
- **`.width()`** overrides the panel's width. By default the panel is 250 points wide, or 262
  on a screen at least 768 points wide.

## The look

- **The panel.** It is cut to continuous corners of 13 (`ClipRSuperellipse`, milestone 994).
  It blurs what is under it with a sigma of 30, then lays a translucent fill over it:
  `#F2F2F2` at 80 % in light, `#2D2D2D` at 80 % in dark.
- **The shadow.** It is the reference's: spread 50, blur 50, black at 12 %. It is painted
  only outside the panel (an even-odd path: the shadow's box minus the curve), because the
  panel is translucent and a shadow under it would darken it.
- **The rows.**
  - The least height is 44.
  - The title is 17 on a 22-point line, held to two lines. The subtitle is 15 on 20.
  - Each takes the reference's tracking.
  - The highlights while pressed, focused and hovered are the reference's colours.
- **Hairlines.** A hairline of the separator colour goes between two adjacent rows.

## Where it goes

The new `Placement::PullDown` ports the reference's positioning (`menu_anchor.dart:940` and
`:1285`):

- The panel goes below the anchor when the anchor is in the upper 55 % of the screen, and
  above it otherwise.
- It lines up with the anchor's start edge in the left two fifths of the screen, with its end
  edge in the right two fifths, and is centred on it between.
- It stands eight points off the anchor.
- It flips across the anchor when it would leave the screen. Where flipping does not help, it
  is held eight points inside the screen.

The screen here is the safe area. A panel taller than the room is laid out again at the
room's height, and its rows scroll.

The panel opens by fading in and scaling up from the anchor's edge, the point nearest the
anchor. It closes the same way. Six placement unit tests cover opening below and above, the
three alignments, the flip, and a panel wider than the screen.

## A fix in the GPU compositor

A backdrop filter under a path clip blurred the whole box the path sits in, not the path.
When the compositor bound the filtered backdrop to its draw, it gave the draw a white mask
in place of the layer's own. It now passes the draw's mask, so a blur under continuous
corners, or under any path, stops at the curve.
`a_backdrop_cut_to_continuous_corners` checks a corner pixel outside the curve.

## Where it differs from the reference

- **No swipe to select.** The reference lets a finger slide across rows and pick the one it
  lifts on. Here a row is pressed like a button.
- **No long press on the anchor.** The application opens the menu from its own button.
- **The blur has no saturation boost.** The reference adds a colour matrix that brightens
  the blurred backdrop. A plain blur is drawn here.
- **The springs are critically damped.** The opening spring's 1.5 % overshoot does not show
  at this size.
- **The panel does not grow in height** as it opens. It scales as a whole.
- **The highlights are plain alpha.** The reference blends them with multiply and plus
  modes. Here they are laid over the fill with plain alpha.
- **The picture columns' midpoints** are set for the default icon sizes, 15 points leading
  and 21 trailing. A picture of another size sits a point or so off the reference's place.

## Checks

- Goldens over stripes, on an iOS platform, 390 × 520:
  - `cupertino_menu_light`;
  - `cupertino_menu_dark`;
  - `cupertino_menu_leading`, with a check mark in the leading column;
  - `cupertino_menu_upwards`, with the anchor low on the screen.
- `a_backdrop_cut_to_continuous_corners` (rsuperellipse tests).
- Six placement unit tests in `cupertinomenu.rs`.

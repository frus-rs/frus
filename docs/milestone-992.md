# Milestone 992: the large title belongs to the list

Issue #596. `CupertinoNavigationBar::large()` drew a fixed large title. On iOS the large title
belongs to the list: it scrolls up with it, hands over to the small title in the bar, and grows
when the list is pulled down. `CupertinoSliverNavigationBar` is that bar.

## The bar

`CupertinoSliverNavigationBar::new(title)` is a sliver, for a `CustomScrollView` or the headers
of a `NestedScrollView`. It takes the same controls as `CupertinoNavigationBar`: a leading
widget or the back chevron with the previous page's title, a trailing widget, its colour, its
hairline, its padding and its blur.

- **Always pinned.** The bar keeps 44 pixels under the status bar. Expanded, the large title
  adds 52 under it, so the header goes from `top + 44` to `top + 96`.
- **The large title goes up with the list.** It is held by its bottom, 8 pixels above the
  bottom of the room under the toolbar, and that room closes as the list scrolls. When the
  room is smaller than the title, its top runs out of the room and is cut where the toolbar
  starts. An `Aligned` would have pushed the title down to fit, so it would not have moved
  with the list; the first unit test caught that.
- **The middle takes over.** Ten pixels short of fully collapsed, the large title fades out
  and the title fades into the bar's middle, both in 150 ms, as the reference's threshold and
  fade say.
- **A middle of the caller's.** `middle(widget)` replaces the title in the bar and shows
  throughout. With `always_show_middle(false)`, it waits for the large title to go, as the
  title does.
- **Stretch.** With `stretch(true)`, a pull past the top of the list grows the bar instead of
  pulling it down. The large title grows from its start by 3% for each part of its usual
  height that the pull adds, up to 10%, as the reference's `_RenderLargeTitle` does.

## Stretching headers

`SliverPersistentHeader::stretch(bool)` is new, and the bar uses it. A view pulled past its
start used to push all its slivers down by the pull. When its first sliver is a header that
stretches, that header now takes the room: its build is given an extent above `max_extent`,
and the slivers after it start under it. `SliverHeaderState::shrink_offset` stays 0 and
`progress()` stays 0.

## Not done

- **Snapping.** When a scroll ends with the large title half gone, the reference animates the
  list to fully expanded or fully collapsed. frus has no way yet for a sliver to steer its
  view's scroll position.
- **The page colour behind an expanded bar.** Inside a `CupertinoPageScaffold`, the
  reference's expanded bar takes the page's colour without a hairline, and fades to the bar's
  colour as it collapses. frus has no `CupertinoPageScaffold`, and without one the reference
  keeps the bar's colour, as frus does.
- **The search field and the bottom widget** of the reference's bar.
- **Text scaling.** The reference damps the large title's height under a large text size;
  here the 52 pixels stay.

## The example

`cargo run -p frus-demo`, then the Apple-style page: its bar is now this one, with stretch on.
Scroll the page to see the title go into the bar.

## Tests

- `cupertinonavbar::tests` (7 new):
  - at the top, the large title under the bar and no middle, 116 pixels in all;
  - half collapsed, the large title moved up with the list;
  - collapsed, the title in the middle and the bar pinned at 64, and the threshold ten short
    of collapsed;
  - a middle of the caller's, shown throughout or waiting;
  - pulled past the top, a stretching bar grows and its title grows 6% at 88 pixels; one that
    does not stretch is pulled down whole;
  - the back button and the trailing control at every extent;
  - in a `NestedScrollView`, the view scrolls exactly 52 and the bar stays 44 over the list.
- **Goldens:** `crates/frus-test/tests/cupertino_sliver_nav_bar.rs`, made under WSL, whose mesa
  is CI's:
  - at rest (`cupertino_sliver_nav_bar_rest`);
  - half collapsed (`cupertino_sliver_nav_bar_half`);
  - collapsed, dark (`cupertino_sliver_nav_bar_collapsed_dark`);
  - stretched by a pull (`cupertino_sliver_nav_bar_stretched`).

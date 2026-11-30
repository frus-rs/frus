# Milestone 860 — Menus at the press, Back closes the top overlay, and the end of a page clears the navigation bar

## Objective

Four faults seen on a phone (Android 10, three-button navigation) with the demo application:

1. On the overlays screen, a long press in the middle of the canvas opened its context menu in
   the top-left corner of the screen, over the status bar, instead of at the finger.
2. With that menu open, **one** system Back closed the menu **and** left the page.
3. The menu's rows showed keyboard shortcuts ("Ctrl+X") on a touch phone, and the screen said
   "Press Ctrl+K, right-click the canvas".
4. On every screen whose body scrolls without a bottom bar, the end of the page stayed behind
   the navigation bar's buttons, even scrolled to the very end: nothing added the bar to how far
   the page scrolls. An application built with frus got this without doing anything wrong.

## Root causes

**1. The point of a long press was lost on its way to the menu.** When the hold fires, the
shell finds the widget the long press is registered on in the tree it holds and asks it for
`on_long_press_at(point)`, falling back to the point-less `on_long_press()`, which a context
menu answers at the window's corner. The canvas's menu sits inside `ResizablePanels`, which
builds its panels during layout from the room it is given (a layout builder): what it builds
lives for the frame and is not in the tree the shell holds, so the lookup found nothing
(`find_widget` returned `None` for the registered identity) and the fallback opened the menu
at `(0, 0)`. A right-click on the canvas on a desktop reached nothing at all, for the same
reason. Any widget built during layout (a layout builder's content, a list's row) had the
same fault. Separately, several wrappers that forward a long press (the animated wrappers'
shared implementation, `Responsive`, `GestureDetector`) forwarded `on_long_press` and
`on_secondary_tap` but not their `_at` variants. A test through the shell's frame
(`a_long_press_opens_the_canvas_menu_under_the_finger`) showed the menu's first row at
`(46, 13)` for a press at `(276, 414)`.

**2. A menu opened in the corner had no dismissal.** An anchored overlay whose anchor has left
the window is given neither its press-outside barrier nor its entry in the list Back and Escape
close from, so a departing page's menu cannot swallow the next press. A menu at the pointer is
anchored on a zero-size rectangle at the point, and the test `anchor.x + anchor.width > 0` is
false for a point on the window's left or top edge: the menu opened at `(0, 0)` counted as off
screen. With nothing to close, Back went to the router and popped the page; the menu went with
it. The same check also skipped the nudge that keeps the menu inside the window.

Every other overlay kind was checked through the shell (see Tests). One more had no dismissal at
all: `DropdownButton`'s open list, which a press outside, Escape, Back and the back swipe all
went past.

**3. Shortcut labels had no notion of platform.** `MenuItem::shortcut` was always painted.
Android's and iOS's own menus show none (Android shows them only with a hardware keyboard
attached); the desktops' all do.

**4. A page's body is told about the system's bars, not padded for them — and nothing below
used what it was told.** Since milestone 421 the scaffold hands its body a description whose
bottom says the navigation bar covers 48 px, so a background or a list can run under the bar. A
`SafeArea` reads it; a scroll area did not, so its scroll extent ended at the window's bottom
edge, under the buttons. A scroll view in the leading toolkit pads its ends by that description
when it is given no padding, for exactly this reason.

## Design

- **The point travels, and the frame keeps what answers it.** New `Widget::on_long_press_point`
  and `Widget::on_secondary_tap_point` hand the frame a closure from a point to the message
  (the same arrangement milestone 855 gave a list row's keys): the frame keeps it with the
  target, and the shell asks it first, then the tree and the widgets the frame built
  (`Ui::built_widget`, from milestone 858, which landed meanwhile). `ContextMenu` answers both.
  `on_long_press_at` and `on_secondary_tap_at` (and the new hooks) are forwarded by every
  wrapper that forwarded the point-less form. A point on the window's edge is on screen:
  `Placement::Pointer` overlays use an inclusive test.
- **Inside the safe area.** `Placement::Pointer` places the menu in the window less
  `MediaQuery::of().safe()` (status bar, navigation bar, cutouts, keyboard), flipping and
  shifting as before (`contextmenu::safe_window`). Insets that leave no room are ignored.
- **Back closes only the top overlay**, which was already the shell's order (selection bar,
  then the topmost dismissal, then the router); the fixes above give every overlay a dismissal.
  The browser's Back now follows the same rule: when the browser goes back with an overlay open,
  the shell closes the overlay instead of handing the location to the application, and puts the
  page's entry back (`History::kept`), so the next Back leaves the page.
- **Shortcut labels by platform, overridable.** `MenuTheme::show_shortcuts: Option<bool>`
  (context menus, menu bars, popup menus, menu anchors) and
  `CommandPaletteTheme::show_shortcuts`: unset, shown on the desktops and hidden on Android and
  iOS; a theme or a menu's own `menu_style` says otherwise (an application that knows a keyboard
  is plugged in says `Some(true)`). Hidden keys take no room in the menu's width. The demo's
  words follow the platform: on a desktop "Press Ctrl+K (Cmd+K on a Mac), right-click the
  canvas", on a phone "Open the palette with its button, press and hold the canvas or a name".
- **Scroll areas clear the system's bars by default.** A `SingleChildScrollView` or a
  `ListView` (and so a `GridView`, built on one) given no padding pads its ends, inside the
  viewport, by the description's padding: both ends along the axis it scrolls, never its sides
  (as in the leading toolkit; a column inside a navigation rail or a table's body is not against
  the window's side, and a `SafeArea` deals with the sides). Its content is told the ends were
  dealt with (`MediaQuery::remove_padding`), so a nested scroll area or a `SafeArea` does not
  pad twice. In a scaffold with a bottom bar or an app bar the description already says nothing
  is covered there, and nothing is added. As in the leading toolkit, a padding given to the area
  replaces this; `.safe_area(false)` turns it off for an area that deals with the bars itself.
  In both cases the content is still told the ends were dealt with, so a list in a padded
  column does not pad the bars halfway down the page.
- **An overlay's content is told what its placement dealt with.** Overlays are laid out under
  the window's description, which says the bars cover its edges; a list in a dialog padded
  its ends by the status bar and the navigation bar. As the reference does for its popup,
  dropdown and sheet routes, the content of an overlay placed inside the window (a dialog, a
  menu, an anchored panel, a palette) is told no edge is covered, and a bottom sheet's is told
  its top is not; a drawer and a snack bar, against the window's edges, keep the whole
  description. The overlay itself is still placed against the window's own description (a menu
  at the pointer keeps clear of the bars). A full-screen dialog reads the insets where it is
  built, on the page, and keeps clear of them. The padding the walk found is kept in the widget
  (`scroll::SafeEnds`), read where the scroll branch reads its padding, because the surface the
  widget's own override installs is already the narrowed one by then.

## Alternatives rejected

- **Padding the scaffold's body for the navigation bar.** Simple, and it would take away what
  milestone 421 gave: a background, a picture or a list running under the translucent bar.
- **Adding the bars on top of an explicit padding.** A screen with its own header and footer (the
  forge example's chrome) gives its scroll area a padding precisely because it already keeps
  clear; adding the bars again would double the room. Replacing is the leading toolkit's rule
  and keeps the opt-out obvious.
- **Hiding shortcut labels by pointer kind at run time.** The menu does not know which pointer
  will open it; the platform is what the native menus key on.

## Tests

All of them fail before the fix (run on the tree before, then after):

- `frus-demo` (`tests.rs`, through the shell's frame at the test phone's logical size,
  424 x 918): `a_long_press_opens_the_canvas_menu_under_the_finger` (menu row at `(46, 13)`
  before), `back_closes_the_canvas_menu_and_keeps_the_page` (location `/` after one Back
  before),
  `the_frame_keeps_what_the_canvas_menu_answers_for_a_point`,
  `a_right_click_opens_the_canvas_menu_at_the_pointer`,
  `the_display_screen_scrolls_its_end_above_the_navigation_bar` (the scroll extent with a
  48 px navigation bar is 48 px longer than without; equal before).
- `frus-shell` (`back_closes_overlays_tests.rs`, a router whose second page holds an open
  overlay of each kind: dialog, alert, Apple-style alert and action sheet, bottom sheet, drawer,
  popup menu, menu anchor, context menu, menu bar, dropdown button, dropdown menu, command
  palette, search view, open container, floating button menu, generic portal): the system's
  Back closes the overlay and keeps the page, and the next Back leaves it; Escape closes it; the
  back swipe from the leading edge does not take the page. `history.rs`: the browser's Back over
  an open overlay keeps the page and its entry.
- `frus-widgets`: `contextmenu.rs` — the keys are shown on the desktops and not on phones,
  the theme and the caller outrank the platform; a menu at the pointer keeps clear of the
  status and navigation bars, and one opened in the corner is still closed by Back.
  `scroll.rs` — the end of an area can be scrolled clear of the system's bars; a padding of its
  own replaces it, `safe_area(false)` turns it off, a nested area pads once.
- `frus-gpu` (`offscreen.rs`): `what_comes_after_a_backdrop_is_drawn_over_it`, the scrim case
  below.
- `Driver::set_insets` is new, to give the shell's frame a phone's bars.
- `Driver::frame` now steps the switchers and presences, as the window's frame does. Without
  it an `OpenContainer` closed through the driver stayed open for ever, and the overlay test
  above failed for it although the application closes it.

## Device evidence

See the PR. Huawei STK-L21, Android 10, three-button navigation, release APK built from this
branch.

## Not done

- **A hardware keyboard on a phone** is not detected: Android shows menu shortcuts when one is
  attached. An application can say `show_shortcuts: Some(true)` in its theme.
- **A scroll area that does not reach the bottom of the window** still pads its end by the
  navigation bar when the description says the bar is there (a list in the top half of a body
  with something under it): the description says nothing about where the area is, as in the
  leading toolkit. Give it a padding of its own, or `.safe_area(false)`.
- `CustomScrollView` (slivers) does not pad itself; a `SafeArea` around its content does.
- The browser's Back over an open overlay is covered by the history state machine's test, not
  in a browser.

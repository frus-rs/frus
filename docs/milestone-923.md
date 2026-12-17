# Milestone 923 — An Apple-style scrollbar

Part of the Cupertino family in the stability audit (T-54), after the form (922).

## Objective

`CupertinoScrollbar`, and the Apple style for every scrollbar under an iOS or macOS theme,
matching the reference's:

- a thumb 3 points thick, 3 clear of the edge it runs along and 3 clear of either end of the
  track, with corners of 1.5 and at least 36 long;
- black at 35 % on a light theme and white at 50 % on a dark one, the same colour at rest,
  under a pointer and held;
- held, growing to 8 thick with corners of 4 over a tenth of a second, and back when let go;
- arriving when its area moves, waiting 1.2 seconds after the area stops, and fading in and out
  over a quarter of a second;
- the wrapper showing the bars of the scroll areas under it on any platform, a phone included.

## Design

The scrollbar is drawn by the layout walk for every scroll area, from the theme in force there,
and already had a platform variant for Android. The Apple style is a second one: a
`ScrollbarTheme::cupertino` switch, unset meaning "under an iOS or macOS theme", picks its
defaults for every number the bar is made of. A theme's own number still wins, so an
application can keep the Apple look and change one measurement. New theme fields carry what
the style needs that the default bar never did: the margin from the track's ends, the thickness
and corners while held, and the two timings.

The timings are the only part the walk cannot apply by itself: the fade runs in the runtime,
between frames, where there is no theme. Each scroll area now records its bar's timing as it is
laid out (`Scrollable::scrollbar_timing`), and the runtime reads it from there. The runtime's
fade state gains a `grip`, which approaches 1 while the bar is held and back to 0 after, over a
tenth of a second; the walk sizes and rounds the thumb from it.

`CupertinoScrollbar` is a theme tweak over its child: it sets the switch, a new `shown` field
that draws bars where the platform has none, and any measurement it was given. A scroll area
that set its own `scrollbars` keeps its word.

## Left out

- The haptic tick when a held thumb starts or stops moving: there is no haptics API on the
  thumb path yet.
- A finger taking hold of the thumb with a long press, as on iOS: this framework's bars are
  taken hold of by a pointer only, on every platform.
- Tapping the track to page towards the tap is not done by this framework's bars on any
  platform, so the reference's iOS exception has nothing to switch off.
- A horizontal bar: as before, no bar is drawn along the horizontal axis.

## Tests

- Unit (`cupertinoscrollbar.rs`): the wrapper drawing a thin Apple thumb on a phone that has no
  bar of its own, in black at 35 % and white at 50 % in the dark; a macOS theme drawing it
  without the wrapper and a Linux theme drawing the default; a held thumb grown to 8 with
  corners of 4 and the same colour, and the wrapper's own numbers; the Apple timing recorded on
  the area and the bar still there a second after the area stopped, where the default one has
  gone.
- Shell (`cupertino_scrollbar_tests`): scrolled by a finger, the thin bar arrives, lingers and
  goes; taken hold of by a mouse, the thumb grows to 8 and shrinks back when let go.

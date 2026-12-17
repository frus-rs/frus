# Milestone 945: PopScope, a screen that will not be left

Milestone 944's notes example found a gap. On a phone a note opens in place of the list, and
the system's Back left the application instead of closing the note. An application had no way
to take Back: the router pops, and at the root the application leaves. Only a page's modes
(a list in multi-select, milestone 786) could answer it, through `Widget::back_dismiss`.
Escape on the desktop also asks those, so they are no place for "Back may not leave this
screen".

## What changed

- **`PopScope`** (frus-widgets, exported by `frus`): a transparent wrapper with
  `can_pop(bool)` and `on_pop_invoked(message)`. While `can_pop` is `false` and the scope is
  on screen:
  - Back sends its message instead of popping the screen or, at the root, leaving the
    application;
  - the edge swipe back does not start.

  With `can_pop` `true` it changes nothing. A refusing scope with no message does not take
  Back. The innermost scope answers.
- **A hook of its own**: `Widget::pop_scope()`, gathered by the layout into
  `Ui::top_pop_scope()`, the last built winning:
  - Every transparent wrapper forwards it (`forward_pop_hook!`), and `Responsive` and the
    boxed widget do too.
  - A modal barrier cuts the scopes under it, as it cuts the dismissals.
- **The order of Back** in the shell, unchanged but for the new fourth step:
  1. the selection bar;
  2. an overlay or a page's mode;
  3. a web view's history;
  4. a refusing `PopScope`;
  5. the router;
  6. leaving.

  Escape still asks only the focus path and the dismissals.
- The pages a router keeps built but does not draw are not laid out, so a scope on the page
  under the top one does not count.
- The navigation guide has "A screen that will not be left: `PopScope`", compiled by the CI's
  doc test.
- `frus-examples/notes` wraps the note shown in place in a `PopScope`, so Back closes it.

## Checked

- Widget tests:
  - a scope that may pop changes nothing;
  - a refusing scope answers Back and is not among Escape's dismissals;
  - with no message it does not take Back;
  - the innermost answers;
  - a `Keyed` around it keeps it;
  - a page's mode stays a dismissal, asked first.
- Shell tests through the driver:
  - at the root, a refusing scope keeps the application, then lets it go once `can_pop`
    turns `true`;
  - with a router, a pushed page that refuses stays and alone hears of it;
  - a refusing scope on the page under it does not stop the pop;
  - back at the root, that page's scope refuses.
- On the test phone (Android 10), the notes example with a note open in place:
  - the system's Back closed the note, and the application stayed in front, on the list;
  - a second Back, at the root with no scope, left for the launcher.
- The whole frus-widgets suite (2739), the type's doc example and the guide's, fmt, clippy on Linux, wasm and Android, rustdoc with warnings
  denied.

## Not done

- The reference also tells a scope of a pop that went ahead (`didPop` true). frus tells it
  only of the pop it refused.
- Android 13's predictive back animation: frus answers Back as a key, not as the platform's
  back callback.

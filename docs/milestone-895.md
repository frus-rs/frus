# Milestone 895 — Preferred orientations

There was no way for an application to say which ways up its screen may be held: no locking to
portrait, no page that goes landscape (audit T-21). The reference does it imperatively, with
`SystemChrome.setPreferredOrientations`.

## Design

Declarative, like the system bars (`AnnotatedRegion`): **the part of the tree that wants it says
so**, and the shell applies it.

- `DeviceOrientation` names the four ways a device is held (`PortraitUp`, `LandscapeLeft`,
  `PortraitDown`, `LandscapeRight`); `DeviceOrientations` is a set of them, in order of preference.
- `PreferredOrientations::new(orientations, child)` declares a set over a subtree. It is a plain
  single-child node, built like `AnnotatedRegion`, which already wraps whole screens.
- The walk collects every declaration in paint order, and `Ui::preferred_orientations()` answers
  with the **last** — the innermost shown. So a page can ask for landscape inside an application
  that is otherwise upright, and when the page leaves, the next one out applies again. The
  declarations ride the paint cache's capture and replay alongside the system-bar regions, so a
  page given back from the cache still states its preference.
- `Widget::preferred_orientations` is forwarded by `Box<dyn Widget>` and by every transparent
  wrapper, so a keyed page keeps it.

**On Android**, `DeviceOrientations::android_screen_orientation` turns the set into an
`ActivityInfo` constant with the reference's own table (checked against its source): a single
orientation maps to its constant, both portraits to `USER_PORTRAIT`, both landscapes to
`USER_LANDSCAPE`, portrait-up plus both landscapes to `USER`, all four to `FULL_USER`, nothing to
`UNSPECIFIED`, and a pair or triple Android has no constant for takes the first one listed. The
shell calls `Activity.setRequestedOrientation` straight through JNI: it is a call to the activity
manager and does not check its thread, so no Java helper is needed — but it needs the activity,
not the application context `ndk_context` holds, so the activity is kept at start-up beside the
system bars' handle.

**Only once asked.** Until a preference is ever declared nothing is sent, so an application that
never uses the widget keeps whatever its manifest says. Once one has been, its leaving sends
`UNSPECIFIED`, releasing the screen rather than keeping a page's landscape after the page is gone.

A desktop window and the web have no orientation to hold: nothing is sent there. iOS (supported
orientations) waits for its shell.

## Testing

Desktop: the mapping, case by case against the reference's table, including the first-listed
tie-break; a set's `contains`/`is_empty`; the innermost of two nested declarations winning; nothing
declared giving `None`; and a `Keyed` page still declaring. On the device, a dio page wrapped in
`PreferredOrientations([LandscapeLeft])` turns the screen to landscape when opened and lets it come
back when left.

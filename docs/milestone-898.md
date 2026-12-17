# Milestone 898 — The system bars: hidden, divided, scrimmed, and painted for real

Asked for while checking the Dio example in landscape: the reference lets an application hide
the system bars (full-screen video, games), choose the line between the navigation bar and the
content, and say whether the platform may lay a contrast scrim behind a transparent bar's
buttons. frus had none of the three. Checking them on the phone turned up a fourth, older gap:
**no bar colour frus asked for had ever shown on Android.**

## Objective

- `frus::system_chrome::set_enabled_system_ui_mode(SystemUiMode)`: `EdgeToEdge` (the default),
  `Immersive`, `ImmersiveSticky`, `LeanBack`, and `Manual { status_bar, navigation_bar }`,
  with the reference's meaning for each, kept across the platform's own changes.
- `SystemUiOverlayStyle` gains `navigation_bar_divider_color`,
  `navigation_bar_contrast_enforced` and `status_bar_contrast_enforced`, answered region by
  region like the colours and icons.
- What a region asks of a bar's colour, divider and scrim **shows on the screen**.

## The colours never showed

The test page painted the navigation bar blue. `dumpsys window` reported
`navigationBarColor=#ff0000ff` on the window, and the screenshot showed the theme's grey. On
Android the bar colours, the divider and the contrast scrims are drawn by views of the window's
own decor. A `NativeActivity` takes the window's surface (`takeSurface`), so the view hierarchy
never draws into it: the window keeps whatever it is told, and the screen shows the frame frus
drew under the bar. The window covers the whole screen (`mFrame=[0,0][1080,2340]`) and frus
draws edge to edge, so what shows in a bar's strip has always been the application's frame.

Milestone 503's "the navigation bar takes the bottom app bar's colour" was true for the wrong
reason: the bottom app bar paints down through the inset, under the bar. The icon half of #46
always worked, because the system UI draws the icons itself.

So the shell paints them (`app::paint_system_bars`), after the frame and in physical pixels,
in each bar's strip, as the platform lays them over a window it draws:

- **a colour a region states**. The theme's default answers for the icons only: with nothing
  stated, nothing is painted and the frame shows, as it always has. Painting the theme's
  background there would have covered every app bar that extends under the status bar.
- **the contrast scrim**, behind a bar that is transparent: one stated with no alpha, or one
  never given a colour (the frame shows through it). The scrim is the platform's own two values:
  90% white behind dark icons, 40% black behind light ones. The status bar is scrimmed only
  when asked. The navigation bar is scrimmed when asked, and also when a region makes it
  transparent without saying, which is the platform's default. A bar never given a colour and
  never asked about stays unscrimmed, so that no existing application changes look.
- **the divider**, one logical pixel (rounded to device pixels) along the content's edge of the
  navigation bar: the top of a bottom bar, the inner edge of a side bar in landscape.

The window calls are still made: they cost a call per change, and the window keeps them for
anything that reads them.

## Showing and hiding

`FrusSystemBars.setMode` (Java, on the UI thread):

- **API 30 and up**: `WindowInsetsController.show`/`hide` of the status and navigation bars,
  with `BEHAVIOR_SHOW_BARS_BY_SWIPE` (immersive), `BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE`
  (sticky) or `BEHAVIOR_SHOW_BARS_BY_TOUCH` (lean back, manual).
- **Before 30**: the decor view's `FULLSCREEN`, `HIDE_NAVIGATION`, `IMMERSIVE` and
  `IMMERSIVE_STICKY` bits. Only those are touched: the light-bar bits `apply` set stay, and no
  `LAYOUT_*` flag is added. A hidden bar therefore gives its room back to the content, and the
  insets frus reads from the content rect drop to zero on that side. A scaffold, a `SafeArea`,
  anything that reads the insets, lays out over the whole screen without being told. A sticky
  bar shown by a swipe lies over the content and moves nothing.

The mode is kept in the shell. The platform clears a hidden bar's state on its own (a touch in
lean back, the notification shade), and the mode is set again each time the window gets the
focus back (`WindowEvent::Focused(true)`), as the reference does on resume.

### Two things the insets needed

On the phone, the first build hid the bars and left the content where it was: nothing tells
the shell that the content rect moved. winit does not report `ContentRectChanged`, and the
keyboard's answer, polling for a second (milestone 750), was tied to the keyboard. Once a mode is
set, `FrusSystemBars` adds a global layout listener to the window. It runs after
`NativeActivity`'s own listener, which publishes the content rect, and calls
`nativeBarsMoved`. The shell then asks for a frame, keeps asking for 400 ms
(`system_chrome::settling`), and the insets follow at once. Setting a mode does the same.

The second was waiting behind it. The shell takes a keyboard-free **baseline** of the insets and
reads anything above it at the bottom as a keyboard. Hiding the bars lowers the baseline to
zero, so the navigation bar coming back would have been read as a 45 dp keyboard. A bar moving
now asks for the baseline to be taken again (`system_chrome::take_rebaseline`), unless a text
field has the keyboard up. A stale first reading is corrected by the layout listener's call
that follows it.

## Desktop, web, iOS

`set_enabled_system_ui_mode` is accepted everywhere and does nothing off Android, so the same
code builds and runs on every platform. Desktop windows have no such bars, and the browser owns
its own. iOS (`prefersStatusBarHidden`, `prefersHomeIndicatorAutoHidden`) is for a later
milestone.

## Testing

- `system_ui`: the divider and the contrast switches stay `None` unless stated, so the
  platform's own setting is never overwritten. Each bar takes its switches from the region
  against it (a header's status scrim says nothing of the bottom).
- `system_chrome`: each mode reaches the platform as its `MODE_` constant with the bars it
  shows; the mode asked for is kept.
- `app::system_bar_paint_tests`:
  - nothing stated paints nothing;
  - a stated colour fills its strip, in physical pixels;
  - the divider lies along the content's edge, in portrait and in landscape;
  - a transparent navigation bar is scrimmed unless let go;
  - the status bar is scrimmed only when asked, and never when opaque;
  - a hidden bar paints nothing.

On the Huawei STK-L21 (Android 10, API 29, three-button navigation), Dio Lab with a temporary
test page, not committed:

- **colour**: the navigation bar blue from y = 2224 (116 px inset at 2.625), where before the
  fix the strip stayed the theme's grey;
- **divider**: red, 3 px (one logical pixel), at y = 2224–2226;
- **scrim**: a transparent bar with dark icons reads (254, 254, 254) over the content's
  (245, 246, 248);
- **Sticky**: `vsysui=HIDE_NAVIGATION FULLSCREEN IMMERSIVE_STICKY LIGHT_STATUS_BAR`, the
  window's content insets zero, and the title 72 px higher at once; no strip painted;
- **Edge**: the title back, the blue strip and the divider back. The returning bar is not
  mistaken for a keyboard (it would have left the padding at zero and no strip);
- **NoNav** (manual, status only): the navigation bar hidden, the status bar's dark icons kept.
  A touch brings the bar back, and the strip and divider follow without any other input;
- **LeanBack**: hidden; a touch clears it; a trip through the notification shade sets it again
  on the focus coming back.

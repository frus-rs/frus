# Milestone 1020: a foldable's hinge and fold

Issue #594: frus knew nothing of a foldable's display features, the hinge, the fold and the
cut-outs that split a screen. `TwoPane` laid out two panes but could not find the hinge, and
a dialog could open across it.

## What reaches the application

**`MediaQuery::display_features`**, the reference's `displayFeatures`: a short list of
`DisplayFeature`s, each with:

- `bounds`, in the window's logical pixels (a fold has no width, or no height);
- `kind`: `Fold`, `Hinge`, `Cutout` or `Unknown`;
- `state`: `PostureFlat`, `PostureHalfOpened` or `Unknown`.

The list is a `DisplayFeatures` kept by value, at most four entries, so that `MediaQuery`
stays `Copy`. Real devices report one hinge or fold and at most a cut-out or two.

A feature **obstructs** the screen (`DisplayFeature::obstructs`) when it takes an area or
is half opened. Only such a feature splits the screen: a flat fold is a line nothing needs to
avoid. The splitting is the reference's (`sub_screens_in_bounds`). A feature at least as tall
as a sub-screen cuts it into a left and a right one; one at least as wide cuts it into a top
and a bottom one. The sub-screen used is the one closest to an anchor point, by default the
top-left one, or the top-right one in a right-to-left reading direction.

`MediaQuery::remove_display_features(sub_screen)` is the description as content inside one
sub-screen sees it. The features outside it are dropped, and the padding, view padding and
view insets are taken off on the sides it does not reach.

## What frus does with it

- **Dialogs, bottom sheets and every panel centred in the window** (`Placement::Center` and
  `Placement::Bottom`) open in the top-start sub-screen. They never sit across a hinge or a
  half-opened fold. A sheet is as wide as its sub-screen. These are the places the reference
  wraps in a `DisplayFeatureSubScreen`: the dialog route and the modal bottom sheet.
- **A menu at a point** (`Placement::Pointer`, `Placement::PullDown`) is kept inside the
  sub-screen whose centre is nearest the point, as the reference's popup menu and menu anchor
  do.
- **`TwoPane`** splits on a feature that splits the whole window, whatever its size class.
  - With a hinge from top to bottom, the list goes on the start side and the detail on the
    other, with nothing drawn under the hinge.
  - With a fold half opened across the window, the list goes above and the detail below.
  - The panes take the window's proportions, so a `TwoPane` that is not the full width of
    the window still splits close to the feature.
- **`DisplayFeatureSubScreen`** puts any content in one sub-screen, as the reference's does:
  - it pads its child to the sub-screen's edges;
  - it tells the child only of the features inside;
  - `anchor_point` picks the sub-screen.

## Where the features come from

**Android.** A new bundled class, `dev.frus.input.FrusDisplayFeatures`, listens to the
window manager's extensions (`androidx.window.extensions`). That system library is what the
window manager's Jetpack library is built on, so frus needs no Jetpack dependency. It is
reached by reflection:

1. `WindowExtensionsProvider.getWindowExtensions()`;
2. then `getWindowLayoutComponent()`;
3. then `addWindowLayoutInfoListener(Activity, Consumer)`.

Each `FoldingFeature` gives its bounds, its type and its state. The class also reads the
display's cut-outs (`DisplayCutout.getBoundingRects()`) after every layout of the decor view.
Every report goes to the native side as one packed array.

The shell keeps the last report, turns it into logical pixels for each frame, and builds the
interface again when it changes. A simulated device on a desktop reports none.

The extensions are an **optional library**: an application's manifest must declare
`<uses-library android:name="androidx.window.extensions" android:required="false"/>` for the
class loader to find them. `frus build` and `frus run` add it next to frus's own activity. A
manifest that names an activity of its own, or a package made by hand with `cargo apk`, gets
cut-outs only unless it declares the library itself. A device without the extensions (most
phones that do not fold) reports its cut-outs only, and runs as before.

**Other platforms** report none. Desktops and the web have no hinge. iOS has no foldable, and
its cut-outs are already in the safe area padding.

## Checked on a foldable emulator

An Android 14 emulator with the Pixel Fold profile (`frus_fold`, made from the Android 14 image
already installed), running the widget gallery's new **Layout → Display features** page:

- The extensions answered, and the first report was the fold, flat:
  `Fold, bounds (1104, 0, 0 × 1840) px, PostureFlat`. The page showed it as
  `Fold at (421, 0), 0 × 701, flat`, which is 1104 px at the device's 2.625 scale.
- `adb emu posture 2` (half opened) reached the application at once as `PostureHalfOpened`,
  and the page said the fold now splits the screen:
  - `TwoPane` went side by side, the split at 1104 px, on the fold;
  - the dialog opened in the left half, clear of the fold.
- `adb emu posture 3` (flat) brought the dialog back to the middle of the whole screen and
  `TwoPane` to a single pane.

## Tests

- `displayfeature`: obstruction, the vertical and horizontal splits, the anchors in both
  reading directions, a cut-out that splits nothing, the four-entry cap,
  `remove_display_features`, and the sub-screen widget's padding.
- `twopane`: a hinge splits even a compact pane, a half-opened fold stacks the panes, and a
  flat fold changes nothing.
- `display_features` (shell): decoding a report into logical pixels, and change detection.
- `android_activity` (CLI): the manifest declares the extensions once.

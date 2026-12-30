# Known limitations

Every limitation of frus that we know about, in one place: what you will run into, on which
platforms, whether there is a way around it, and where the evidence lives. It is meant to be
read **before** you choose frus for a project, not discovered halfway through one.

What is listed here is true on the current `master`. Each entry links to the issue, the
milestone note or the code that shows it, so you can check it for yourself. The limits shared
by every toolkit that draws its own pixels are tracked as a group in
[#224](https://github.com/frus-rs/frus/issues/224); the ones that still hold are listed below
with the rest.

## How an entry works

- **Id.** `L-001`, `L-002`, … An id is stable: it is never renumbered and never reused, so it
  is safe to cite in an issue, a commit or your own documentation. A new entry takes the
  number after the highest one in this file, wherever its area puts it.
- **An entry is never deleted.** When a limitation is lifted, its status becomes
  `fixed in X.Y.Z` (the first release that has the fix) and the entry stays, so an old link
  still says what happened.
- **Area** is the part of frus it belongs to; the entries are grouped by it.
- **Platforms** says where you meet it. "All" means every platform frus runs on.
- **Status** is one of `open` (nothing done yet), `partial` (part of it is answered, the rest
  is described) or `fixed in X.Y.Z`.
- **Workaround** says what you can do today, or "None".
- **Evidence** is the issue, the milestone note (`docs/milestone-NNN.md`), the guide page or
  the code that shows the limit.

A test, `cargo test -p frus --test limitations`, checks that every id is well-formed and
unique, that none is missing, that every entry has its fields, and that every file it cites
exists.

## Reporting a limitation

Found a limit that is not here? [Open an issue](https://github.com/frus-rs/frus/issues/new)
that says what you tried, what happened, on which platform, and what you expected. If you
know the evidence already, a pull request that adds the entry with the next free id is just
as welcome. A real use case is the best argument for moving an entry up.

## Contents

- [Platform: iOS](#platform-ios)
- [Platform: Android](#platform-android)
- [Platform: web](#platform-web)
- [Platform: desktop (Windows, macOS, Linux)](#platform-desktop-windows-macos-linux)
- [Platform services](#platform-services)
- [Native views and web views](#native-views-and-web-views)
- [Rendering](#rendering)
- [Text](#text)
- [Input](#input)
- [Accessibility](#accessibility)
- [Widgets and application structure](#widgets-and-application-structure)
- [Tooling and hot reload](#tooling-and-hot-reload)
- [Packaging and size](#packaging-and-size)

---

## Platform: iOS

### L-001 An iOS application compiles but cannot run

- **Area:** platform: ios
- **Platforms:** iOS
- **Status:** open
- **What you hit:** CI builds frus for `aarch64-apple-ios` and the simulator, but there is no
  UIKit host behind it: no lifecycle, no safe-area insets, no soft keyboard or text input, no
  accessibility bridge, no state restoration and no `.ipa` packaging. `frus run` and
  `frus build` do not target iOS. The services that already have an iOS branch (haptics,
  sharing, purchases, video, the camera, web views) answer `Unsupported`, and connectivity
  answers `Unknown`.
- **Workaround:** None. Ship on Android, the desktops and the web.
- **Evidence:** [#19](https://github.com/frus-rs/frus/issues/19),
  [docs/milestone-276.md](docs/milestone-276.md),
  [docs/milestone-775.md](docs/milestone-775.md),
  [docs/milestone-777.md](docs/milestone-777.md),
  [docs/platform-integration.md](docs/platform-integration.md)

## Platform: Android

### L-002 Saved state survives the process being killed only from Android 10

- **Area:** platform: android
- **Platforms:** Android 9 and older
- **Status:** partial
- **What you hit:** From Android 10, what an application marks restorable (the route, scroll
  offsets, fields, `use_restorable_state`) comes back after the system ends a background
  process. Before Android 10 nothing is kept, because the moment the save needs does not exist
  there; the reader comes back to the first screen. A popped page's `extra` object is never
  restored, and list rows are restored by index, not by key.
- **Workaround:** On Android 9 and older, keep what matters yourself with `frus::prefs()` or a
  database, and read it back at start.
- **Evidence:** [#57](https://github.com/frus-rs/frus/issues/57),
  [docs/milestone-753.md](docs/milestone-753.md),
  [docs/milestone-756.md](docs/milestone-756.md),
  [crates/frus-shell/src/restoration.rs](crates/frus-shell/src/restoration.rs)

### L-003 A configuration change the manifest does not declare closes the application

- **Area:** platform: android
- **Platforms:** Android (12 and later for the remaining case)
- **Status:** partial
- **What you hit:** A frus application runs one event loop per process, so it cannot survive
  Android destroying its activity and creating another in the same process. The manifest that
  `frus build` and `frus run` write declares every configuration change that can be declared,
  and links, shares and sign-ins come back to the running activity. What is left: the
  wallpaper palette's asset-paths change (Android 12 and later) still recreates the activity,
  and the application closes. An application created before milestone 755 must add the
  `config_changes` line itself, and an intent that opens the application must keep
  `FLAG_ACTIVITY_SINGLE_TOP | FLAG_ACTIVITY_NEW_TASK`.
- **Workaround:** Build with `frus build` / `frus run`, which write the full list; open the
  application with the flags above.
- **Evidence:** [docs/milestone-755.md](docs/milestone-755.md),
  [docs/milestone-763.md](docs/milestone-763.md),
  [docs/milestone-801.md](docs/milestone-801.md)

### L-004 A sign-in in progress is lost if Android ends the process

- **Area:** platform: android
- **Platforms:** Android
- **Status:** open
- **What you hit:** `frus::auth_session` does not write down the PKCE verifier, on purpose. If
  the system ends the application while the browser is in front, the redirect starts it afresh
  at the redirect's location and the code cannot be exchanged. A package made by hand with
  `cargo apk` (rather than `frus build`) runs in the system's native activity, where a
  custom-scheme redirect answers `AuthError::Unsupported`.
- **Workaround:** Treat the redirect location as "sign in again" (a router fallback page does);
  with a hand-made package, use a loopback redirect.
- **Evidence:** [docs/milestone-795.md](docs/milestone-795.md),
  [docs/milestone-801.md](docs/milestone-801.md),
  [docs/guide/data.md](docs/guide/data.md)

### L-005 The system's predictive back gesture is not received

- **Area:** platform: android
- **Platforms:** Android
- **Status:** open
- **What you hit:** The Back key and the back gesture pop a page, but the page does not follow
  the finger during Android's predictive back gesture: frus does not receive that gesture yet.
  The system Back is played as a swipe let go at once.
- **Workaround:** None.
- **Evidence:** [docs/milestone-620.md](docs/milestone-620.md),
  [docs/milestone-621.md](docs/milestone-621.md)

### L-006 In landscape with the keyboard up, the page has very little room

- **Area:** platform: android
- **Platforms:** Android, web on phones
- **Status:** open
- **What you hit:** With a phone in landscape and the soft keyboard up, the page keeps only what
  the keyboard leaves (about 80 px on the test phone, 38 CSS px in Chrome). The app bar is not
  collapsed for the keyboard, so the focused field may not be visible, and the floating action
  button can cover the end of the app bar.
- **Workaround:** Lock the orientation to portrait on screens that type, or give such screens a
  layout without an app bar in landscape.
- **Evidence:** [docs/milestone-752.md](docs/milestone-752.md),
  [docs/milestone-765.md](docs/milestone-765.md)

## Platform: web

### L-007 The page has no text for the browser: find in page, indexing and printing fail

- **Area:** platform: web
- **Platforms:** Web
- **Status:** partial
- **What you hit:** Text is painted into a canvas. Up to 0.5.0 the browser had none of it. Since
  milestone 830 a transparent text layer lies over the canvas: Ctrl+F finds words on screen and
  scrolled out of view, Ctrl+P prints the page's text, and `frus build web` writes the first
  screen's text into `index.html` for search engines and link previews. What is left: only the
  first screen is written there, not every route, and a crawler sees the others only if it runs
  the page; a site built by hand (without `frus build web`) gets no text in its HTML; a find's
  highlight is approximate, as the browser measures the words in its own font; a find opened from
  the browser's menu rather than with Ctrl+F misses the rows of a virtualised list that are not
  built; a rich text is one paragraph.
- **Workaround:** Deploy the site `frus build web` makes; give long lists `ListView::item_text`;
  keep pages whose every route must be indexed as ordinary HTML beside the application.
- **Evidence:** [#212](https://github.com/frus-rs/frus/issues/212),
  [docs/milestone-564.md](docs/milestone-564.md),
  [docs/milestone-830.md](docs/milestone-830.md)

### L-008 A WebGPU device that fails at the surface cannot fall back to WebGL 2

- **Area:** platform: web
- **Platforms:** Web
- **Status:** partial
- **What you hit:** frus picks WebGPU where the browser offers it and WebGL 2 otherwise. Since
  milestone 847 a WebGPU device is first tried on a canvas of its own that the page never shows
  (a `webgpu` context, configured as the renderer configures it, one frame drawn), and the page
  draws with WebGL 2 when that fails; a page canvas that refuses its `webgpu` context also falls
  back. What is left: a canvas that passes the trial and then fails at configuration on the
  page's own canvas keeps its WebGPU context and cannot fall back (no browser has been seen to do
  it), and a renderer made again after a lost device stays on the interface the canvas already
  holds. WebGL 2 also draws without the GPU's clock and without a pipeline cache.
- **Workaround:** None in the application.
- **Evidence:** [docs/milestone-745.md](docs/milestone-745.md),
  [docs/milestone-847.md](docs/milestone-847.md)

### L-009 SQLite and the secure store answer `Unsupported` on the web

- **Area:** platform: web
- **Platforms:** Web
- **Status:** open
- **What you hit:** `frus::database` answers `DatabaseError::Unsupported` (SQLite in a page
  needs a separate build and storage of its own), and `frus::secure_store()` answers
  `SecureStoreError::Unsupported`, since any script of the page could read what the page keeps.
- **Workaround:** Keep data and secrets on a server; `frus::prefs()` keeps small settings in
  the browser.
- **Evidence:** [docs/guide/data.md](docs/guide/data.md),
  [docs/guide/platform.md](docs/guide/platform.md),
  [docs/milestone-795.md](docs/milestone-795.md)

### L-055 Chromium's phone emulation draws the page at the wrong scale

- **Area:** platform: web
- **Platforms:** Web
- **Status:** open
- **What you hit:** In Chromium's device emulation with a pixel ratio other than the screen's
  (a Pixel 7 at 2.625 in headless Edge, through the DevTools protocol's device metrics), the
  browser reports the canvas's device-pixel size at its CSS size. The windowing layer sizes the
  canvas's image from that report and the application draws at the emulated ratio, so
  everything is about 2.6 times too large, cut off at the right and bottom, and touches land in
  the wrong place. Real phones, desktop browsers and WebKit's emulation report the right size.
- **Workaround:** Emulate the phone at a pixel ratio of 1 (its size and user agent are enough
  to try the layout and the platform's conventions), or try it in WebKit's emulation or on a
  real phone.
- **Evidence:** [docs/milestone-847.md](docs/milestone-847.md),
  [scripts/web-browsers-check.mjs](scripts/web-browsers-check.mjs)

## Platform: desktop (Windows, macOS, Linux)

### L-010 A second window opens on the desktops only

- **Area:** platform: desktop
- **Platforms:** Android, iOS, web; macOS not checked
- **Status:** partial
- **What you hit:** Up to 0.5.0 an application had exactly one window. Since milestone 827 it
  lists the windows it wants open (`Application::windows`, `FrusApp::windows`), and since
  milestone 1021 a window may be a dialog, a popup or a tooltip owned by another. Two windows at
  once were checked on Windows and Linux. What is left: macOS was not checked, on Android and the
  web a listed window is not opened (the log says so once), and DevTools answers for the main
  window only.
- **Workaround:** On Android and the web, draw secondary panels as overlays, dialogs or side
  sheets inside the window.
- **Evidence:** [#218](https://github.com/frus-rs/frus/issues/218),
  [docs/milestone-783.md](docs/milestone-783.md),
  [crates/frus-shell/src/app.rs](crates/frus-shell/src/app.rs),
  [docs/milestone-827.md](docs/milestone-827.md),
  [docs/milestone-944.md](docs/milestone-944.md),
  [docs/milestone-982.md](docs/milestone-982.md),
  [docs/milestone-1021.md](docs/milestone-1021.md)

### L-011 No native macOS menu bar or Dock conventions

- **Area:** platform: macos
- **Platforms:** macOS
- **Status:** partial
- **What you hit:** Cmd is read as the shortcut key on a Mac, but the application's menus are not
  in the system menu bar (there is no `NSMenu`), and there is no standard Edit menu, services
  menu, About panel or Dock menu.
- **Workaround:** Use the in-window `MenuBar` widget.
- **Evidence:** [#60](https://github.com/frus-rs/frus/issues/60),
  [docs/milestone-736.md](docs/milestone-736.md)

### L-012 Video and the camera have no macOS backend, native views no macOS or Linux one

- **Area:** platform: desktop
- **Platforms:** macOS, Linux (and iOS, see L-001)
- **Status:** partial
- **What you hit:** On macOS `VideoPlayerController` answers `VideoError::Unsupported` and the
  camera answers `CameraError::Unsupported`. On macOS and Linux `PlatformView` / `WebViewWidget`
  show their stand-in (a labelled box in a debug build, nothing in a release build). Linux has the
  camera since milestone 950 (webcams, through the kernel) and video since milestone 1025 (through
  GStreamer, which the desktop must have installed).
- **Workaround:** None on those platforms; check the error and offer something else.
- **Evidence:** [docs/guide/video.md](docs/guide/video.md),
  [docs/guide/camera.md](docs/guide/camera.md),
  [docs/guide/native-views.md](docs/guide/native-views.md),
  [docs/milestone-797.md](docs/milestone-797.md),
  [docs/milestone-798.md](docs/milestone-798.md),
  [docs/milestone-802.md](docs/milestone-802.md),
  [docs/milestone-950.md](docs/milestone-950.md),
  [docs/milestone-1025.md](docs/milestone-1025.md)

### L-013 Wayland: no global shortcuts and no window position

- **Area:** platform: linux
- **Platforms:** Linux under Wayland
- **Status:** open
- **What you hit:** Global shortcuts work on Windows, macOS and X11 only: Wayland lets no
  application grab a combination. The window comes back at its size and maximized state but
  not at its position, which Wayland does not give. Files dropped on a window with several drop
  targets reach the target under the last known pointer position, on macOS too, because the
  windowing layer reports no position during a drag.
- **Workaround:** Run under X11 (XWayland) where global shortcuts matter.
- **Evidence:** [docs/milestone-709.md](docs/milestone-709.md),
  [docs/milestone-783.md](docs/milestone-783.md),
  [docs/milestone-695.md](docs/milestone-695.md),
  [crates/frus-shell/src/shortcuts.rs](crates/frus-shell/src/shortcuts.rs)

### L-014 A Windows notification clicked later, from the notification centre, is not delivered

- **Area:** platform: windows
- **Platforms:** Windows
- **Status:** open
- **What you hit:** A click on a toast while it is on screen comes back to `show_async`. Once
  the toast has gone to the notification centre, a click there does nothing for the
  application: frus registers no activator to start the program again.
- **Workaround:** None.
- **Evidence:** [docs/milestone-701.md](docs/milestone-701.md),
  [crates/frus-shell/src/notification.rs](crates/frus-shell/src/notification.rs)

### L-015 macOS builds are compiled by CI but have rarely run on a Mac

- **Area:** platform: macos
- **Platforms:** macOS
- **Status:** open
- **What you hit:** The macOS paths of the permission questions, notifications, the tray, the
  taskbar and the disk image are type-checked and built in CI, but most were never run on a
  Mac: the system's permission question has never been seen, and notifications do not report
  the person's answer there. The bundle carries no `.icns` icon, and the disk image is not
  signed or notarized, so Gatekeeper warns.
- **Workaround:** Test on a Mac before shipping; sign and notarize the disk image yourself.
- **Evidence:** [docs/milestone-733.md](docs/milestone-733.md),
  [docs/milestone-744.md](docs/milestone-744.md),
  [docs/milestone-790.md](docs/milestone-790.md),
  [docs/guide/build-variants.md](docs/guide/build-variants.md)

## Platform services

### L-016 In-app purchases work only through Google Play

- **Area:** platform: services
- **Platforms:** iOS, macOS, Windows, Linux, web
- **Status:** open
- **What you hit:** `Purchases` talks to Google Play Billing on Android. Everywhere else every
  call answers `PurchaseError::Unsupported`: StoreKit and the Microsoft Store are not wired.
- **Workaround:** `Purchases::fake(FakeStore)` for tests and development on every platform.
- **Evidence:** [docs/guide/purchases.md](docs/guide/purchases.md),
  [docs/milestone-807.md](docs/milestone-807.md)

### L-017 No system file picker on iOS

- **Area:** platform: services
- **Platforms:** iOS (up to 0.6.0: Android and the web too)
- **Status:** partial
- **What you hit:** Since milestone 907 `FilePicker` (feature `file-picker`) shows the system's
  picker on Android, the web and the desktops, and answers files to read rather than paths. On iOS
  it answers `PickError::Unsupported`. `FileDialog`, whose answer is a path, stays for the
  desktops only.
- **Workaround:** Use `FilePicker` where the application runs on more than the desktops.
- **Evidence:** [docs/milestone-698.md](docs/milestone-698.md),
  [crates/frus-shell/src/file_dialog.rs](crates/frus-shell/src/file_dialog.rs),
  [docs/milestone-907.md](docs/milestone-907.md),
  [docs/milestone-953.md](docs/milestone-953.md),
  [crates/frus-shell/src/file_picker.rs](crates/frus-shell/src/file_picker.rs)

### L-018 The camera's flash, zoom and focus point work only on Android

- **Area:** platform: services
- **Platforms:** Windows, Linux, web
- **Status:** open
- **What you hit:** Preview, pictures, frames and code scanning work on Android, Windows webcams
  and in the browser, but flash, torch, zoom and the focus point answer `CameraError::Unsupported`
  on webcams and in browsers.
- **Workaround:** None.
- **Evidence:** [docs/guide/camera.md](docs/guide/camera.md),
  [docs/milestone-798.md](docs/milestone-798.md)

### L-056 Push messages on Android and the web only

- **Area:** platform: services
- **Platforms:** iOS, macOS, Windows, Linux
- **Status:** open
- **What you hit:** The `frus-push` plugin receives a server's messages on Android, through
  Firebase Cloud Messaging or UnifiedPush, and in browsers, through Web Push. Elsewhere its calls answer an error: there is no Apple push yet.
- **Workaround:** While the application is open, a WebSocket. Closed, nothing off Android and the web.
- **Evidence:** [docs/guide/push.md](docs/guide/push.md),
  [docs/milestone-1032.md](docs/milestone-1032.md),
  [docs/milestone-1033.md](docs/milestone-1033.md),
  [docs/milestone-1034.md](docs/milestone-1034.md)

### L-057 No audio or video calls

- **Area:** platform: services
- **Platforms:** All
- **Status:** open
- **What you hit:** There is no WebRTC, no echo cancellation and no way to show the system's
  incoming-call screen.
- **Workaround:** On Android, a plugin around a calling library, with its picture in a
  `TextureSurface` or a native view.
- **Evidence:** [docs/guide/plugins.md](docs/guide/plugins.md),
  [docs/guide/textures.md](docs/guide/textures.md)

### L-058 Videos are recorded, not edited

- **Area:** platform: services
- **Platforms:** All
- **Status:** partial
- **What you hit:** The camera records videos with sound on Android, Windows, Linux and the web
  (`CameraController::start_video_recording`), not on macOS and iOS, which have no camera yet.
  `VideoReduction` makes one smaller and `VideoStill` takes a picture out of one, on the same four.
  Nothing trims, joins or filters a video afterwards. A browser takes as long as the video lasts to
  make it smaller, with the page in sight.
- **Workaround:** Pause and resume the recording to leave a stretch out; choose the size and the
  bit rate before filming. To edit, bring the platform's own tools with a plugin.
- **Evidence:** [docs/guide/camera.md](docs/guide/camera.md),
  [crates/frus-shell/src/camera_recorder.rs](crates/frus-shell/src/camera_recorder.rs)


## Native views and web views

### L-019 Native views on Android are copied through the CPU

- **Area:** native views
- **Platforms:** Android
- **Status:** open
- **What you hit:** An embedded Android view draws into an image that frus copies on the CPU and
  uploads each time the view draws something new. It costs nothing at rest and is fine for a
  page, a form or a map, but a full-screen video or a constantly animating view is expensive,
  and a page of web views scrolls slowly on a low-end phone.
- **Workaround:** For video, use `VideoPlayer` or a `TextureSurface`, which are drawn without
  that copy.
- **Evidence:** [docs/guide/native-views.md](docs/guide/native-views.md),
  [docs/milestone-794.md](docs/milestone-794.md),
  [docs/milestone-796.md](docs/milestone-796.md)

### L-020 A native view ignores rotating and scaling transforms for input

- **Area:** native views
- **Platforms:** Android, Windows, web
- **Status:** open
- **What you hit:** On Android a view under a rotating or scaling frus transform is drawn
  transformed, but its touches and its place for the screen reader follow its untransformed
  box. On Windows and the web it keeps its untransformed box altogether.
- **Workaround:** Do not animate native views with rotations or scales; move them instead.
- **Evidence:** [docs/guide/native-views.md](docs/guide/native-views.md),
  [docs/milestone-794.md](docs/milestone-794.md),
  [docs/milestone-802.md](docs/milestone-802.md)

### L-021 On Windows and the web a native view sits above frus and takes the whole gesture

- **Area:** native views
- **Platforms:** Windows, web
- **Status:** open
- **What you hit:** The view is a child window or an element over the canvas. frus content drawn
  over it is hidden unless it is an overlay or a press target; under a dialog the view is a
  still picture (Windows) or hidden (web). A wheel or a drag over a web view scrolls the page,
  never the frus list around it, and Tab does not move between frus's focus and the view.
- **Workaround:** Keep frus content beside native views rather than over them.
- **Evidence:** [docs/guide/native-views.md](docs/guide/native-views.md),
  [docs/milestone-802.md](docs/milestone-802.md)

### L-022 A web view on the web is an iframe

- **Area:** native views
- **Platforms:** Web
- **Status:** open
- **What you hit:** Sites that refuse framing show nothing and report nothing. A page from another
  origin gives no script results, no title, no history beyond what frus loaded and no
  navigation decisions. Settings such as the user agent, zoom, cache and local storage answer
  `WebViewError::Unsupported`.
- **Workaround:** Open such pages with `frus::open_url`, in the browser itself.
- **Evidence:** [docs/guide/webview.md](docs/guide/webview.md),
  [docs/milestone-802.md](docs/milestone-802.md),
  [docs/milestone-804.md](docs/milestone-804.md)

## Rendering

### L-023 No automatic fallback when a present Vulkan driver misbehaves

- **Area:** rendering
- **Platforms:** Android, Linux
- **Status:** partial
- **What you hit:** Where there is no Vulkan driver, or only the Android emulator's, frus draws
  through OpenGL ES by itself. A device whose Vulkan driver exists but draws wrongly or crashes
  is still drawn through Vulkan: there is no list of known-bad drivers. A device lost while the
  application runs is recovered (milestone 686); a driver that draws wrongly without losing the
  device is not detected.
- **Workaround:** Set `WGPU_BACKEND=gl` for such a device.
- **Evidence:** [#217](https://github.com/frus-rs/frus/issues/217),
  [docs/milestone-686.md](docs/milestone-686.md), [docs/milestone-697.md](docs/milestone-697.md),
  [crates/frus-gpu/src/renderer.rs](crates/frus-gpu/src/renderer.rs)

### L-024 Pipelines are compiled at every launch outside Vulkan

- **Area:** rendering
- **Platforms:** Windows, macOS, iOS, web
- **Status:** partial
- **What you hit:** On Vulkan the compiled pipelines are kept on disk between launches. DirectX
  12, Metal and the browser keep none, so their pipelines are compiled at every start (on
  Windows the DXC compiler frus places beside the program makes this short). glyphon's text
  pipelines are not cached anywhere, and a custom shader is compiled at the first frame that
  draws it.
- **Workaround:** Load custom shaders before the screen that shows them.
- **Evidence:** [#217](https://github.com/frus-rs/frus/issues/217),
  [docs/milestone-684.md](docs/milestone-684.md),
  [docs/milestone-686.md](docs/milestone-686.md), [docs/milestone-697.md](docs/milestone-697.md),
  [docs/milestone-792.md](docs/milestone-792.md)

### L-025 No OpenGL ES 2 rendering

- **Area:** rendering
- **Platforms:** Android
- **Status:** open
- **What you hit:** A device or emulator image with OpenGL ES 2 only cannot run a frus
  application. It fails at start and says why and what to change.
- **Workaround:** Use an emulator image with Vulkan or OpenGL ES 3.
- **Evidence:** [docs/milestone-769.md](docs/milestone-769.md)

### L-026 A blurred or nested scaled layer is drawn at its own size

- **Area:** rendering
- **Platforms:** All
- **Status:** partial
- **What you hit:** Since milestone 850 a scaled layer at rest is drawn at the scale it is
  shown at, so its edges and text stay sharp; one whose scale moves below its own size is
  read through a mip chain, about a pixel softer than at rest. What is left: a layer
  with an image filter (a blur) gets neither, and is drawn at its own size; a layer that holds
  another transformed layer, or is clipped to a path, over a backdrop or coloured by a shader,
  is drawn at its own size, shrunk or enlarged (the inner layer is drawn at its own scale); while a scale grows, the texture is drawn up to a quarter ahead of it
  and shown that much smaller, and it is drawn at the exact scale only on a frame drawn after
  the scale has come to rest. A transformed layer holds only what of its content is laid out
  on the screen, flat: content laid out past the screen's edge and shrunk into view by the
  transform is not drawn. There is no bicubic filter: `FilterQuality::High` enlarges an image
  as `Low` does.
- **Workaround:** Put the blur outside the scaled layer; for text that grows and must be
  exact at every frame, animate its font size.
- **Evidence:** [docs/milestone-732.md](docs/milestone-732.md),
  [docs/milestone-743.md](docs/milestone-743.md),
  [docs/milestone-850.md](docs/milestone-850.md)

### L-027 Custom shaders and GPU passes have a fixed shape

- **Area:** rendering
- **Platforms:** All
- **Status:** open
- **What you hit:** Shader uniforms are `f32`, `i32`, `u32` and `vec2`/`vec3`/`vec4<f32>`
  only (matrices and arrays are refused), with at most four images, sampled linearly with
  clamped edges. A `GpuPass` (which has a depth buffer and multisampling since milestone 844,
  and can say it did not change with `.version`) draws in its own encoder before the frame,
  never inside frus's own pass, and its picture cannot be a storage texture.
- **Workaround:** Pack matrices into vectors; draw into your own textures and show them with a
  `Texture`.
- **Evidence:** [docs/guide/shaders.md](docs/guide/shaders.md),
  [docs/milestone-792.md](docs/milestone-792.md),
  [docs/milestone-844.md](docs/milestone-844.md)

### L-028 External frames are shown without a copy only on Android with Vulkan

- **Area:** rendering
- **Platforms:** Android with OpenGL ES, Windows, macOS, Linux, web
- **Status:** partial
- **What you hit:** A `TextureSurface` on a Vulkan phone shows a decoder's or the camera's frames
  where they were written. Everywhere else frames are copied through the CPU and uploaded: video
  on Windows and the web, and every pushed frame. There is no way for a producer to hand over a
  GPU texture it rendered.
- **Workaround:** None; size the frames to what is shown.
- **Evidence:** [docs/guide/textures.md](docs/guide/textures.md),
  [docs/milestone-793.md](docs/milestone-793.md),
  [docs/milestone-800.md](docs/milestone-800.md)

### L-029 Layer-heavy pages and page transitions are slow on low-end GPUs

- **Area:** rendering
- **Platforms:** Android (low-end GPUs)
- **Status:** open
- **What you hit:** A page transition renders two screen-sized layers per frame, about 112 ms a
  frame on the Mali-G51 test phone. A playing shader inside a clipped layer or a mask re-renders
  the whole layer each frame; the shader gallery holds about 32 fps there.
- **Workaround:** Avoid playing shaders under clips and masks on low-end phones.
- **Evidence:** [docs/milestone-792.md](docs/milestone-792.md),
  [docs/milestone-796.md](docs/milestone-796.md)

### L-030 Graphics memory stays high after leaving a page

- **Area:** rendering
- **Platforms:** Android
- **Status:** open
- **What you hit:** Going to a page and back leaves graphics memory allocated: 14 to 63 MB after
  the camera page on the test phone. The allocator already takes small blocks on a phone
  (milestone 796, before which it was about 130 MB); what still holds the rest was not found.
- **Workaround:** None.
- **Evidence:** [docs/milestone-793.md](docs/milestone-793.md),
  [docs/milestone-806.md](docs/milestone-806.md)

## Text

### L-031 A span of rich text cannot name its own font family

- **Area:** text
- **Platforms:** All
- **Status:** fixed in 0.7.0
- **What you hit:** Up to 0.6.0, a `TextRun` carried a size, weight, colour, decoration, letter
  spacing and shaping (features, axes, language), but no family. A rich text was drawn in the
  default family (or the Arabic face for Arabic), and an OpenType feature on a span worked only
  if that family had it. Since milestone 852 a `TextSpan` names its family
  (`TextSpan::family`) and a list of families for the characters it lacks
  (`TextSpan::family_fallback`, also on `TextStyle` and `Text`), measured and drawn in them on
  every target. A family that is not loaded is skipped, never drawn as nothing.
- **Workaround:** None needed.
- **Evidence:** [docs/milestone-784.md](docs/milestone-784.md),
  [docs/milestone-852.md](docs/milestone-852.md),
  [crates/frus-core/src/text_style.rs](crates/frus-core/src/text_style.rs)

### L-032 The web has no platform fonts

- **Area:** text
- **Platforms:** Web
- **Status:** open
- **What you hit:** On the desktops and Android, a script the bundled faces lack is drawn with
  the system's fonts. A page cannot reach them, so on the web such a script is drawn as boxes.
- **Workaround:** Register a face that covers the script in `frus::main!({ .. })`.
- **Evidence:** [docs/milestone-784.md](docs/milestone-784.md)

### L-033 A missing character is drawn as a box

- **Area:** text
- **Platforms:** All
- **Status:** partial
- **What you hit:** When no face has a glyph for a character, the face's `.notdef` box is drawn.
  Since milestone 823 the log names the character, once, and says what to do; on the screen
  nothing says which it is.
- **Workaround:** Read the log; declare the languages the application shows, or keep
  `--notdef-outline` when subsetting by hand.
- **Evidence:** [#20](https://github.com/frus-rs/frus/issues/20),
  [docs/milestone-567.md](docs/milestone-567.md),
  [docs/getting-started.md](docs/getting-started.md),
  [docs/milestone-823.md](docs/milestone-823.md)

### L-034 The desktops read every system font at start-up

- **Area:** text
- **Platforms:** Windows, macOS, Linux
- **Status:** open
- **What you hit:** Android loads the platform's fonts lazily; the desktops scan every installed
  font when the application starts, which is part of the time before the first frame. macOS and
  Linux use static per-script fallback lists rather than the platform's own fallback service.
- **Workaround:** None.
- **Evidence:** [docs/milestone-683.md](docs/milestone-683.md),
  [docs/milestone-784.md](docs/milestone-784.md)

### L-035 Editing at a boundary between two directions follows logical order

- **Area:** text
- **Platforms:** All
- **Status:** partial
- **What you hit:** Mixed left-to-right and right-to-left lines are highlighted and caret-placed
  correctly, but a letter of the other direction typed at a boundary is inserted at the logical
  offset (it can appear at the far side of the run), Ctrl and an arrow move by word in logical
  order, the IME paths set the caret downstream, and a single-line field can scroll an upstream
  caret out of view.
- **Workaround:** None.
- **Evidence:** [#56](https://github.com/frus-rs/frus/issues/56),
  [docs/milestone-747.md](docs/milestone-747.md),
  [docs/milestone-764.md](docs/milestone-764.md)

### L-036 A text field's spell checking and process-text items are Android's only

- **Area:** text
- **Platforms:** Windows, macOS, Linux, iOS, web
- **Status:** partial
- **What you hit:** Since milestone 829 `TextField::spell_check(true)` underlines misspelled words
  on Android and offers replacements, and the selection bar lists the entries other applications
  add (Translate, Search). What is left: nothing of it on the desktops, iOS and the web; from
  Android 11 the other applications' entries show only if the application's manifest declares the
  query for them; a selection outside a text field does not offer them.
- **Workaround:** None.
- **Evidence:** [#214](https://github.com/frus-rs/frus/issues/214),
  [docs/milestone-829.md](docs/milestone-829.md)

## Input

### L-037 A shortcut has no "Cmd on a Mac, Ctrl elsewhere" key

- **Area:** input
- **Platforms:** All (matters on macOS)
- **Status:** fixed in 0.7.0
- **What you hit:** Up to 0.6.0, the framework's own editing keys followed the platform, but a
  `KeyStroke` named Ctrl or the logo key explicitly, so an application shortcut meant for Cmd
  on a Mac and Ctrl elsewhere had to be bound twice. Since milestone 852,
  `KeyStroke::primary()` is Cmd on an Apple keyboard (a browser on a Mac included) and Ctrl
  elsewhere, and the framework's editing keys are a table of such strokes
  (`default_editing_shortcuts`) that an application's `Shortcuts` can rebind or switch off.
- **Workaround:** None needed.
- **Evidence:** [docs/milestone-736.md](docs/milestone-736.md),
  [docs/milestone-852.md](docs/milestone-852.md),
  [crates/frus-widgets/src/shortcuts.rs](crates/frus-widgets/src/shortcuts.rs)

### L-038 No key deletes a word in a frus text field

- **Area:** input
- **Platforms:** Windows, macOS, Linux, Android with a keyboard
- **Status:** fixed in 0.7.0
- **What you hit:** Up to 0.6.0, Ctrl+Backspace (Option+Backspace on a Mac) deleted one
  character, as Backspace does: the field's editing had no word deletion. On the web the
  browser's own input element did it. Since milestone 849, Ctrl+Backspace and Ctrl+Delete
  delete a word (Option on an Apple keyboard, Ctrl on an Android hardware keyboard), and
  Cmd+Backspace and Cmd+Delete delete to the ends of the line on an Apple keyboard (Alt
  elsewhere); one undo brings the deleted text back.
- **Workaround:** None needed.
- **Evidence:** [docs/milestone-736.md](docs/milestone-736.md),
  [docs/milestone-849.md](docs/milestone-849.md),
  [crates/frus-widgets/src/interaction.rs](crates/frus-widgets/src/interaction.rs)

## Accessibility

### L-039 TalkBack has no explore by touch and draws no focus outline

- **Area:** a11y
- **Platforms:** Android
- **Status:** open
- **What you hit:** TalkBack reads a frus window node by node: swiping moves through it, a double
  tap presses, fields, sliders and scrolling areas answer. Dragging a finger over the screen to
  hear what is under it does nothing, and the outline TalkBack draws around the node it is on
  does not appear, because the activity's view tree is never drawn.
- **Workaround:** Navigate by swiping.
- **Evidence:** [docs/milestone-782.md](docs/milestone-782.md),
  [docs/platform-integration.md](docs/platform-integration.md)

### L-040 The semantics tree is flat

- **Area:** a11y
- **Platforms:** All
- **Status:** partial
- **What you hit:** Since milestone 848 the tree has a shape on every platform: lists hold
  numbered items, cards are groups, dialogs hold their content, app bars, tab bars, navigation
  and scroll views are containers, headings and tree rows carry their level. What is left: a
  bottom navigation bar, sheets, expansion panels, a data table (rows and cells) and a grid
  (columns) still say nothing of their shape; Android reads a place only for a list's items, not
  for tabs; and the Android side was not run on a device.
- **Workaround:** Give a container its role with `Semantics::new(SemanticsProperties::new(Role::List), ..)`
  and its items `Role::ListItem`; the list numbers them.
- **Evidence:** [docs/milestone-848.md](docs/milestone-848.md),
  [docs/milestone-700.md](docs/milestone-700.md),
  [docs/milestone-811.md](docs/milestone-811.md),
  [crates/frus-widgets/src/ui/semtree.rs](crates/frus-widgets/src/ui/semtree.rs)

### L-041 Web accessibility has been heard through one screen reader only

- **Area:** a11y
- **Platforms:** Web
- **Status:** partial
- **What you hit:** The semantics tree reaches the browser as a layer of elements placed over the
  canvas, checked against Chromium's computed accessibility tree: roles, names, states, values,
  boxes, focus, actions and the live region. Since milestone 848 the elements nest (a list's items
  in the list, a dialog's content in the dialog: [L-040](#l-040-the-semantics-tree-is-flat)), and
  in milestone 970 the demo's task list was operated by ear with Narrator in Edge. What is left:
  no other screen reader was heard, Firefox was driven at the DOM level only, Safari was not
  driven, and no phone was used. A custom action (a row's Archive) has no web equivalent and is
  not offered.
- **Workaround:** None.
- **Evidence:** [#18](https://github.com/frus-rs/frus/issues/18),
  [docs/milestone-564.md](docs/milestone-564.md),
  [docs/milestone-845.md](docs/milestone-845.md),
  [docs/milestone-848.md](docs/milestone-848.md),
  [docs/milestone-711.md](docs/milestone-711.md),
  [docs/milestone-970.md](docs/milestone-970.md)

## Widgets and application structure

### L-042 Every rebuild walks the whole widget tree

- **Area:** widgets
- **Platforms:** All
- **Status:** partial
- **What you hit:** A component's own state builds that component alone (milestone 822), and
  the layout that follows lays out the path from the change to its layout root, the other
  boxes answering from what they measured a frame earlier (milestone 853), and every component
  that was not built again gives back what it painted and registered the frame before, moved
  by whole pixels if its place moved (milestone 856): one row changing among a thousand went
  from over a second to tens of milliseconds on a loaded laptop. Since milestone 857 the
  checks that nothing changed are proportional to what changed too: a component that was not
  built gives its layout fingerprint as it was, and its nodes' interaction state is known from
  the log of the widgets whose state changed, not asked of each node. What still visits every
  widget of the screen on such a frame, cheaply: the walk that builds components (to find the
  ones marked), the building of the layout tree of a root laid out again, and the paint walk
  down to each kept component, which gives back (copies) what it painted. A subtree whose
  layout reads the runtime (a size or padding in flight, a sheet, a dismissal) is
  fingerprinted every frame. A component is not kept when
  its subtree holds a scroll area, a list, a stack, a custom layout (a `Scaffold`), an
  overlay or a continuous animation, nor at its own level when its built child is a semantics
  description, a barrier, an opacity, a clip, a transform or a filter; a move by a fraction
  of a pixel, or across the clip's edge, is painted again. A widget whose paint reads shared
  state without saying so (`Widget::paint_source`) is shown as it was last painted. A
  measured leaf that says nothing of what it depends on (`Widget::measure_key`), and a
  `LayoutBuilder`'s child, are measured every time, with every box above them.
- **Workaround:** Keep lists virtualised (`ListView::builder`) and animations inside
  components; put what changes in components of its own; give a widget that measures itself
  a `measure_key`, and one that paints from shared state a `paint_source`.
- **Evidence:** [#53](https://github.com/frus-rs/frus/issues/53),
  [docs/milestone-822.md](docs/milestone-822.md), [docs/milestone-853.md](docs/milestone-853.md),
  [docs/milestone-856.md](docs/milestone-856.md), [docs/milestone-857.md](docs/milestone-857.md)

### L-043 Shared state can only be global

- **Area:** widgets
- **Platforms:** All
- **Status:** fixed in 0.7.0
- **What you hit:** Up to 0.6.0, `provide` / `service` kept one value per type for the whole
  application, and a change rebuilt the whole tree. Since milestone 825 a `Scoped` puts a value
  in scope for a subtree, the nearest one wins, and a `Model` builds again only the components
  that read it. Milestone 825 left overlays unchecked: a component inside a dialog, a sheet, a
  menu or any other overlay found the application's value instead of the page's, or panicked
  with none. Since milestone 854 an overlay sees what is in scope where it is declared, checked
  for every overlay kind through the shell's frame; a page pushed on the router sees what is
  above the router, not the page that pushed it. Since milestone 859 the bar over a text
  selection is checked too, and what preparing an open overlay costs a frame is measured.
- **Workaround:** None needed. To take a value where it is not in scope (a page pushed on the
  router, a snack bar), wrap what is shown in `Scoped::new(model.clone(), ..)`, or put it around
  the router with `FrusApp::builder`.
- **Evidence:** [#222](https://github.com/frus-rs/frus/issues/222),
  [docs/milestone-825.md](docs/milestone-825.md),
  [docs/milestone-854.md](docs/milestone-854.md),
  [docs/milestone-859.md](docs/milestone-859.md),
  [docs/guide/managing-state.md](docs/guide/managing-state.md)

### L-044 Routes and translation keys are strings checked at run time

- **Area:** widgets
- **Platforms:** All
- **Status:** fixed in 0.6.0
- **What you hit:** Up to 0.5.0, `GoRouter` matched string patterns only, so a misspelled location
  compiled and failed when it was opened, and Fluent messages were looked up by string key. Since
  milestone 826 `#[derive(Routes)]` makes an enum the application's routes, their parameters
  typed, and `messages!` writes one function per message, so a missing translation or a wrong
  argument is a compile error. Strings keep working, and are still checked at run time.
- **Workaround:** None needed: use `#[derive(Routes)]` and `messages!`.
- **Evidence:** [#223](https://github.com/frus-rs/frus/issues/223),
  [docs/milestone-826.md](docs/milestone-826.md)

### L-045 A router shell inside another shell's branch panics

- **Area:** widgets
- **Platforms:** All
- **Status:** partial
- **What you hit:** Up to 0.6.0, a shell inside a branch of another shell was refused by an
  assertion when the router was made, so the application panicked at start. Since milestone
  851 a branch may hold a shell of its own: each level keeps its branches' stacks, the inner
  frame is drawn in the outer one's body, a push inside the inner branch moves only that
  branch, and Back works from the inside out. What is left: branches not on show restart from
  their first page after process restoration, at every level.
- **Workaround:** None needed for nesting. For restoration, keep what a branch must not lose
  in the application's own restorable state.
- **Evidence:** [docs/milestone-781.md](docs/milestone-781.md),
  [docs/milestone-851.md](docs/milestone-851.md),
  [crates/frus-widgets/src/router.rs](crates/frus-widgets/src/router.rs)

### L-046 Some widgets have no Apple-style look

- **Area:** widgets
- **Platforms:** iOS, macOS
- **Status:** partial
- **What you hit:** There are Apple-style colours, a theme, and about thirty widgets: buttons,
  switch, slider, checkbox, radio, text and search fields, pickers, lists, forms, menus, segmented
  controls, scrollbar, navigation bars (the large title collapses on scroll), alert, action sheet
  and activity indicators. Scrolling, page transitions and the back swipe follow the platform. The
  other widgets (chips, data tables, navigation rails…) keep the Material look, and only some of
  the Apple-style ones have an adaptive constructor that picks the look from the platform.
- **Workaround:** Style the controls through their themes.
- **Evidence:** [#50](https://github.com/frus-rs/frus/issues/50),
  [docs/milestone-812.md](docs/milestone-812.md),
  [docs/milestone-913.md](docs/milestone-913.md),
  [docs/milestone-914.md](docs/milestone-914.md),
  [docs/milestone-916.md](docs/milestone-916.md),
  [docs/milestone-990.md](docs/milestone-990.md),
  [docs/milestone-992.md](docs/milestone-992.md),
  [docs/milestone-995.md](docs/milestone-995.md),
  [docs/milestone-1002.md](docs/milestone-1002.md)

### L-047 A data table's cell label stays on one line

- **Area:** widgets
- **Platforms:** All
- **Status:** partial
- **What you hit:** Up to 0.6.0, a table too narrow for its columns ran past its box rather
  than wrapping the labels, and in a virtualised table a data label wider than its heading ran
  into the next column. Since milestone 851 a label wider than its column wraps inside it and
  its row grows, between a least and a most height (`data_row_min_height`,
  `data_row_max_height`, `heading_row_height`, on the table or in `TableTheme`); a flexible
  column may shrink to its widest word, and where the width is unbounded every column is as
  wide as its widest label. What is left: where the rows' heights are set by something else
  (a virtualised table, frozen columns, a resizable grid) a label stays on one line and is cut
  at its cell's edge.
- **Workaround:** In those three, give the columns fixed widths wide enough for their labels.
- **Evidence:** [docs/milestone-758.md](docs/milestone-758.md),
  [docs/milestone-767.md](docs/milestone-767.md),
  [docs/milestone-851.md](docs/milestone-851.md)

### L-048 `FileTree` builds every visible row and has no arrow-key navigation between levels

- **Area:** widgets
- **Platforms:** All
- **Status:** fixed in 0.7.0
- **What you hit:** Up to 0.6.0, every row under an expanded node was built, scrolled into view
  or not, and Left on a closed node and Right on an open one did nothing; there was no
  type-ahead, no Home/End and no multi-selection. Since milestone 855 the open part of the tree
  is shown by a virtualised list: only the rows in view are built (50,000 open rows build the
  15 of a 400 px window). The keys of a desktop tree view — Right into a folder, Left up to the
  parent, Home, End, Enter, Space, type-ahead — move the focus to rows that are not built yet,
  through `Widget::on_row_key`, and `multi_select(true)` adds Ctrl/Cmd-click, Shift-click and
  Shift+arrows, with `on_selection_change`. Since milestone 858 a double click activates, Page
  Up and Page Down move a window, `*` opens every sibling folder, a focused row the wheel took
  out of view keeps its keys, rows can be dragged into folders (`on_move`, the tree scrolling
  near its edges), and Android hears a multiselectable tree. The same milestone made every
  virtualised list's rows answer Enter, Space and the arrows (their widgets used to be dropped
  with the frame), and `ListView::keyboard_navigation(true)` gives any list a desktop list's
  keys. What is left: a drop goes into a folder, never between two rows, and moves one row at a
  time.
- **Workaround:** To insert a row at a place, or move a selection of several, use commands of
  your own on the selection.
- **Evidence:** [docs/milestone-811.md](docs/milestone-811.md),
  [docs/milestone-855.md](docs/milestone-855.md),
  [docs/milestone-858.md](docs/milestone-858.md)

## Tooling and hot reload

### L-049 Hot reload was never tried on macOS

- **Area:** tooling
- **Platforms:** macOS
- **Status:** partial
- **What you hit:** `frus run` patches changes into the running application on Windows, Linux
  (since milestone 981), Android and the web. On macOS it was never tried.
- **Workaround:** `frus run --no-hot` restarts on every change instead; please report what you see
  on #288.
- **Evidence:** [#288](https://github.com/frus-rs/frus/issues/288),
  [docs/milestone-677.md](docs/milestone-677.md),
  [docs/milestone-981.md](docs/milestone-981.md)

### L-050 A hot patch cannot change the shape of live state

- **Area:** tooling
- **Platforms:** All
- **Status:** open
- **What you hit:** A patch replaces code, not data. Adding a field to a state that is alive, or
  otherwise changing its layout in memory, needs a restart.
- **Workaround:** Press `R` under `frus run` to restart afresh.
- **Evidence:** [docs/milestone-669.md](docs/milestone-669.md)

### L-051 Hot reload on Android builds a different package

- **Area:** tooling
- **Platforms:** Android
- **Status:** open
- **What you hit:** Under hot reload the engine builds its own Android project. Its manifest
  declares only INTERNET, VIBRATE and ACCESS_NETWORK_STATE, so a permission the application
  declares (the camera, notifications) is missing there; purchases answer `Unsupported`; and a
  flavor that changes the package name restarts instead of patching.
- **Workaround:** `frus run --no-hot` for the features above.
- **Evidence:** [docs/milestone-763.md](docs/milestone-763.md),
  [docs/milestone-790.md](docs/milestone-790.md),
  [docs/milestone-807.md](docs/milestone-807.md),
  [crates/frus-cli/src/hot.rs](crates/frus-cli/src/hot.rs)

### L-052 Web hot patches take seconds

- **Area:** tooling
- **Platforms:** Web
- **Status:** open
- **What you hit:** A patch on the web takes 7 to 9 s, and the first about 40 s, mostly spent by
  the engine processing the debug wasm (about 137 MB).
- **Workaround:** None.
- **Evidence:** [docs/milestone-816.md](docs/milestone-816.md)

### L-053 `frus mcp` answers one request at a time

- **Area:** tooling
- **Platforms:** All
- **Status:** fixed in 0.7.0
- **What you hit:** Up to 0.6.0, while `launch_app` waited for a build every other request
  waited too, and a cancellation was not acted on. Since milestone 854 each tool's call is
  served on its own thread: `app_status`, `get_logs` or a `ping` are answered while a launch
  builds, and `notifications/cancelled` stops the request it names (a cancelled launch ends the
  runs it started). Since milestone 859 the server also offers resources (the running
  application's widget tree, log and screenshot, the project, and every guide, shipped inside
  the program) and prompts (diagnosing a layout overflow, adding a screen, fixing the build,
  checking a UI change), reports the progress of long calls to a client that sends a
  `progressToken`, and a cancelled `hot_reload` or `hot_restart` abandons the rebuild it asked
  `frus run` for. Left: the resources are read on demand (no subscriptions), and the router's
  routes are not one of them (the DevTools protocol does not expose them).
- **Workaround:** None needed.
- **Evidence:** [docs/milestone-789.md](docs/milestone-789.md),
  [docs/milestone-854.md](docs/milestone-854.md),
  [docs/milestone-859.md](docs/milestone-859.md)

## Packaging and size

### L-054 The bundled fonts are a large share of a small application

- **Area:** packaging
- **Platforms:** All
- **Status:** partial
- **What you hit:** The bundled faces are about 3.4 MB, roughly 40% of a minimal application.
  A release `frus build` now cuts them, and the application's own fonts embedded with
  `include_font!`, to the characters the application can show: Latin, the scripts of its
  languages, the widgets' symbols and the text of its sources. What is left: a character
  outside those is drawn as a box (the log names it), until its language or range is declared;
  a build made with `cargo` by hand, or `frus run`, embeds the fonts whole; a font embedded
  with `include_bytes!` is not cut; the sizes on macOS were not measured.
- **Workaround:** Declare the languages and ranges the application shows in
  `[package.metadata.frus.fonts]`; turn off the faces you do not need.
- **Evidence:** [#20](https://github.com/frus-rs/frus/issues/20),
  [docs/milestone-292.md](docs/milestone-292.md),
  [docs/milestone-567.md](docs/milestone-567.md),
  [docs/milestone-823.md](docs/milestone-823.md),
  [docs/guide/text.md](docs/guide/text.md)

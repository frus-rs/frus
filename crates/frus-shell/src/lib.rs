// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus-shell` — frus's **framework layer**.
//!
//! Creates a native window (through `winit`), initialises the `frus-gpu`
//! [`frus_gpu::Renderer`] and drives the `event → frame` loop for any [`Application`]. This
//! is the only platform-dependent layer.

#![deny(missing_docs)]

// The README's example is compiled by `cargo test --doc`, so it cannot rot.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

// The `desktop` / `android` / `ios` / `web` aliases come from `build.rs`. They hold
// for **this** crate only: the `main!` macro below expands in the user's crate, so
// it keeps explicit `target_os` / `target_arch` predicates.

// Accessibility: AccessKit on desktop, a hand-rolled DOM bridge on the web, and a node
// provider of our own on Android (milestone 782) — not iOS (see a11y.rs, a11y_web.rs,
// a11y_android.rs and android_accessibility.rs).
#[cfg(desktop)]
mod a11y;
#[cfg(any(android, test))]
mod a11y_android;
#[cfg(any(web, test))]
mod a11y_web;
#[cfg(any(windows, test))]
mod absolute_mouse;
#[cfg(web)]
mod address;
/// Selecting aligned and cut texts through the shell (milestone 742).
#[cfg(all(test, desktop))]
mod aligned_selection_tests;
#[cfg(android)]
mod android_accessibility;
#[cfg(android)]
mod android_autofill;
#[cfg(android)]
mod android_clipboard;
#[cfg(android)]
mod android_contacts;
#[cfg(android)]
mod android_device;
#[cfg(android)]
mod android_ime;
#[cfg(all(android, feature = "secure-store"))]
mod android_keystore;
#[cfg(android)]
mod android_lifecycle;
#[cfg(android)]
mod android_link;
#[cfg(android)]
mod android_location;
#[cfg(android)]
mod android_nfc;
#[cfg(all(android, feature = "notifications"))]
mod android_notification;
#[cfg(android)]
mod android_orientation;
#[cfg(android)]
mod android_permission;
#[cfg(android)]
mod android_platform_view;
#[cfg(android)]
mod android_printing;
#[cfg(android)]
mod android_sensors;
#[cfg(android)]
mod android_settings;
#[cfg(android)]
mod android_share;
#[cfg(android)]
mod android_system_bars;
#[cfg(android)]
mod android_text_services;
// The system trust store, for the HTTP client (milestone 899).
#[cfg(all(android, feature = "net"))]
mod android_trust;
mod app;
mod application;
/// Back, Escape and the back swipe close the topmost overlay (milestone 860).
#[cfg(test)]
mod back_closes_overlays_tests;
// Signing in through the system's browser (feature `auth`, milestone 795).
#[cfg(feature = "auth")]
mod auth;
#[cfg(any(android, test))]
mod autofill;
#[cfg(any(feature = "auth", feature = "passkeys", all(feature = "net", not(web))))]
mod base64url;
// The build mode, the flavor, the version and the build-time values (milestone 790).
// The buses of a Linux desktop, and the notification a check waits with (milestone 1029).
/// A field's caret through text that mixes directions, through the shell (milestone 747).
#[cfg(all(test, desktop))]
mod bidi_caret_tests;
mod build_info;
mod cache_dir;
#[cfg(all(unix, desktop, not(target_os = "macos")))]
mod desktop_bus;
// Adding an event to the calendar (milestone 936).
pub mod calendar;
#[cfg(feature = "camera")]
mod camera;
mod caret;
mod command;
// Watching the device's networks (milestone 777).
mod connectivity;
// Picking a contact (milestone 935).
pub mod contacts;
#[cfg(web)]
mod contacts_web;
mod data_dir;
/// A SQLite database in the application's data folder (feature `sqlite`, milestone 795).
#[cfg(feature = "sqlite")]
pub mod database;
/// DevTools' service in the application (milestone 788): debug builds only.
#[cfg(debug_assertions)]
mod devtools;
#[cfg(all(desktop, feature = "file-dialogs"))]
mod file_dialog;
mod file_drop;
mod frame_stats;
mod frame_wake;
// Game controllers (milestone 933).
pub mod gamepad;
#[cfg(target_os = "linux")]
mod gamepad_linux;
#[cfg(web)]
mod gamepad_web;
pub mod geolocation;
mod gesture;
mod gpu_pass;
mod headless;
mod pinch;
#[cfg(any(web, android))]
mod pointer_lock;
// Haptic feedback (milestone 777).
pub mod haptics;
#[cfg(any(web, test))]
mod history;
mod hover;
#[cfg(any(desktop, web, android, test))]
mod live_region;
// The system's check of the device's owner: fingerprint, face, screen lock (milestone 900).
pub mod local_auth;
// The disk cache of fetched images (milestone 795).
#[cfg(all(feature = "net", not(web)))]
mod http_cache;
mod icon;
// Where network images come from (milestone 795).
#[cfg(feature = "net")]
mod image_cache;
#[cfg(any(android, test))]
mod ime;
// The system's text services: spell check, process text (milestone 829).
#[cfg(desktop)]
mod instance;
#[cfg(any(
    all(desktop, feature = "file-dialogs"),
    all(any(desktop, android), feature = "notifications")
))]
mod interface_thread;
mod link;
mod logging;
#[cfg(windows)]
mod main_stack;
// The system's memory signals (milestone 840): Android's levels, the Web's hidden page.
mod memory_pressure;
#[cfg_attr(not(android), allow(dead_code))]
mod textservices;
// Opening an address in the system's handler (milestone 775).
/// **Dio**, the HTTP client (behind the `net` feature; JSON with `json`): options,
/// typed responses and errors, a swappable engine (milestone 872).
#[cfg(feature = "net")]
pub mod dio;
/// Cross-platform `fetch` HTTP helper (behind the `net` feature).
#[cfg(feature = "net")]
pub mod net;
// WebSockets (milestone 1042).
#[cfg(feature = "net")]
mod web_socket;
// NFC tags (milestone 934).
pub mod nfc;
#[cfg(web)]
mod nfc_web;
#[cfg(all(any(desktop, android, web), feature = "notifications"))]
mod notification;
mod notification_click;
#[cfg(all(unix, desktop, not(target_os = "macos"), feature = "notifications"))]
mod notification_linux;
#[cfg(all(web, feature = "notifications"))]
mod notification_web;
#[cfg(all(windows, feature = "notifications"))]
mod notification_windows;
mod open_url;
// Calling the platform yourself: JNI on Android, web-sys on the web (milestone 839).
#[cfg(test)]
mod fingerprint_tests;
#[cfg(test)]
mod modal_scroll_tests;
#[cfg(test)]
mod overlay_scope_tests;
pub mod platform;
pub mod plugin;
#[cfg(test)]
mod rebuild_tests;
#[cfg(test)]
mod repaint_tests;
#[cfg(test)]
mod restoration_tests;
#[cfg(test)]
mod scoped_tests;
// Asking the person for the camera, the microphone, the location (milestone 730).
#[cfg(target_os = "macos")]
mod macos_permission;
mod permission;
// Bluetooth Low Energy: scanning, connecting, GATT (feature `ble`, milestone 940).
#[cfg(feature = "ble")]
pub mod ble;
#[cfg(all(android, feature = "ble"))]
mod ble_android;
#[cfg(all(unix, desktop, not(target_os = "macos"), feature = "ble"))]
mod ble_linux;
#[cfg(all(web, feature = "ble"))]
mod ble_web;
#[cfg(all(windows, feature = "ble"))]
mod ble_windows;
// Passkeys: creating one and signing in with it (feature `passkeys`, milestone 938).
#[cfg(all(android, feature = "passkeys"))]
mod android_passkeys;
#[cfg(all(unix, desktop, not(target_os = "macos"), feature = "passkeys"))]
mod fido2;
#[cfg(feature = "passkeys")]
pub mod passkeys;
#[cfg(all(unix, desktop, not(target_os = "macos"), feature = "passkeys"))]
mod passkeys_linux;
#[cfg(all(web, feature = "passkeys"))]
mod passkeys_web;
#[cfg(all(windows, feature = "passkeys"))]
mod passkeys_windows;
#[cfg(all(unix, desktop, not(target_os = "macos"), feature = "passkeys"))]
mod prompt_linux;
// Codes that arrive by SMS (features `sms-token` and `sms-code`, milestones 1022 and
// 1023).
#[cfg(feature = "sms-token")]
pub mod sms_code;
// Key attestation: a device key and the chain vouching for it (feature `attestation`,
// milestone 943).
#[cfg(all(android, feature = "attestation"))]
mod android_attestation;
#[cfg(feature = "attestation")]
pub mod attestation;
// Native views inside the page (milestone 794): decided here on every host, carried out on
// Android by android_platform_view.rs.
#[cfg_attr(not(android), allow(dead_code))]
mod platform_view;
// Printing a PDF document through the system's print dialog (milestone 937).
pub mod printing;
#[cfg(web)]
mod printing_web;
#[cfg(windows)]
mod printing_windows;
// Whether the user asked for less motion, on the desktops, iOS and the Web (milestone 778).
mod reduce_motion;
mod reload;
// Where each platform keeps the restoration data (milestone 753).
mod restoration;
#[cfg(feature = "scanner")]
mod scanner;
#[cfg(web)]
mod web_device;
#[cfg(web)]
mod web_permission;
// How long the application takes to show its first frame (milestone 683, #211).
// Global shortcuts (milestone 709).
mod shortcuts;
mod startup;
mod storage;
// Showing and hiding the system bars (milestone 898).
pub mod system_chrome;
// The taskbar's badge and progress (milestone 708).
mod taskbar;
// A platform surface feeding an external texture (milestone 793).
mod texture_surface;
// The tray icon (milestone 706): its description everywhere, the system's own on the desktop.
mod tray;
// Video playback (feature `video`, milestone 797).
#[cfg(feature = "video")]
mod video;
// GStreamer, which plays and records on Linux (milestone 1025).
#[cfg(all(target_os = "linux", any(feature = "video", feature = "images")))]
mod gstreamer;
#[cfg(all(
    target_os = "linux",
    any(feature = "video-recording", feature = "video-reduction")
))]
mod gstreamer_encoders;
// Audio playback (feature `audio`, milestone 902), through the video's players.
#[cfg(feature = "audio")]
mod audio;
// Recording from the microphone (feature `audio`, milestone 903).
#[cfg(feature = "audio")]
mod audio_recorder;
// What the sound's recorder and the camera's share (milestone 1035).
#[cfg(all(
    web,
    any(
        feature = "audio",
        feature = "video-recording",
        feature = "video-reduction"
    )
))]
mod js_calls;
#[cfg(any(feature = "audio", feature = "video-recording"))]
mod record_clock;
// Picking files and photos everywhere (feature `file-picker`, milestone 907).
#[cfg(all(feature = "file-picker", target_os = "android"))]
mod android_picker;
#[cfg(feature = "file-picker")]
mod file_picker;
// Making a picture smaller (milestone 1043).
#[cfg(all(feature = "images", target_os = "linux"))]
mod heic_gstreamer;
#[cfg(feature = "images")]
mod image_reduction;
#[cfg(all(feature = "images", target_os = "linux"))]
mod libheif;
#[cfg(feature = "images")]
mod system_images;
// In-app purchases (feature `purchases`, milestone 807).
#[cfg(feature = "purchases")]
mod purchases;
// The Web side of a reload under `frus run`: the states kept across the page's reload.
#[cfg(web)]
mod web_dev;
// Hot reload: patches applied while the application runs (the `hot-reload` feature).
#[cfg(feature = "hot-reload")]
mod hot;
// The channel `frus run` restarts an application through.
#[cfg(any(desktop, android))]
mod dev;
// What the keys of `frus run` ask a running application, on every platform.
mod dev_commands;
/// What splits the screen: a foldable's hinge or fold, and the cut-outs (milestone 1020).
mod display_features;
mod remote;
/// The async runtime: one executor and a reactor, shared by every asynchronous
/// effect. Native only — on the Web the browser is the runtime.
#[cfg(not(web))]
pub(crate) mod runtime;
#[cfg(feature = "secure-store")]
mod secure_store;
mod selection;
// The frame as a screen reader reads it (milestone 1007).
mod semantics_view;
// The device's motion sensors (milestone 901).
pub mod sensors;
// What other applications share into this one (milestone 801).
mod received_share;
// Sharing through the system's share sheet (milestone 775).
mod share;
mod simulated;
mod subscription;
mod theming;
#[cfg(all(windows, any(feature = "camera", feature = "video")))]
mod thread_end;
#[cfg(windows)]
mod title_bar;
// Native views hosted over frus's surface (milestone 802): what the Windows and the web hosts
// share, and the factories plugins register.
#[cfg_attr(not(any(windows, web)), allow(dead_code))]
mod view_host;
#[cfg(web)]
mod web_clipboard;
#[cfg(any(web, test))]
mod web_editing;
#[cfg(any(web, test))]
mod web_failure;
#[cfg(web)]
mod web_icon;
#[cfg(any(web, test))]
mod web_keys;
// The web host of native views (milestone 802).
#[cfg(any(web, test))]
mod web_page;
// What the platform paints next to the frame: the web page and toolbar, a desktop caption.
#[cfg(any(web, windows, test))]
mod bar_colors;
#[cfg(web)]
mod web_platform_view;
// The page's own text: find-in-page, printing, search engines (milestone 830).
#[cfg(any(web, test))]
mod web_text;
// A web view controller's page in an `<iframe>` (milestone 804).
#[cfg(all(web, feature = "webview"))]
mod web_frame;
// The web views' protocol as the Windows and the web hosts speak it (milestone 804).
#[cfg(any(
    all(windows, feature = "webview2"),
    all(web, feature = "webview"),
    all(test, feature = "webview")
))]
// Windows uses all of it; the web and the tests elsewhere a part.
#[cfg_attr(not(all(windows, feature = "webview2")), allow(dead_code))]
mod web_view_protocol;
mod widget_app;
mod window;
// The desktop window's size, place and maximized state, kept between runs (milestone 783).
#[cfg(any(desktop, test))]
mod window_memory;
// X11 rather than Wayland under WSLg, whose compositor crashes on Wayland windows (milestone 843).
#[cfg(any(all(desktop, target_os = "linux"), test))]
mod window_system;
// The Windows host of native views (milestone 802).
/// The file tree through the shell (milestone 855).
#[cfg(all(test, desktop))]
mod file_tree_tests;
/// The keyboard in a virtualised list through the shell (milestone 858).
#[cfg(all(test, desktop))]
mod list_keys_tests;
/// Shortcuts written with the primary modifier, and the editing defaults overridden, through
/// the shell (milestone 852).
#[cfg(all(test, desktop))]
mod platform_shortcut_tests;
/// The Apple-style pull to refresh through the shell (milestone 993).
#[cfg(all(test, desktop))]
mod sliver_refresh_tests;
/// The time picker dialog's dial, keys and fields through the shell (milestone 991).
#[cfg(all(test, desktop))]
mod time_picker_dialog_tests;
#[cfg(windows)]
mod windows_platform_view;
/// Word and line deletion in a field, through the shell (milestone 849).
#[cfg(all(test, desktop))]
mod word_deletion_tests;
// When the next frame comes, with decoration alone moving (milestone 783).
mod pacing;

/// A windowless driver for tests. Hidden: not part of what an application builds on.
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub use app::testing;
#[cfg(any(test, feature = "testing"))]
mod tester;
pub use app::App;
pub use application::{app_lifecycle, Application, Lifecycle, LocationStrategy};
#[doc(hidden)]
pub use build_info::{__BuildInfo, __register_build};
pub use build_info::{app_version, build_mode, flavor, AppVersion, BuildMode};
/// The camera (feature `camera`, milestone 798): [`available_cameras`], [`CameraController`] and
/// the [`CameraPreview`] widget.
#[cfg(feature = "camera")]
pub use camera::{
    available_cameras, CameraController, CameraDescription, CameraError, CameraImage,
    CameraImageFormat, CameraLensDirection, CameraPlane, CameraPreview, FlashMode, Picture,
    ResolutionPreset,
};
/// Recording videos (feature `video-recording`, milestone 1035).
#[cfg(feature = "video-recording")]
pub use camera::{VideoRecordConfig, VideoRecording};
pub use command::Command;
pub use data_dir::app_data_dir;
#[cfg(all(desktop, feature = "file-dialogs"))]
pub use file_dialog::FileDialog;
/// **frus's own wgpu**, for a [`GpuPass`]: the version the renderer draws with, so an
/// application never pins one of its own.
pub use frus_gpu::wgpu;
/// A box the application draws on frus's GPU device itself (milestone 792), and what it
/// draws with.
pub use frus_gpu::{
    texture_compression, GpuCallback, GpuPassContext, PassState, PassTargets, TextureCompression,
    GPU_PASS_DEPTH_FORMAT, GPU_PASS_FORMAT,
};
pub use gpu_pass::GpuPass;
pub use haptics::HapticsError;
#[cfg(any(desktop, ios))]
#[doc(hidden)]
pub use headless::__headless_from_args;
#[doc(hidden)]
pub use headless::__register_headless;
#[cfg(android)]
#[doc(hidden)]
pub use headless::{__headless_android_run, __headless_android_stop};
pub use headless::{
    cancel_job, is_job_scheduled, run_headless, schedule_job, BackgroundJob, HeadlessContext,
    HeadlessEntry, JobError, JobNotification, MIN_JOB_PERIOD,
};
pub use icon::AppIcon;
pub use link::{link_among, location_of_link};
#[cfg(all(any(desktop, android, web), feature = "notifications"))]
pub use notification::{NotificationError, NotificationResponse, SystemNotification};
pub use notification_click::NotificationClick;
#[cfg(all(windows, feature = "notifications"))]
#[doc(hidden)]
pub use notification_windows::__notification_clicks;
pub use open_url::{open_url, OpenUrlError};
pub use pacing::DECORATIVE_FRAME_RATE;
pub use permission::{open_permission_settings, Permission, PermissionStatus};
pub use platform_view::{register_android_view_factory, PlatformViewError};
pub use received_share::SharedContent;
pub use remote::RemoteData;
/// Reading QR codes and barcodes (feature `scanner`, milestone 798): the [`Scanner`] widget.
#[cfg(feature = "scanner")]
pub use scanner::{
    decode_luma, Barcode, BarcodeCapture, BarcodeFormat, DetectionSpeed, Scanner,
    ScannerController, ScannerState,
};
#[cfg(feature = "secure-store")]
pub use secure_store::{secure_store, SecureStore, SecureStoreError};
pub use share::{share, Share, ShareError, ShareOutcome};
pub use shortcuts::GlobalShortcut;
#[cfg(android)]
#[doc(hidden)]
pub use storage::__android_started;
#[doc(hidden)]
pub use storage::__install_storage;
pub use subscription::Subscription;
pub use taskbar::{Taskbar, TaskbarProgress};
#[cfg(any(test, feature = "testing"))]
pub use tester::Tester;
pub use texture_surface::{FrameObserver, SurfaceFormat, SurfaceFrame, TextureSurface};
pub use tray::Tray;
pub use view_host::{
    register_platform_view_factory, NativeView, PlatformViewChannel, PlatformViewContext,
};
pub use widget_app::FrusApp;
pub use window::{Window, WindowKind};

/// Cross-platform HTTP (`net` feature) — the [`fetch`] shorthand, the [`Request`]
/// builder (method / headers / body / timeout) and the [`FetchError`] error type.
#[cfg(feature = "net")]
pub use net::{fetch, fetch_bytes, FetchError, Method, Request, Response, MAX_RESPONSE_BYTES};

/// Audio playback (feature `audio`, milestone 902): [`AudioPlayer`].
#[cfg(feature = "audio")]
pub use audio::{AudioError, AudioPlayer, AudioPlayerValue};
/// Recording from the microphone (feature `audio`, milestone 903): [`AudioRecorder`].
#[cfg(feature = "audio")]
pub use audio_recorder::{AudioRecorder, RecordConfig, RecordError, Recording};
#[cfg(all(feature = "auth", feature = "secure-store"))]
pub use auth::stored_refresh_token;
/// Signing in through the system's browser (feature `auth`, milestone 795).
#[cfg(feature = "auth")]
pub use auth::{auth_session, AuthError, AuthRequest, AuthTokens, DEFAULT_AUTH_TIMEOUT};
/// A SQLite database (feature `sqlite`, milestone 795): [`database()`], [`Database`].
#[cfg(feature = "sqlite")]
pub use database::{database, Database, DatabaseBuilder, DatabaseError, Row};
/// Picking files and photos on every platform (feature `file-picker`, milestone 907):
/// [`FilePicker`], [`PickedFile`].
#[cfg(feature = "file-picker")]
pub use file_picker::{FileKind, FilePicker, PickError, PickedFile};
/// Making a picture smaller before it is sent (feature `images`, milestone 1043):
/// [`ImageReduction`].
#[cfg(feature = "images")]
pub use image_reduction::{ImageReduction, ImageReductionError, ReducedImage};
/// In-app purchases (feature `purchases`, milestone 807): [`Purchases`], [`FakeStore`].
#[cfg(feature = "purchases")]
pub use purchases::{
    FakeOutcome, FakeStore, Product, ProductKind, ProductsResponse, PurchaseError, PurchaseStatus,
    PurchaseSubscription, PurchaseUpdate, Purchases,
};
/// A still picture out of a video (features `video` and `images`, milestone 1045):
/// [`VideoStill`].
#[cfg(all(feature = "video", feature = "images"))]
pub use video::VideoStill;
/// Video playback (feature `video`, milestone 797): [`VideoPlayerController`], [`VideoPlayer`].
#[cfg(feature = "video")]
pub use video::{
    DataSource, DurationRange, VideoControls, VideoControlsStyle, VideoError, VideoPlayer,
    VideoPlayerController, VideoPlayerValue, VideoProgressColors, VideoProgressIndicator,
};
/// A video made smaller before it is sent (feature `video-reduction`, milestone 1046):
/// [`VideoReduction`].
#[cfg(feature = "video-reduction")]
pub use video::{ReducedVideo, VideoReduction, VideoReductionError};
/// A connection that stays open (feature `net`, milestone 1042): [`WebSocket`].
#[cfg(feature = "net")]
pub use web_socket::{
    WebSocket, WebSocketClose, WebSocketError, WebSocketMessage, WebSocketOptions,
};

/// The size the disk cache of network images is kept under by default.
#[cfg(all(feature = "net", not(web)))]
pub use http_cache::DEFAULT_DISK_CACHE_BYTES;
/// The cache of network images, in memory and on disk (`net` feature, milestone 795).
#[cfg(feature = "net")]
pub use image_cache::{image_cache, ImageCache};

/// Re-export: size classes and orientation, so the application can drive its own
/// responsive behaviour.
pub use frus_widgets::{Brightness, Locale, Orientation, ScrollPhysics, SizeClass, ThemeMode};

/// Re-export: a frame from any thread, for a [`GpuPass`] fed by one.
pub use frus_widgets::request_frame;

/// Re-export of the Android entry type (supplied by `winit` / `android-activity`),
/// so an application can type its `android_main` without depending on winit.
#[cfg(android)]
pub use winit::platform::android::activity::AndroidApp;

/// Re-exports **for the [`main!`] macro**: the application declares its single entry
/// point without depending on these crates directly.
#[doc(hidden)]
pub use anyhow;
#[doc(hidden)]
pub use log;
/// Names the application's crate for its logs; called by [`main!`] (milestone 604).
#[doc(hidden)]
pub use logging::name_app as __name_app;

/// Sets the logs up before the application is made, so that what it logs while it is made
/// reaches the terminal; called by [`main!`]. The entry point's own set-up is then a no-op.
#[doc(hidden)]
#[cfg(desktop)]
pub fn __init_logging() {
    logging::init::<()>();
}

/// Elsewhere, the entry point sets the logs up.
#[doc(hidden)]
#[cfg(not(desktop))]
pub fn __init_logging() {}

/// With the `hot-reload` feature, what `main!` adds: a `main`, so that the application's
/// `src/lib.rs` can be compiled as the program a hot-reload patch replaces (`frus run --hot`,
/// milestone 670). Decided here, where the feature is known: the application's crate is never
/// asked about it.
#[doc(hidden)]
#[macro_export]
#[cfg(all(
    feature = "hot-reload",
    not(any(target_os = "android", target_arch = "wasm32"))
))]
macro_rules! __hot_main {
    () => {
        #[allow(dead_code)]
        fn main() -> $crate::anyhow::Result<()> {
            run()
        }
    };
}

/// On the web and on Android, the program a patch replaces is a binary too, which must have a
/// `main`; the application still starts from its `#[wasm_bindgen(start)]` function, or from
/// `android_main` on Android (milestone 680).
#[doc(hidden)]
#[macro_export]
#[cfg(all(
    feature = "hot-reload",
    any(target_arch = "wasm32", target_os = "android")
))]
macro_rules! __hot_main {
    () => {
        #[allow(dead_code)]
        fn main() {}
    };
}

/// Without the `hot-reload` feature, nothing.
#[doc(hidden)]
#[macro_export]
#[cfg(not(feature = "hot-reload"))]
macro_rules! __hot_main {
    () => {};
}

/// Declares a frus application's **single entry point**. Invoked **exactly once** (in
/// the application's library), it generates the entry point of **every platform**, all
/// delegating to the **same** application:
///
/// - **desktop and iOS**: a `run()` function, which the app's thin binary calls;
/// - **Android**: the native `android_main` symbol the activity expects;
/// - **web**: the `#[wasm_bindgen(start)]` function.
///
/// The `cfg`s below are written with **explicit** `target_os` / `target_arch`
/// predicates rather than the `desktop` / `android` / `web` aliases from `build.rs`:
/// the body of a `macro_rules!` expands in the **application's** crate, where those
/// aliases are not defined. A `#[cfg(desktop)]` there would always be false, and the
/// application would end up with no entry point at all.
///
/// The argument is an **expression** building the application (re-evaluated per
/// platform, never shared):
///
/// ```ignore
/// frus_shell::main!(App::default());
/// ```
///
/// **Headless entry points** (milestone 828) follow, by name: functions that run with no
/// window, which [`schedule_job`] schedules (see [`HeadlessContext`]):
///
/// ```ignore
/// fn sync(cx: &frus_shell::HeadlessContext) -> frus_shell::anyhow::Result<()> {
///     cx.prefs().set("synced", true)?;
///     Ok(())
/// }
///
/// frus_shell::main!(App::default(), headless: { "sync" => sync });
/// ```
///
/// With them, the macro also generates the native method Android's job service calls, and
/// the desktop's `run()` runs one and ends when the program is started with
/// `--frus-job <name>`. Without them, nothing of it is compiled into the application.
///
/// The web platform keeps its own `wasm-bindgen` dependency (targeted at `wasm32`),
/// which the generated `#[wasm_bindgen(start)]` entry point refers to via
/// `::wasm_bindgen`.
#[macro_export]
macro_rules! main {
    ($app:expr $(,)?) => {
        $crate::__main!($app; );
    };
    ($app:expr, headless: { $($name:literal => $entry:path),+ $(,)? } $(,)?) => {
        /// The application's headless entry points, by name. Generated by
        /// [`frus_shell::main!`].
        static __FRUS_HEADLESS_ENTRIES: &[(&str, $crate::HeadlessEntry)] =
            &[$(($name, $entry as $crate::HeadlessEntry)),+];

        $crate::__main!($app; $crate::__register_headless(__FRUS_HEADLESS_ENTRIES));

        /// **Android**: what `dev.frus.FrusJobService` calls to run a job. Generated by
        /// [`frus_shell::main!`].
        ///
        /// # Safety
        ///
        /// Called by the Java VM only, with the arguments of a static native method.
        #[cfg(target_os = "android")]
        #[no_mangle]
        pub unsafe extern "system" fn Java_dev_frus_FrusJobService_nativeRun(
            env: *mut ::core::ffi::c_void,
            class: *mut ::core::ffi::c_void,
            context: *mut ::core::ffi::c_void,
            name: *mut ::core::ffi::c_void,
            input: *mut ::core::ffi::c_void,
            files: *mut ::core::ffi::c_void,
            job: i32,
        ) -> i32 {
            $crate::__name_app(::core::module_path!());
            $crate::__register_build($crate::__build_info!());
            // SAFETY: the arguments are the Java VM's, for this static native method.
            unsafe {
                $crate::__headless_android_run(
                    env,
                    class,
                    context,
                    name,
                    input,
                    files,
                    job,
                    __FRUS_HEADLESS_ENTRIES,
                )
            }
        }

        /// **Android**: what `dev.frus.FrusJobService` calls when the system stops a job.
        /// Generated by [`frus_shell::main!`].
        #[cfg(target_os = "android")]
        #[no_mangle]
        pub extern "system" fn Java_dev_frus_FrusJobService_nativeStop(
            _env: *mut ::core::ffi::c_void,
            _class: *mut ::core::ffi::c_void,
            job: i32,
        ) {
            $crate::__headless_android_stop(job);
        }
    };
}

/// The entry points [`main!`] generates; `$headless` is run first in each (the headless
/// entry points' registration, or nothing).
#[doc(hidden)]
#[macro_export]
macro_rules! __main {
    ($app:expr; $($headless:expr)?) => {
        /// **Desktop and iOS** entry point: opens the window and drives the loop
        /// (called by the application's thin binary, or by the `.app` bundle's `main`
        /// on iOS). Generated by [`frus_shell::main!`].
        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        pub fn run() -> $crate::anyhow::Result<()> {
            $crate::__name_app(::core::module_path!());
            $crate::__register_build($crate::__build_info!());
            $crate::__install_storage();
            $crate::__init_logging();
            $( $headless; )?
            // `--frus-job <name>`, or a push message: one headless entry point, no window. An
            // application that has none ends there, rather than open for each message.
            if let ::core::option::Option::Some(ran) = $crate::__headless_from_args() {
                return ran;
            }
            $crate::run($app)
        }

        // Hot reload under `frus run --hot`: a `main`, with the `hot-reload` feature only.
        $crate::__hot_main!();

        /// **Android** entry point: called by the native activity. Generated by
        /// [`frus_shell::main!`].
        #[cfg(target_os = "android")]
        #[no_mangle]
        fn android_main(android_app: $crate::AndroidApp) {
            $crate::__name_app(::core::module_path!());
            $crate::__register_build($crate::__build_info!());
            $( $headless; )?
            $crate::__android_started(&android_app);
            if let ::core::result::Result::Err(err) = $crate::run_android($app, android_app) {
                $crate::log::error!("frus (android) stopped: {:#}", err);
            }
        }

        /// **Web** entry point: called when the wasm module loads. Generated by
        /// [`frus_shell::main!`].
        #[cfg(target_arch = "wasm32")]
        #[::wasm_bindgen::prelude::wasm_bindgen(start)]
        pub fn start() {
            $crate::__name_app(::core::module_path!());
            $crate::__register_build($crate::__build_info!());
            $crate::__install_storage();
            $( $headless; )?
            if let ::core::result::Result::Err(err) = $crate::run_web($app) {
                $crate::log::error!("frus (web) stopped: {:#}", err);
            }
        }
    };
}

/// Runs an application: opens the window and drives the event loop.
///
/// ```no_run
/// # struct MyApp;
/// # impl frus_shell::Application for MyApp {
/// #     type Message = ();
/// #     fn update(&mut self, _m: ()) -> frus_shell::Command<()> { frus_shell::Command::none() }
/// #     fn view(&self, _t: &frus_widgets::Theme)
/// #         -> Box<dyn frus_widgets::Widget<()>> { unimplemented!() }
/// # }
/// frus_shell::run(MyApp).unwrap();
/// ```
#[cfg(desktop)]
pub fn run<A: Application>(mut app: A) -> anyhow::Result<()> {
    startup::begin();
    storage::__install_storage();
    // Where the renderer draws through Vulkan — Linux, or any desktop given `WGPU_BACKEND=vulkan`
    // — it keeps its compiled pipelines between launches: in the user's cache folder, under the
    // program's name (milestones 685 and 697, #217). Nothing is written elsewhere.
    if let Some(dir) = std::env::current_exe().ok().and_then(|exe| {
        cache_dir::desktop(
            std::env::consts::OS,
            |name| std::env::var_os(name),
            exe.file_stem()?,
        )
    }) {
        frus_gpu::set_pipeline_cache_dir(dir);
    }
    // The application's `log` output, in the terminal, with nothing to set up
    // (milestone 604). `RUST_LOG` still decides over the default.
    logging::init::<A>();

    // Live-reload (dev): rehydrate the state left behind by the previous binary,
    // before `init` — see [`Application::restore_state`].
    reload::restore_from_env(&mut app);

    // An application that means to be one window: the second process hands its link to the
    // first and ends; the first serves the ones that come after it.
    if let Some(id) = app.instance_id() {
        match instance::claim(&id, link::link_among(std::env::args()).as_deref()) {
            instance::Claim::Handed => return Ok(()),
            instance::Claim::First(server) => instance::serve_into_queue(server),
        }
    }

    // A loop whose **user events** are messages: asynchronous effects deliver their
    // result through an `EventLoopProxy<Message>`.
    let mut builder = winit::event_loop::EventLoop::<A::Message>::with_user_event();
    // Under WSLg, X11: its compositor crashes on Wayland windows (milestone 843).
    #[cfg(target_os = "linux")]
    if window_system::x11_preferred() {
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_x11();
    }
    // A mouse that says where it is, which winit takes for movements (milestone 1072).
    #[cfg(windows)]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        builder.with_msg_hook(absolute_mouse::hear);
    }
    let event_loop = builder.build()?;
    // Keep asking for frames while an animation runs; otherwise wait.
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);

    let proxy = event_loop.create_proxy();
    let mut app = App::new(app, proxy);
    // Where a page is built and laid out: Windows gives the main thread 1 MB of stack.
    #[cfg(windows)]
    let ran = main_stack::with_room(|| event_loop.run_app(&mut app));
    #[cfg(not(windows))]
    let ran = event_loop.run_app(&mut app);
    if let Err(err) = ran {
        // The window system went away (or the loop failed otherwise): what was last noted
        // of the window is still the place to open it next time.
        app.keep_last_placement();
        return Err(loop_ended(err));
    }
    Ok(())
}

/// What a loop that ended in failure says. winit reports a lost connection to the window
/// system (the Wayland compositor or X server closed or restarted) only as `Exit Failure: 1`,
/// after its own `Io error` lines; that alone does not tell the developer what went away.
#[cfg(desktop)]
fn loop_ended(err: winit::error::EventLoopError) -> anyhow::Error {
    match err {
        winit::error::EventLoopError::ExitFailure(code) => anyhow::anyhow!(
            "the window system ended the connection (exit failure {code}): the display server \
             closed or restarted, and the window went with it"
        ),
        other => other.into(),
    }
}

/// Runs an application on **iOS**. Same shape as [`run`] — winit takes care of
/// `UIApplicationMain` itself and `wgpu` renders through Metal — but without the
/// three desktop services that have no UIKit backend: no `env_logger` (stderr is
/// not readable on a device), no `arboard` clipboard, no AccessKit.
///
/// The [`main!`] macro generates the same `run()` as on desktop: it is the `.app`
/// bundle's binary that calls it from its `main`.
///
/// **Status: bootstrapping.** Lifecycle, safe-area insets, IME and the soft
/// keyboard are not wired yet — see the ROADMAP.
#[cfg(ios)]
pub fn run<A: Application>(app: A) -> anyhow::Result<()> {
    startup::begin();
    storage::__install_storage();
    let event_loop = winit::event_loop::EventLoop::<A::Message>::with_user_event().build()?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);

    let proxy = event_loop.create_proxy();
    let mut app = App::new(app, proxy);
    event_loop.run_app(&mut app)?;
    Ok(())
}

/// Runs an application in the **browser** (wasm + WebGPU): winit creates a
/// `<canvas>` and **appends it** to the document, the renderer initialises
/// asynchronously (nothing may block on the web), and the loop is handed to the
/// browser through `spawn_app`, which never returns. Called from the application's
/// `#[wasm_bindgen(start)]` entry point.
#[cfg(web)]
pub fn run_web<A: Application + 'static>(app: A) -> anyhow::Result<()> {
    use winit::platform::web::EventLoopExtWebSys;
    startup::begin();
    storage::__install_storage();

    // Panics → the browser console, instead of an opaque "unreachable" — and the page, which
    // would otherwise stay as it was, silent (milestone 745).
    web_failure::install_panic_hook();
    // The application's `log` output, in the browser's console (milestone 604).
    logging::init::<A>();
    // The browser's operating system, before any theme is built: a web build is built for
    // no operating system, and the conventions to follow are those of the one the page is
    // read on (milestone 614).
    if let Some(navigator) = web_sys::window().map(|window| window.navigator()) {
        let platform = frus_widgets::TargetPlatform::from_browser(
            &navigator.platform().unwrap_or_default(),
            &navigator.user_agent().unwrap_or_default(),
            navigator.max_touch_points(),
        );
        frus_widgets::__set_detected_target_platform(platform);
        log::info!("target platform: {platform}, from the browser");
    }

    let event_loop = winit::event_loop::EventLoop::<A::Message>::with_user_event().build()?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);

    let proxy = event_loop.create_proxy();
    let app = App::new(app, proxy);
    // On the web the loop is driven by the browser (requestAnimationFrame) and
    // `spawn_app` does not come back — hence returning `Ok` immediately.
    event_loop.spawn_app(app);
    Ok(())
}

/// Runs an application on **Android**: the native activity supplies the
/// [`AndroidApp`], which is handed to the winit loop. Entry point called from
/// `android_main`.
#[cfg(android)]
pub fn run_android<A: Application>(app: A, android_app: AndroidApp) -> anyhow::Result<()> {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    // A second activity of this process (milestone 763): winit builds one loop per process,
    // and the first activity's still runs. This one hands over to it and finishes, before
    // touching anything the running one uses (see `android_lifecycle`).
    if !android_lifecycle::first_in_process(&android_app) {
        logging::init::<A>();
        android_lifecycle::hand_over(&android_app);
        return Ok(());
    }
    startup::begin();
    // The application's folder, and its preferences, for an application started without
    // `main!` (which records them before the application is made).
    storage::__android_started(&android_app);
    // The renderer's compiled pipelines, kept in the application's cache folder between
    // launches: the next start reads them instead of compiling them again (milestones 685 and
    // 697, #217). The folder milestone 685 used inside `files` is removed.
    if let Some(files) = android_app.internal_data_path() {
        // Where `app_data_dir` points the application (milestone 779).
        data_dir::set_android_files(files.clone());
        let (now, before) = (
            cache_dir::android(&files),
            cache_dir::android_before_697(&files),
        );
        // Not when they are the same folder: the cache would be wiped at every start.
        if before != now {
            let _ = std::fs::remove_dir_all(before);
        }
        frus_gpu::set_pipeline_cache_dir(now);
    }

    // The application's `log` output, and its panics, in logcat under its crate's name
    // (milestone 604).
    logging::init::<A>();

    let ran = (|| -> anyhow::Result<()> {
        let event_loop = winit::event_loop::EventLoop::<A::Message>::with_user_event()
            .with_android_app(android_app.clone())
            .build()?;
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);

        let proxy = event_loop.create_proxy();
        let mut app = App::new(app, proxy);
        // Input bridge (a real InputConnection): composition, swipe, CJK. On failure the
        // shell falls back to key mode (TYPE_NULL).
        android_ime::install(&android_app);
        // The intents that open the application again, handed to it while it runs (milestone
        // 801): a link, a share, a sign-in's redirect.
        android_link::listen(&android_app);
        // Keep the activity handle around to query the system insets.
        app.set_android_app(android_app);
        event_loop.run_app(&mut app)?;
        Ok(())
    })();

    // The loop ends when the activity is destroyed (milestone 755: see `android_lifecycle`).
    // Android would keep the **process** cached for the next launch, but winit allows only
    // one `EventLoop` per process: a new activity in this process could not run. So the
    // process ends here, while `onDestroy` still waits for this function: the system keeps
    // what the activity saved, and the next launch starts a new process from it. A loop that
    // failed ends it too (milestone 763): a process left behind would take the next activity
    // and could not run it.
    let code = match ran {
        Ok(()) => 0,
        Err(err) => {
            log::error!("frus (android) stopped: {err:#}");
            1
        }
    };
    // A background job running in this process (milestone 828) is given a moment to finish;
    // one cut short is run again by the scheduler.
    headless::wait_for_running(std::time::Duration::from_secs(2));
    log::info!("the activity is gone: the process ends");
    // Without the C++ libraries' own goodbyes, which `exit` would run on this thread while the
    // others go on: a web view was drawing when the graphics driver took its state apart, and the
    // system called it a crash (milestone 1069).
    // SAFETY: it only ends the process.
    unsafe { libc::_exit(code) }
}

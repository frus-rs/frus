// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus` — the framework's **facade**: a **single dependency** (`frus`) is all an
//! application needs. It re-exports the framework layer (`frus-shell`) and the widgets
//! (`frus-widgets`), plus the **single entry point** [`main!`].
//!
//! ```ignore
//! use frus::{Application, Command, Widget, Theme, button, column};
//!
//! #[derive(Default)]
//! struct App { count: i32 }
//! # #[derive(Clone)] enum Msg { Inc }
//! impl Application for App {
//!     type Message = Msg;
//!     fn update(&mut self, _m: Msg) -> Command<Msg> { Command::none() }
//!     fn view(&self, _t: &Theme) -> Box<dyn Widget<Msg>> { todo!() }
//! }
//!
//! // One entry point, for every platform.
//! frus::main!(App::default());
//! ```
//!
//! The thin desktop binary calls the generated `run()`: `fn main() -> frus::anyhow::Result<()>
//! { my_app::run() }`. On the web, the application keeps a `wasm-bindgen` dependency (targeted
//! at `wasm32`), which the generated `#[wasm_bindgen(start)]` entry point needs.

#![deny(missing_docs)]

// The README's example is compiled by `cargo test --doc`, so it cannot rot.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

// So are the guide's (`docs/guide`): every example in it is a complete program.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/layout.md")]
pub struct GuideLayout;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/style.md")]
pub struct GuideStyle;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/input.md")]
pub struct GuideInput;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/lists.md")]
pub struct GuideLists;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/navigation.md")]
pub struct GuideNavigation;
#[cfg(all(doctest, feature = "net", feature = "json"))]
#[doc = include_str!("../../../docs/guide/network.md")]
pub struct GuideNetwork;
#[cfg(all(doctest, feature = "net", feature = "sqlite", feature = "auth"))]
#[doc = include_str!("../../../docs/guide/data.md")]
pub struct GuideData;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/animation.md")]
pub struct GuideAnimation;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/shaders.md")]
pub struct GuideShaders;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/native-views.md")]
pub struct GuideNativeViews;
#[cfg(all(doctest, feature = "webview"))]
#[doc = include_str!("../../../docs/guide/webview.md")]
pub struct GuideWebView;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/build-variants.md")]
pub struct GuideBuildVariants;
#[cfg(all(doctest, feature = "testing"))]
#[doc = include_str!("../../../docs/guide/testing.md")]
pub struct GuideTesting;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/textures.md")]
pub struct GuideTextures;
#[cfg(all(doctest, feature = "video-recording", feature = "scanner"))]
#[doc = include_str!("../../../docs/guide/camera.md")]
pub struct GuideCamera;
#[cfg(all(doctest, feature = "video-reduction"))]
#[doc = include_str!("../../../docs/guide/video.md")]
pub struct GuideVideo;
#[cfg(all(doctest, feature = "audio"))]
#[doc = include_str!("../../../docs/guide/audio.md")]
pub struct GuideAudio;
#[cfg(all(doctest, feature = "purchases"))]
#[doc = include_str!("../../../docs/guide/purchases.md")]
pub struct GuidePurchases;
#[cfg(all(
    doctest,
    feature = "file-dialogs",
    feature = "file-picker",
    feature = "notifications",
    feature = "tray",
    feature = "taskbar",
    feature = "global-shortcuts",
    feature = "secure-store",
    feature = "passkeys",
    feature = "ble",
    feature = "attestation"
))]
#[doc = include_str!("../../../docs/guide/platform.md")]
pub struct GuidePlatform;

#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/text.md")]
pub struct GuideText;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/localization.md")]
pub struct GuideLocalization;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/accessibility.md")]
pub struct GuideAccessibility;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/screen.md")]
pub struct GuideScreen;

#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/components.md")]
pub struct GuideComponents;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/managing-state.md")]
pub struct GuideManagingState;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/running.md")]
pub struct GuideRunning;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/web.md")]
pub struct GuideWeb;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/mobile.md")]
pub struct GuideMobile;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/plugins.md")]
pub struct GuidePlugins;
#[cfg(doctest)]
#[doc = include_str!("../../../docs/guide/hardening.md")]
pub struct GuideHardening;

// Widgets, theming, layout, and the DSL (`row!` / `column!`) — all of `frus-widgets`.
pub use frus_widgets::*;

// Framework layer: the [`Application`] trait and its companions (effects, subscriptions,
// lifecycle).
pub use frus_shell::{
    app_data_dir, app_lifecycle, AppIcon, Application, Command, FrusApp, GlobalShortcut, Lifecycle,
    RemoteData, Subscription, Taskbar, TaskbarProgress, Tray, Window, WindowKind,
    DECORATIVE_FRAME_RATE,
};

// Headless entry points and the jobs that run them with no window (milestone 828).
pub use frus_shell::{
    cancel_job, is_job_scheduled, run_headless, schedule_job, BackgroundJob, HeadlessContext,
    HeadlessEntry, JobError, JobNotification, MIN_JOB_PERIOD,
};

// Named by the guide's web and phone pages (milestone 819): how the address bar writes a
// location, and turning a link into a location.
pub use frus_shell::{link_among, location_of_link, LocationStrategy};

// Utility re-exports for the thin binary and for the entry-point macro (so the application
// does not have to declare `anyhow` / `log` itself).
pub use frus_shell::anyhow;

/// **Messages for the developer**: `frus::log::info!`, `warn!`, `error!`, `debug!`.
///
/// They reach the console with nothing to set up: the terminal on desktop, logcat on Android
/// (tagged with the application's crate name), the browser's console on the web. From `info`
/// up by default, and from `debug` up for the application's own crate in a debug build. On
/// desktop, `RUST_LOG` decides over that default.
///
/// ```
/// frus::log::info!("signed in as {}", "ada");
/// frus::log::warn!("the cache is {}% full", 93);
/// ```
pub use frus_shell::log;

// Macros: a glob (`frus_widgets::*`) does **not** re-export `#[macro_export]` macros, so we
// name them explicitly — hence `frus::main!`, `frus::column!`, `frus::row!`.
/// A value given at build time: `frus run --define API_URL=https://dev.example.com`, read with
/// `frus::define!("API_URL")` (milestone 790).
///
/// ```
/// const API_URL: &str = frus::define!("API_URL", "https://example.com");
/// # let _ = API_URL;
/// ```
pub use frus_shell::define;
pub use frus_shell::main;
/// What was built: the mode (`--debug`, `--profile`, `--release`), the flavor (`--flavor`) and
/// the version (`--build-name`, `--build-number`), milestone 790.
///
/// ```
/// if frus::build_mode() == frus::BuildMode::Release {
///     frus::log::info!("{:?} {:?}", frus::flavor(), frus::app_version());
/// }
/// ```
pub use frus_shell::{app_version, build_mode, flavor, AppVersion, BuildMode};
pub use frus_widgets::{asset, column, row};

/// Registering the application's own faces, and naming the families text resolves
/// to. An application that ships its own can drop the bundled ones through the
/// `bundled-*` features — see the "Shipping" section of the getting-started guide.
pub mod fonts {
    pub use frus_text::{add_font, include_font, set_default_family, set_monospace_family};
}

/// The application's own words, from Fluent files (feature `l10n`): [`l10n::messages!`] reads
/// them when the application compiles and writes one function per message, its arguments
/// typed; [`l10n::Localizer`] looks them up by key. See the languages guide.
#[cfg(feature = "l10n")]
pub mod l10n {
    pub use frus_l10n::*;
    pub use frus_l10n::{args, messages};
}

// External textures (milestone 793): `textures()`, `Texture` and `ExternalTexture` come with
// the widgets; the platform surface a decoder or camera draws into is the shell's.
pub use frus_shell::{FrameObserver, SurfaceFormat, SurfaceFrame, TextureSurface};

// The system's file dialogs (feature `file-dialogs`, desktop only): `FileDialog`.
#[cfg(all(
    feature = "file-dialogs",
    not(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))
))]
pub use frus_shell::FileDialog;

/// **Picking files and photos on every platform** (feature `file-picker`, milestone 907): a
/// [`FilePicker`] shows the system's picker (the document or photo picker on Android, a file
/// input on the web, the open dialog on the desktops) and answers [`PickedFile`]s to read.
///
/// ```no_run
/// # async fn f() -> Result<(), Box<dyn std::error::Error>> {
/// for photo in frus::FilePicker::new().images().pick().await? {
///     let bytes = photo.read().await?;
/// }
/// # Ok(())
/// # }
/// ```
#[cfg(feature = "file-picker")]
pub use frus_shell::{FileKind, FilePicker, PickError, PickedFile};

/// **frus's own wgpu**: the version the renderer draws with, for a [`GpuPass`]. An application
/// uses `frus::wgpu` rather than depending on `wgpu` itself, so the two never disagree.
pub use frus_shell::wgpu;
/// **Drawing on the GPU yourself** (milestone 792): a [`GpuPass`] box is given frus's device,
/// queue and a picture to draw into, then composited with the widgets around it.
pub use frus_shell::{
    texture_compression, GpuCallback, GpuPass, GpuPassContext, PassState, PassTargets,
    TextureCompression, GPU_PASS_DEPTH_FORMAT, GPU_PASS_FORMAT,
};

/// A page driven by a test, with no window (feature `testing`).
#[cfg(feature = "testing")]
pub use frus_shell::Tester;

// The system's notifications (feature `notifications`, desktop, Android and the Web):
// `SystemNotification`.
#[cfg(all(windows, feature = "notifications"))]
#[doc(hidden)]
pub use frus_shell::__notification_clicks;
#[cfg(all(feature = "notifications", not(target_os = "ios")))]
pub use frus_shell::{NotificationError, NotificationResponse, SystemNotification};

// Secrets kept by the system (feature `secure-store`, milestone 776): `secure_store()`. The
// preferences, `prefs()`, come with the widgets.
/// **The build's defines, typed** (milestone 964): `#[frus::env] struct Env { api_url: &'static
/// str, retries: u16 }` reads each field from `frus run --define KEY=VALUE` (a flavor's
/// `defines`, `--define-from-file`), checks it at compile time, and gives `Env::get()` and
/// constants (`Env::RETRIES`). `#[obfuscate]` on a text field stores it encrypted, so `strings`
/// on the binary does not find it: obfuscation, not secrecy. See the build variants guide.
pub use frus_macros::env;
/// **A plugin declared once** (milestone 864): `#[frus::plugin] pub trait BatteryApi { async fn
/// battery() -> Battery; #[event] fn battery_changes() -> Battery; }` writes the functions an
/// application calls (`battery()`, an `Invoke<Battery>`; `battery_changes()`, an
/// `Events<Battery>`), the `PLUGIN` static, and the trait a side written in Rust implements.
/// `frus plugins stubs` writes the Java, Swift and TypeScript sides' typed base from the same
/// declaration.
pub use frus_macros::plugin;
/// **Hardening a build against passive inspection** (milestone 876): `frus::obfuscated!("…")`
/// hides a string literal from `strings`, `grep` and unzip by encrypting it at compile time and
/// decrypting it once at first use (evaluating to a `&'static str`); `#[frus::obfuscate_strings]`
/// does the same for every literal in a module, function or `impl`, with `frus::plain!` to keep
/// one visible. It is obfuscation, not secrecy — the key is in the binary, so a debugger or a
/// proxy still recovers the value; keep real secrets on a server. See the hardening guide.
pub use frus_macros::{obfuscate_strings, obfuscated};

/// **A file of the application, compiled into it** (milestone 968):
/// `frus::embed_asset!("assets/logo.png")` is its bytes, a `&'static [u8]` for `Image::memory`,
/// `SvgPicture::memory`, `Lottie::memory` or `VideoPlayerController::asset`, the path taken
/// from the crate's root; `embed_asset!("…", obfuscate)` stores it encrypted and decrypts it on
/// first use. Obfuscation, not secrecy. See the hardening guide.
pub use frus_macros::embed_asset;

/// Keeps a single string literal visible inside an `#[obfuscate_strings]` scope — the opt-out.
///
/// `#[frus::obfuscate_strings]` leaves the body of every macro untouched, so wrapping a literal
/// in `frus::plain!` hands back exactly that literal, un-obfuscated. Use it for a value that must
/// stay a plain literal: a `format!` template, a constant, a key another tool reads from the
/// binary on purpose.
///
/// ```
/// assert_eq!(frus::plain!("https"), "https");
/// ```
#[macro_export]
macro_rules! plain {
    ($literal:literal) => {
        $literal
    };
}
/// **Key attestation** (feature `attestation`, milestone 943): `frus::attestation::DeviceKey`
/// makes a signing key in the device's secure hardware with the server's challenge sealed into
/// its certificate, answers the chain for the server to check, then signs requests with it.
///
/// ```no_run
/// # async fn f(challenge: Vec<u8>) -> Result<(), frus::attestation::AttestationError> {
/// let key = frus::attestation::DeviceKey::new("session");
/// let attested = key.attest(&challenge).await?;
/// let signature = key.sign(b"request").await?;
/// # Ok(()) }
/// ```
#[cfg(feature = "attestation")]
pub use frus_shell::attestation;
/// **Bluetooth Low Energy** (feature `ble`, milestone 940): `frus::ble::scan(filter)` hears
/// the devices around, `frus::ble::connect(&device)` opens one, whose GATT characteristics are
/// then read, written and followed.
///
/// ```no_run
/// use frus::ble::{self, ScanFilter, Uuid};
///
/// # async fn f() -> Result<(), ble::BleError> {
/// let battery = Uuid::from_u16(0x180F);
/// let device = ble::scan(ScanFilter::new().service(battery)).next().await?;
/// let peripheral = ble::connect(&device.device).await?;
/// let level = peripheral.read(battery, Uuid::from_u16(0x2A19)).await?;
/// println!("{}%", level.first().copied().unwrap_or(0));
/// # Ok(()) }
/// ```
#[cfg(feature = "ble")]
pub use frus_shell::ble;
/// **Adding an event to the calendar** (milestone 936): `frus::calendar::add_event(&event)`
/// opens the calendar's event editor on Android and an `.ics` file elsewhere;
/// `Event::to_ics()` gives the iCalendar text.
///
/// ```no_run
/// use std::time::{Duration, SystemTime};
/// use frus::calendar::{add_event, Event};
///
/// let start = SystemTime::now() + Duration::from_secs(3600);
/// let _ = add_event(&Event::new("Call Ada", start, start + Duration::from_secs(900)));
/// ```
pub use frus_shell::calendar;
/// **Picking a contact** (milestone 935): `frus::contacts::pick(&[Field::Phone])` opens the
/// system's contact picker and answers what the user picked; no permission is needed.
///
/// ```no_run
/// # async fn f() -> Result<(), frus::contacts::ContactsError> {
/// use frus::contacts::Field;
/// if let Some(contact) = frus::contacts::pick(&[Field::Name, Field::Phone]).await? {
///     println!("{:?}", contact.phones);
/// }
/// # Ok(()) }
/// ```
pub use frus_shell::contacts;
/// **Game controllers** (milestone 933): `frus::gamepad::watch()` for their events,
/// `gamepads()` and `state(id)` for a game that reads its input once a frame.
///
/// ```no_run
/// use frus::gamepad::{self, Button};
///
/// for pad in gamepad::gamepads() {
///     let jump = gamepad::state(pad.id).is_some_and(|s| s.pressed(Button::South));
///     # let _ = jump;
/// }
/// ```
pub use frus_shell::gamepad;
/// **Where the device is** (milestone 896): `frus::geolocation::current_position()` once, or
/// `watch_position()` as it changes. Ask for [`Permission::Location`] first.
pub use frus_shell::geolocation;
/// **Haptic feedback** (milestone 777): `frus::haptics::light()`, `medium()`, `heavy()`,
/// `selection()`, `success()`, `warning()`, `error()` and `vibrate(duration)`.
///
/// ```no_run
/// let _ = frus::haptics::success();
/// ```
pub use frus_shell::haptics;
/// **Local authentication** (milestone 900): the system's check that the device's owner is
/// there, a fingerprint, a face or the screen lock, before something sensitive.
///
/// ```no_run
/// # async fn f() {
/// if frus::local_auth::authenticate("Show your saved cards").await.is_ok() { /* … */ }
/// # }
/// ```
pub use frus_shell::local_auth;
/// **NFC tags** (milestone 934): `frus::nfc::scan()` to read the tags held to the device,
/// `write(&message)` to write an NDEF message to the next one, `availability()`.
///
/// ```no_run
/// # async fn f() -> Result<(), frus::nfc::NfcError> {
/// let tag = frus::nfc::scan().next().await?;
/// println!("{}", tag.id_hex());
/// # Ok(()) }
/// ```
pub use frus_shell::nfc;
/// **Passkeys** (feature `passkeys`, milestone 938): `frus::passkeys::create(options)` and
/// `frus::passkeys::get(options)` take the WebAuthn options' JSON a server makes and answer
/// the JSON it checks, through the system's own sheet.
///
/// ```no_run
/// # async fn f(options: String) -> Result<(), frus::passkeys::PasskeyError> {
/// let response = frus::passkeys::get(&options).await?;
/// println!("{response}");
/// # Ok(()) }
/// ```
#[cfg(feature = "passkeys")]
pub use frus_shell::passkeys;
/// **Calling the platform yourself** (milestone 839): `frus::platform::android::with_env` and
/// `JavaProxy` on Android, `frus::platform::web::window()` on the web, and
/// [`platform::channel`] to bring what a system callback learned to the interface's thread.
pub use frus_shell::platform;
/// **Plugins** (milestone 863): named, typed calls between Rust and a plugin's native side
/// (Kotlin or Java, Swift, JavaScript, Rust or C), and its event streams, on every platform:
/// `PLUGIN.invoke("level", &()).await`, `PLUGIN.events("changed")`.
pub use frus_shell::plugin;
/// **Printing** (milestone 937): `frus::printing::print_pdf(name, &pdf)` opens the system's
/// print dialog for a PDF document and answers whether it was sent or cancelled.
///
/// ```no_run
/// # async fn f(pdf: Vec<u8>) -> Result<(), frus::printing::PrintError> {
/// let outcome = frus::printing::print_pdf("Invoice 2041", &pdf).await?;
/// println!("{outcome:?}");
/// # Ok(()) }
/// ```
pub use frus_shell::printing;
/// **The motion sensors** (milestone 901): the accelerometer, the gyroscope, the magnetometer
/// and the barometer, read as they report.
///
/// ```no_run
/// # async fn f() {
/// let mut watch = frus::sensors::watch(frus::sensors::Sensor::Gyroscope);
/// if let Ok(turn) = watch.next().await { let _ = turn.z; }
/// # }
/// ```
pub use frus_shell::sensors;
/// **Codes that arrive by SMS** (feature `sms-code`, milestones 1022 and 1023): a field with
/// the one-time-code hint is filled by itself with the code of the SMS the person agrees to
/// share, and `frus::sms_code::consent`, `retrieve`, `token` and `app_token` hand the
/// application the message itself. The feature `sms-token` is the part that needs no Google
/// Play services.
///
/// ```no_run
/// # async fn f() -> Result<(), frus::sms_code::SmsCodeError> {
/// let message = frus::sms_code::consent(None).await?;
/// println!("{:?}", message.code());
/// # Ok(()) }
/// ```
#[cfg(feature = "sms-token")]
pub use frus_shell::sms_code;
/// **Showing and hiding the system bars** (milestone 898):
/// `frus::system_chrome::set_enabled_system_ui_mode(SystemUiMode::ImmersiveSticky)` for a game
/// or a video played full screen, `SystemUiMode::EdgeToEdge` to bring the bars back.
pub use frus_shell::system_chrome;
pub use frus_shell::HapticsError;
#[cfg(feature = "secure-store")]
pub use frus_shell::{secure_store, SecureStore, SecureStoreError};

/// **The camera** (feature `camera`, milestone 798): the cameras of the device, a controller
/// for the preview, pictures, frames, flash, zoom and focus, and the [`CameraPreview`] widget.
#[cfg(feature = "camera")]
pub use frus_shell::{
    available_cameras, CameraController, CameraDescription, CameraError, CameraImage,
    CameraImageFormat, CameraLensDirection, CameraPlane, CameraPreview, FlashMode, Picture,
    ResolutionPreset,
};
/// **Reading QR codes and barcodes** (feature `scanner`, milestone 798): the [`Scanner`] widget
/// and its [`ScannerController`].
#[cfg(feature = "scanner")]
pub use frus_shell::{
    decode_luma, Barcode, BarcodeCapture, BarcodeFormat, DetectionSpeed, Scanner,
    ScannerController, ScannerState,
};
/// **Recording videos from the camera** (feature `video-recording`, milestone 1035): what
/// `CameraController::start_video_recording_with` takes, and what `stop_video_recording` gives.
#[cfg(feature = "video-recording")]
pub use frus_shell::{VideoRecordConfig, VideoRecording};

/// Asking the person for the camera, the microphone, the location, notifications
/// (milestone 730).
pub use frus_shell::{open_permission_settings, Permission, PermissionStatus};

/// Opening an address in the system's handler — the browser, the mail application, the
/// dialer — and sharing through the system's share sheet (milestone 775).
pub use frus_shell::{open_url, share, OpenUrlError, Share, ShareError, ShareOutcome};

/// What another application shares into this one, from the system's share sheet (milestone
/// 801): handed to [`Application::on_share`] or to [`FrusApp::on_share`].
pub use frus_shell::SharedContent;

/// A notification of an earlier run that the person clicked (milestone 1059): handed to
/// [`Application::on_notification`] or to [`FrusApp::on_notification`].
pub use frus_shell::NotificationClick;

/// Native views inside the page (milestones 794, 802): a plugin registers the factory that
/// makes its views — a Java class on Android, a Rust function on Windows and the web — and the
/// application embeds them with [`PlatformView`].
pub use frus_shell::{
    register_android_view_factory, register_platform_view_factory, NativeView, PlatformViewChannel,
    PlatformViewContext, PlatformViewError,
};

// Cross-platform HTTP (feature `net`): the `frus::fetch(url).await` shorthand and the
// `frus::Request` builder (method / headers / body / timeout) — see [`frus::net`].
#[cfg(feature = "net")]
pub use frus_shell::{
    fetch, fetch_bytes, net, FetchError, Method, Request, Response, MAX_RESPONSE_BYTES,
};

// **Dio**, the HTTP client (feature `net`; JSON with `json`, milestone 872): a base address,
// headers, query parameters and timeouts shared by every request, per-request options,
// typed responses, errors that say what kind they are, and a swappable engine. See the
// module's own documentation.
#[cfg(feature = "net")]
pub use frus_shell::dio;

// **A picture made smaller before it is sent** (feature `images`, milestone 1043).
#[cfg(feature = "images")]
pub use frus_shell::{ImageReduction, ImageReductionError, ReducedImage};

// **A connection that stays open** (feature `net`, milestone 1042): text and bytes both ways,
// the same on the desktop, on Android, on iOS and in a browser.
#[cfg(feature = "net")]
pub use frus_shell::{
    WebSocket, WebSocketClose, WebSocketError, WebSocketMessage, WebSocketOptions,
};

#[cfg(all(feature = "net", not(target_arch = "wasm32")))]
pub use frus_shell::DEFAULT_DISK_CACHE_BYTES;
/// **The cache of network images** (feature `net`, milestone 795): `frus::image_cache()`
/// clears, sizes and measures what `Image::network` keeps in memory and on disk.
///
/// ```no_run
/// frus::image_cache().clear();
/// ```
#[cfg(feature = "net")]
pub use frus_shell::{image_cache, ImageCache};

/// **A SQLite database** in the application's data folder (feature `sqlite`, milestone 795):
/// versioned migrations, typed parameters and rows, transactions, every call off the
/// interface's thread.
///
/// ```no_run
/// # async fn run() -> Result<(), frus::DatabaseError> {
/// let db = frus::database("notes.db")
///     .migrations(&["CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL)"])
///     .open()
///     .await?;
/// db.insert("INSERT INTO notes (body) VALUES (?1)", frus::params!["milk"]).await?;
/// # Ok(()) }
/// ```
#[cfg(feature = "sqlite")]
pub use frus_shell::{database, params, Database, DatabaseBuilder, DatabaseError};

/// **Audio playback** (feature `audio`, milestone 902): an [`AudioPlayer`] plays a sound from
/// the application's bytes, a file or the network with the platform's media player. Android,
/// Windows and the Web; elsewhere it answers [`AudioError::Unsupported`](VideoError::Unsupported).
///
/// ```no_run
/// let note = frus::AudioPlayer::file("voice-note.m4a");
/// note.play();
/// ```
#[cfg(feature = "audio")]
pub use frus_shell::{AudioError, AudioPlayer, AudioPlayerValue};
/// **Recording from the microphone** (feature `audio`, milestone 903): an [`AudioRecorder`]
/// records AAC into an `.m4a` file (on the web, the browser's format, in memory), to keep, send
/// or play back. Android, Windows and the Web; elsewhere [`RecordError::Unsupported`].
///
/// ```no_run
/// # async fn f() -> Result<(), frus::RecordError> {
/// let recorder = frus::AudioRecorder::new();
/// recorder.start(frus::app_data_dir().unwrap().join("note.m4a")).await?;
/// let note = recorder.stop().await?;
/// note.player().play();
/// # Ok(()) }
/// ```
#[cfg(feature = "audio")]
pub use frus_shell::{AudioRecorder, RecordConfig, RecordError, Recording};

/// **Video playback** (feature `video`, milestone 797): a [`VideoPlayerController`] plays a
/// clip from the application's bytes, a file or the network with the platform's player;
/// [`VideoPlayer`] shows it, [`VideoProgressIndicator`] and [`VideoControls`] drive it.
/// Android, Windows and the Web; elsewhere `initialize` answers [`VideoError::Unsupported`].
///
/// ```no_run
/// use frus::{spawn_local, StatelessWidget, VideoControls, VideoPlayer, VideoPlayerController};
///
/// let controller = VideoPlayerController::network_url("https://example.com/clip.mp4");
/// let c = controller.clone();
/// spawn_local(async move {
///     if c.initialize().await.is_ok() {
///         c.play();
///     }
/// });
/// let picture = VideoPlayer::new(&controller).into_widget();
/// let controls = VideoControls::new(&controller).into_widget();
/// # let _ = (picture, controls);
/// ```
#[cfg(feature = "video")]
pub use frus_shell::{
    DataSource, DurationRange, VideoControls, VideoControlsStyle, VideoError, VideoPlayer,
    VideoPlayerController, VideoPlayerValue, VideoProgressColors, VideoProgressIndicator,
};

/// **A still picture out of a video** (features `video` and `images`, milestone 1045): what a
/// list shows of it before it plays, as a JPEG to show, to keep or to send.
#[cfg(all(feature = "video", feature = "images"))]
pub use frus_shell::VideoStill;

/// **A video made smaller before it is sent** (feature `video-reduction`, milestone 1046).
#[cfg(feature = "video-reduction")]
pub use frus_shell::{ReducedVideo, VideoReduction, VideoReductionError};

/// **In-app purchases** (feature `purchases`, milestone 807): [`Purchases`] queries the store's
/// [`Product`]s, buys one, restores what the account owns, and reports each purchase as a
/// [`PurchaseUpdate`] to complete once delivered. Google Play Billing on Android; elsewhere
/// every call answers [`PurchaseError::Unsupported`]. [`FakeStore`] is an in-memory store for
/// tests and for trying the flow without one.
#[cfg(feature = "purchases")]
pub use frus_shell::{
    FakeOutcome, FakeStore, Product, ProductKind, ProductsResponse, PurchaseError, PurchaseStatus,
    PurchaseSubscription, PurchaseUpdate, Purchases,
};

#[cfg(all(feature = "auth", feature = "secure-store"))]
pub use frus_shell::stored_refresh_token;
/// **Signing in through the system's browser** (feature `auth`, milestone 795): OAuth 2 and
/// OpenID Connect, the authorization code with PKCE.
///
/// ```no_run
/// # async fn run() -> Result<(), frus::AuthError> {
/// let tokens = frus::auth_session(
///     frus::AuthRequest::new("https://id.example/authorize", "client", "http://127.0.0.1/cb")
///         .token_url("https://id.example/token")
///         .scope("openid"),
/// )
/// .await?;
/// # let _ = tokens; Ok(()) }
/// ```
#[cfg(feature = "auth")]
pub use frus_shell::{auth_session, AuthError, AuthRequest, AuthTokens, DEFAULT_AUTH_TIMEOUT};

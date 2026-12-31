# The system around the application

An application lives among others: it opens the files the person picks, tells them something
when they are looking elsewhere, sits in the tray, answers a shortcut pressed in another
window. frus reaches each of these through the system's own — the dialogs, notifications and
icons the person already knows — behind one API on every platform that has them.

Most are optional features, so an application that does not use them does not carry them:

```toml
[dependencies]
frus = { version = "0.9", features = ["file-dialogs", "file-picker", "notifications", "tray", "taskbar", "global-shortcuts", "secure-store"] }
```

| Service | Feature | Desktop | Android | Web |
| --- | --- | --- | --- | --- |
| [File dialogs](#picking-a-file) | `file-dialogs` | ✓ | — | — |
| [Files and photos, everywhere](#files-and-photos-on-every-platform) | `file-picker` | ✓ | ✓ | ✓ |
| [Files dropped on the window](#files-dropped-on-the-window) | — | ✓ | — | — |
| [Notifications](#notifications) | `notifications` | ✓ | ✓ | ✓ |
| [Tray icon](#the-tray) | `tray` | ✓ | — | — |
| [Taskbar badge and progress](#the-taskbar-badge-and-progress) | `taskbar` | ✓ | — | — |
| [Global shortcuts](#global-shortcuts) | `global-shortcuts` | ✓ | — | — |
| [The application's icon](#the-applications-icon) | — | ✓ | ✓ | ✓ |
| [The window: size, memory, menu bar](#the-window) | — | ✓ | — | — |
| [One instance at a time](#one-instance-at-a-time) | — | ✓ | — | — |
| [Permissions](#permissions) | — | ✓ | ✓ | ✓ |
| [Preferences](#preferences) | — | ✓ | ✓ | ✓ |
| [Secrets](#secrets) | `secure-store` | ✓ | ✓ | — |
| [Haptic feedback](#haptic-feedback) | — | — | ✓ | ✓ |
| [Which network](#which-network) | — | ✓ | ✓ | ✓ |

## Picking a file

`FileDialog` describes the system's dialog — a title, filters, a starting folder — and
`pick_file`, `pick_files`, `pick_folder` and `save_file` show it. They **wait** for the person,
so they run off the interface's thread: `host::spawn(work, then)` runs the dialog on another
thread and hands its answer to `then` on the interface's.

```rust
use std::path::PathBuf;

use frus::{component, host, Button, Column, FileDialog, Text, Widget};

fn open_picture() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let picked = cx.use_state(|| None::<PathBuf>);
        let store = picked.clone();
        let open = Button::new("Open a picture").on_press(move || {
            let store = store.clone();
            host::spawn(
                || {
                    FileDialog::new()
                        .title("Open a picture")
                        .filter("Images", &["png", "jpg", "jpeg"])
                        .pick_file()
                },
                move |path| store.set(path),
            );
        });
        let shown = match picked.get() {
            Some(path) => path.display().to_string(),
            None => "Nothing open".to_string(),
        };
        Box::new(Column::new().spacing(12.0).child(open).child(Text::new(shown)))
    }))
}
```

Asked for on the interface's thread, a dialog is refused — it answers as if cancelled and logs
where to call it from — because showing it there would stop every frame until it closed.

## Files and photos on every platform

`FilePicker` asks for files with each platform's own picker and is `async`, so it works the same
on a phone, in a page and on a desktop. `pick()` answers the files chosen, none when the person
cancelled; each `PickedFile` has a `name()`, a `size()`, a `mime_type()`, and `read()` for its
bytes:

```rust
use frus::{component, Button, Column, FilePicker, Text, Widget};

fn choose_avatar() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let shown = cx.use_state(|| String::from("No picture yet"));
        let store = shown.clone();
        let choose = cx.async_callback(move || {
            let store = store.clone();
            async move {
                let Ok(files) = FilePicker::new().images().pick().await else {
                    return;
                };
                if let Some(photo) = files.first() {
                    let size = photo.read().await.map(|b| b.len()).unwrap_or(0);
                    store.set(format!("{} ({size} bytes)", photo.name()));
                }
            }
        });
        Box::new(
            Column::new()
                .spacing(12.0)
                .child(Button::new("Choose a picture").on_press(choose))
                .child(Text::new(shown.get())),
        )
    }))
}
```

`images()`, `videos()` and `media()` offer pictures, videos or both; `extensions(&["pdf"])`
narrows any file to those types; `multiple()` lets the person choose several. `save_to(path)`
copies a file into the application's own folders without holding it in memory, as an
application keeps what it was given.

| Platform | The picker | A file is |
| --- | --- | --- |
| Android | The document picker; for pictures and videos from Android 13, the photo picker. No permission: the person's choice is the permission. | A `content://` address (`uri()`), read through the system. |
| Web | The browser's, through a file input (on a phone, its camera and gallery choices too). | The browser's file. `save_to` has nowhere to write. |
| Windows, macOS, Linux | The open dialog above, shown from a thread made for waiting. | A path (`path()`). |

## Files dropped on the window

A `DragTarget` with `on_files` takes the files dragged onto the window from the system's file
manager, and lights up while they are held over it:

```rust
use std::path::PathBuf;

use frus::{component, Container, DragTarget, Text, Widget};

fn attachments() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let files = cx.use_state(Vec::<PathBuf>::new);
        let add = files.clone();
        Box::new(
            DragTarget::new(
                Container::new()
                    .padding(24.0)
                    .child(Text::new(format!("{} files — drop more here", files.get().len()))),
            )
            .on_files(move |paths: Vec<PathBuf>| add.update(|all| all.extend(paths)))
            .accepts_files(|paths| paths.iter().all(|p| p.extension().is_some_and(|e| e == "pdf"))),
        )
    }))
}
```

## Notifications

`SystemNotification` is a message the system shows outside the window — a toast on Windows,
the notification centre on macOS, the desktop's server on Linux, the shade on Android, the
browser's on the web — with buttons and a picture where the system allows them. `show_async`
waits for what the person does without blocking, on every platform, so an `async` handler
says it in order:

```rust
use frus::{component, Button, NotificationResponse, SystemNotification, Widget};

fn reminder() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let remind = cx.async_callback(|| async {
            let answer = SystemNotification::new("Water the plants")
                .body("Due today")
                .button("done", "Done")
                .button("snooze", "Later")
                .show_async()
                .await;
            match answer {
                Ok(NotificationResponse::Button(id)) if id == "snooze" => { /* ask again later */ }
                Ok(_) => {}
                Err(error) => frus::log::warn!("no notification: {error}"),
            }
        });
        Box::new(Button::new("Remind me").on_press(remind))
    }))
}
```

The answer may take a while. On Android and on Windows a notification that left the screen waits in the
shade or the notification centre, and `show_async` waits with it, so do not put after it what must
happen at once.

If the application was closed meanwhile, nobody waits any more. On Windows and Android a click opens it
again and says which notification it was, by the `data` you gave it:

```rust
use frus::{text, FrusApp, SystemNotification};

async fn remind() {
    let reminder = SystemNotification::new("Water the plants").data("task/42").button("done", "Done");
    let _ = reminder.show_async().await;
}

fn app() -> FrusApp {
    FrusApp::from_fn(|_| Box::new(text("Tasks"))).on_notification(|click| {
        // click.data: "task/42". click.button: Some("done"), or None for the notification itself.
        frus::log::info!("{} {:?}", click.data, click.button);
    })
}
```

Its buttons then differ. Windows opens the application for each of them. Android opens it only for an
`opening_button("reply", "Reply")`, which brings the window forward everywhere. For the others it runs the
entry point `notification`, with no window, for some ten seconds:

```rust
use frus::{text, FrusApp, HeadlessContext};

fn on_button(cx: &HeadlessContext) -> frus::anyhow::Result<()> {
    if let Some(click) = cx.notification() {
        cx.prefs().set("last-done", click.data)?;
    }
    Ok(())
}

fn app() -> FrusApp {
    FrusApp::from_fn(|_| Box::new(text("Tasks")))
}

frus::main!(app(), headless: { "notification" => on_button });
```

Without that entry point, or if it answers an error, the press waits for the next start, and goes to
`on_notification`. This needs a package made by `frus build` or `frus run`.

Android gathers several notifications under one heading. A tap on it takes them all away and opens the
application, and `click.gathered` then lists the `data` of each, with `click.data` empty.

Give a key to notifications of which only the last matters, such as those of one conversation. It replaces the
one before, even one shown before the application was closed, and `dismiss` takes it away once the person has
read the message in the application:

```rust
use frus::SystemNotification;

async fn message(text: &str) {
    let _ = SystemNotification::new("Ana").body(text).key("chat/42").show_async().await;
}

fn conversation_read() {
    if let Err(error) = SystemNotification::dismiss("chat/42") {
        frus::log::warn!("still shown: {error}");
    }
}
```

A headless entry point does the same with `JobNotification::key` and `cx.dismiss("chat/42")`. macOS keeps every
notification until the person takes it away, and `dismiss` answers an error there. A browser takes away only
those the open page showed.

Another Android application can open yours with a `data` of its choice: check it as you would check a link.

On Android 13 and later the person must allow notifications, and the application's manifest
must ask for `android.permission.POST_NOTIFICATIONS`. A browser asks for permission the first
time, and some only after a click — show the first notification from a press.

## The tray

An application describes its tray icon from its state, like its title: what the menu holds,
and whether closing the window keeps the application running there. `show_item` and
`quit_item` are the two entries every tray menu has, with nothing to write:

```rust
use frus::{text, Callback, FrusApp, Tray};

fn app() -> FrusApp {
    FrusApp::from_fn(|_| Box::new(text("Tasks")))
        .title("Tasks")
        .tray(|| {
            Tray::new("Tasks")
                .item("New task", Callback::new(|| frus::log::info!("new task")))
                .separator()
                .show_item("Open Tasks")
                .quit_item("Quit")
                .keep_running()
        })
}
```

## The taskbar badge and progress

A count on the taskbar button or the Dock icon, and the progress of something long, seen from
any other window. Also described from the state; the shell changes the system's button only
when the description changes:

```rust
use frus::{text, FrusApp, Taskbar};

fn app(unread: u32, export: Option<f32>) -> FrusApp {
    FrusApp::from_fn(|_| Box::new(text("Mail")))
        .taskbar(move || match export {
            Some(done) => Taskbar::new().count(unread).progress(done),
            None => Taskbar::new().count(unread),
        })
}
```

## Global shortcuts

A key combination that reaches the application whatever window has the keyboard — a quick-add,
a push-to-talk. `Primary` is `Cmd` on macOS and `Ctrl` elsewhere:

```rust
use frus::{text, Callback, FrusApp, GlobalShortcut};

fn app() -> FrusApp {
    FrusApp::from_fn(|_| Box::new(text("Notes")))
        .global_shortcuts(|| {
            vec![
                GlobalShortcut::new("Primary+Shift+Space", Callback::new(|| frus::log::info!("quick add"))),
                GlobalShortcut::show_window("Primary+Alt+N"),
            ]
        })
}
```

A combination another application holds cannot be taken: the system refuses it, the log says
which, and the application keeps its other shortcuts. A bare key, or `Shift` and a key, is
refused too — it would take typing away from every other application. Windows, macOS and
Linux under X11; Wayland lets no application take a combination for itself.

## The application's icon

Every frus application has the frus logo until it names its own, in the title bar, the taskbar
and Alt+Tab on the desktop. `AppIcon::from_png` takes the application's, and `AppIcon::none()`
leaves the system's default:

```rust
use frus::{text, AppIcon, FrusApp};

static ICON: &[u8] = &[]; // `include_bytes!("../assets/icon.png")` in an application

fn app() -> FrusApp {
    FrusApp::from_fn(|_| Box::new(text("Tides"))).icon(AppIcon::from_png(ICON))
}
```

On Android the launcher's icon comes from the package's resources, and on the web from the
page's `<link rel="icon">`; the [getting-started page](../getting-started.md#the-applications-icon)
says where each one goes.

## Permissions

The camera, the microphone, the location, notifications, Bluetooth, the contacts, the calendar,
the photos, the physical activity, the location in the background and the body sensors are the
person's to give (`Permission::ALL` lists them). `Permission` says where one stands and asks for
it; both calls are `async`, because the web answers no other way, so
they run in an `async` handler:

```rust
use frus::{component, open_permission_settings, Button, Column, Permission, PermissionStatus, Text, Widget};

fn scanner() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let status = cx.use_state(|| None::<PermissionStatus>);
        let store = status.clone();
        let ask = cx.async_callback(move || {
            let store = store.clone();
            async move { store.set(Some(Permission::Camera.request().await)) }
        });
        let body: Box<dyn Widget> = match status.get() {
            Some(PermissionStatus::Granted) => Box::new(Text::new("Point the camera at the code")),
            Some(PermissionStatus::Blocked) => Box::new(
                Button::new("Allow the camera in the settings").on_press(open_permission_settings),
            ),
            _ => Box::new(Button::new("Scan a code").on_press(ask)),
        };
        Box::new(Column::new().child(body))
    }))
}
```

A status is one of five:

| Status | What it means | What to do |
| --- | --- | --- |
| `Granted` | Allowed. | Use it. |
| `Ask` | Not decided: a request shows the question. | Ask when the person does what needs it. |
| `Denied` | Refused, and a request asks again. | Say why it is needed, then offer to ask. |
| `Blocked` | Refused for good, by a policy, or not declared by the application. | `open_permission_settings()`. |
| `Unavailable` | Not something this platform or page can grant. | Do without it. |

### Declaring them

An application declares what it asks for once, in its `Cargo.toml`, with the reason the person
reads in the system's question:

```toml
[package.metadata.frus.permissions]
camera = "Scans the code on your ticket."
microphone = "Records your voice notes."
location = "Shows the shops near you."
notifications = true
nfc = "Reads the tag on your locker."
bluetooth = "Reads your heart-rate strap."
contacts = "Lets you invite a friend."
calendar = "Adds the booking to your calendar."
photos = "Sets your profile picture."
activity = "Counts your steps."
location_always = "Tracks the run while the screen is off."
body_sensors = "Shows your heart rate during the workout."
biometrics = "Unlocks your saved cards."
```

Every permission but notifications must have a reason: macOS and iOS end an application that
asks without one. Notifications show none, so `true` declares them; `false` declares nothing.
`location_always` needs `location` declared too. `frus build` and `frus run` stop with an error
before building when a reason is missing or a key is not one of these thirteen, and write each
platform's declaration from the table:

| Platform | What is written |
| --- | --- |
| macOS | The program becomes `name.app`, beside it in the build directory. Its `Info.plist` holds `NSCameraUsageDescription`, `NSMicrophoneUsageDescription` and `NSLocationWhenInUseUsageDescription` (with the older `NSLocationUsageDescription`), `NSBluetoothAlwaysUsageDescription`, `NSContactsUsageDescription`, `NSCalendarsUsageDescription` (with `NSCalendarsFullAccessUsageDescription`), `NSPhotoLibraryUsageDescription`, `NSMotionUsageDescription`, `NSLocationAlwaysAndWhenInUseUsageDescription`, `NSHealthShareUsageDescription` and `NSFaceIDUsageDescription` as declared. `frus run` starts the program from such a bundle too. |
| Android | Each permission the manifest does not name yet is added to `Cargo.toml` as a `[[package.metadata.android.uses_permission]]`: `CAMERA`, `RECORD_AUDIO`, `ACCESS_FINE_LOCATION` with `ACCESS_COARSE_LOCATION`, `POST_NOTIFICATIONS`, `NFC`, for Bluetooth `BLUETOOTH_SCAN` with `BLUETOOTH_CONNECT` (Android 12 and later; scanning is declared as never used to locate the person) and `BLUETOOTH`, `BLUETOOTH_ADMIN` with `ACCESS_FINE_LOCATION` (before), `READ_CONTACTS`, `READ_CALENDAR` with `WRITE_CALENDAR`, `READ_MEDIA_IMAGES` with `READ_MEDIA_VIDEO` (and the older `READ_EXTERNAL_STORAGE`), `ACTIVITY_RECOGNITION`, `ACCESS_BACKGROUND_LOCATION`, `BODY_SENSORS`, `USE_BIOMETRIC`. What is already there stays. |
| Linux | For `biometrics`, the file the desktop's password dialog needs, in the `.deb` and the `.rpm` of `frus build installer`. Nothing for the others. |
| Web, Windows | Nothing: they declare nothing ahead. |

`cargo run` alone makes no bundle, so on a Mac a program started that way has no usage string
and frus asks nothing.

### Per platform

On **Android** the application's manifest must name each permission it asks for (the table
above writes them), or the system refuses without asking, which reads as `Blocked` and is
written in the log. After
two refusals the system stops asking, and the settings are the way left. On the **web** a
request is what the browser asks on (the camera opened for a moment, the position read once),
and a page refused once is `Blocked` until the site's settings change; camera, microphone and
location need a secure page (`https`, or `localhost`). **Windows** asks no desktop application:
the status reads the person's privacy settings, `Blocked` when they turn the device off for
desktop applications. **Linux** has nothing to ask. **macOS** shows the system's question, and
a refusal is final (`Blocked`). The application's `Info.plist` must say why it wants each one
(`NSCameraUsageDescription`, `NSMicrophoneUsageDescription`,
`NSLocationWhenInUseUsageDescription`, written from the table above): macOS ends a process that asks without it, so frus does
not ask, and the status is `Blocked` with a line in the log. That includes a program run outside
a bundle.

The wider permissions follow each platform's version. On **Android** a version that has nothing
to ask for one reads `Granted` (Bluetooth before Android 12, the activity before Android 10), and
the location in the background is asked after the location, as the system wants. The **web**
grants Bluetooth where the browser offers it (it asks when a device is chosen) and the photos (a
page reads only what the person picks); the contacts, the calendar, the activity, the body
sensors and the location in the background are `Unavailable`. **Windows** and **Linux** have no
contacts, calendar, activity or body sensors to give: `Unavailable`. On **macOS** the wider permissions are
`Unavailable` for now.

## Motion sensors

`frus::sensors` reads the accelerometer, the gyroscope, the magnetometer and the barometer as
they report. A watch starts on its first read and lets the sensor go when it is dropped, so a
sensor costs battery only while a page reads it:

```rust,ignore
use frus::sensors::{self, Sensor, SensorWatch};

// In an async handler.
let mut tilt = sensors::watch(Sensor::Accelerometer).interval(SensorWatch::GAME);
while let Ok(reading) = tilt.next().await {
    // Lying flat, face up: x ≈ 0, y ≈ 0, z ≈ 9.8.
}
```

The axes are the device's own in its natural orientation (x toward the right edge, y toward
the top, z out of the screen) and do not turn with the interface. Every platform's numbers are
brought to the same units: m/s² for `Accelerometer` (gravity included) and `UserAccelerometer`
(gravity taken out), rad/s for `Gyroscope`, µT for `Magnetometer`, hPa for `Barometer` (in
`x`, or `reading.pressure()`). `interval` is a ceiling (`SensorWatch::NORMAL`, `UI`, `GAME`,
or any duration): readings come no faster, and may come slower. `is_available(sensor)` says
whether the device has one.

`Sensor::StepCounter` is the pedometer: the steps taken since the device last started, read
with `reading.steps()`, a reading each time the count changes. The steps taken while a page
watches are the difference between its first reading and the latest. On Android it needs the
physical activity permission from Android 10: declare `activity = "Counts your steps."` in
`[package.metadata.frus.permissions]` and ask before watching:

```rust,ignore
use frus::sensors::{self, Sensor};
use frus::Permission;

// In an async handler.
if Permission::ActivityRecognition.request().await.is_granted() {
    let mut steps = sensors::watch(Sensor::StepCounter);
    if let Ok(first) = steps.next().await {
        while let Ok(reading) = steps.next().await {
            let walked = reading.steps() - first.steps();
        }
    }
}
```

Without the permission the watch ends at once with `SensorError::PermissionDenied`. Windows and
the web have no step counter for frus (`Unsupported`).

`Sensor::HeartRate` is a heart rate monitor on the device, as a watch has: the rate in beats per
minute, read with `reading.beats_per_minute()`, a reading each time it changes. Most phones have
none, so check `is_available(Sensor::HeartRate)` first. On Android it needs the body sensors
permission: declare `body_sensors = "Shows your heart rate."` and request
`Permission::BodySensors` before watching, or the watch ends with `PermissionDenied`. A reading
the monitor makes without touching the skin is left out. Windows and the web have none for frus
(`Unsupported`).

On **Android** it is the system's sensor manager, with no permission. On **Windows** it is
the sensors tablets and many laptops carry. On the **web** the accelerometers and the
gyroscope come from the page's motion events and the magnetometer from the browser's sensor
API where it has one; the browser sets the pace, a desktop browser sends nothing, and Safari
asks the person first, only from a tap, so start the watch from a button's handler.

On **Linux** it is the kernel's own sensors, which tablets and folding laptops have, with no
permission and nothing to install; of two accelerometers, the screen's is read. Where the device
does not take gravity out itself, `UserAccelerometer` is an estimate: gravity is what the
accelerometer reads over the last half second or so. When another program keeps a sensor for
itself, the watch ends with `NotAvailable` after three seconds. The step counter needs a device
that has one, and answers `PermissionDenied` where only the administrator may turn it on. There is
no heart rate (`Unsupported`).

**macOS and iOS** answer `SensorError::Unsupported` for now.

## Local authentication

`frus::local_auth` asks the system to check that the person holding the device is its owner
(a fingerprint, a face, or the screen lock) before the application shows or does something
sensitive. The dialog, the sensors, the retries and the lockout are the system's; the
application only learns whether the check succeeded:

```rust,ignore
use frus::local_auth::{LocalAuth, LocalAuthError};

// In an async handler: the answer comes when the person has answered.
match LocalAuth::new("Show your saved cards").authenticate().await {
    Ok(()) => { /* show them */ }
    Err(LocalAuthError::Cancelled) => {}
    Err(other) => { /* say why, offer another way in */ }
}
```

`LocalAuth` takes a `title`, a `subtitle` and a `cancel_label`; `biometric_only(true)` refuses
the screen lock as a stand-in, and `confirmation_required(false)` lets a recognised face unlock
without a tap. `availability()` says whether a check can be made now (`Available`,
`NoHardware`, `NotEnrolled`, `Unavailable`, `Unsupported`), `available_biometrics()` which
sensors there are, and `stop_authentication()` calls off the dialog that is up. A second check
while one is showing answers `LocalAuthError::Busy`. Pair it with `secure_store()` below to keep
a secret shown only after a check.

On **Android 9 and later** it is the platform's biometric prompt. The screen lock may stand in
from Android 10; with `biometric_only(true)` the prompt has a cancel button instead. The
manifest must name `android.permission.USE_BIOMETRIC`: declare
`biometrics = "Unlocks your saved cards."` among the permissions and `frus build` adds it (it
also writes the Face ID reason Apple platforms want). On **Windows** it is Windows Hello, its
dialog attached to the application's window; Hello may answer with a finger, a face or its PIN
and does not say which, so `available_biometrics()` is empty, `biometric_only` changes nothing,
and the dialog cannot be called off.

On **Linux** it is the desktop's own dialog (polkit), which asks for the password, or for a finger
where the system is set up for it. It needs a file only an installed package can bring: declare
`biometrics = "Unlocks your saved cards."` and `frus build installer` puts it in the `.deb` and the
`.rpm`. The dialog says that declared reason, not the call's. With `biometric_only(true)`, or while
the file is missing (`frus run`, an AppImage), the fingerprint reader is asked directly: a desktop
notification gives the title, the subtitle and the reason, with a button to cancel. Without a reader
either, the check answers `NotAvailable`. A program run as root is never checked by the dialog.

**macOS, iOS, the web** and Android before 9 answer `Unsupported` for now.

## Haptic feedback

`frus::haptics` gives the short vibrations that answer a gesture or mark an outcome:
`light()`, `medium()`, `heavy()`, `selection()`, `success()`, `warning()`, `error()`, and
`vibrate(duration)` for an alert. Each returns at once; the `Result` says whether the platform
took it, and is usually ignored:

```rust
use frus::{Button, Widget};

fn pay() -> Box<dyn Widget> {
    Box::new(Button::new("Pay").on_press(|| {
        // ...the payment went through:
        let _ = frus::haptics::success();
    }))
}
```

On **Android** they are the system's own touch feedback, tuned per device and needing no
permission; where the system has no such effect the vibrator stands in, which needs
`android.permission.VIBRATE`, declared by `frus build` and `frus run`. The person's setting is
obeyed: with touch feedback turned off in the system's settings nothing vibrates (an explicit
`vibrate(duration)` is an alert, and follows the vibration settings instead). On the **web** it
is `navigator.vibrate`, which Chrome honours once the person has touched the page; Safari and
desktop Firefox have none and answer `HapticsError::Unsupported`. **Windows, macOS and Linux**
have no haptic hardware to drive: every call answers `HapticsError::Unsupported` and does
nothing, so the same code runs everywhere.

The widgets give the platform's own feedback where it has one: on Android, a long press that
selects text vibrates. `Theme::with_feedback(false)` turns that off for the application.

## NFC tags

`frus::nfc` reads the tags held to the device and writes NDEF messages to them: a link, a
text, a contact card, data of the application's own.

```rust,no_run
use frus::nfc::{self, Availability, NdefMessage, NdefRecord};

# async fn tags() -> Result<(), nfc::NfcError> {
if nfc::availability() == Availability::Disabled {
    nfc::open_settings(); // the person switches it on
}
// Read: the device listens while the scan lives.
let mut scan = nfc::scan();
let tag = scan.next().await?;
println!("tag {}", tag.id_hex());
for record in tag.message.iter().flat_map(|m| &m.records) {
    if let Some(text) = record.as_text() {
        println!("says {text}");
    }
}
drop(scan);

// Write to the next tag held to the device.
let message = NdefMessage::new(vec![
    NdefRecord::uri("https://example.com/locker/12"),
    NdefRecord::text("Locker 12", "en"),
]);
nfc::write(&message).await?;
# Ok(()) }
```

While a scan or a write waits, a tag held to the device comes to the application instead of
opening whatever the system would open. A tag without NDEF, such as a bank card or a transit card,
still gives its identifier and, on Android, its technologies. A write formats a blank tag. It
fails with `ReadOnly`, `TooLarge { capacity }`, `NotNdef` or `Lost` (the tag moved away too
soon).

| Platform | What it uses |
| --- | --- |
| Android | The adapter's reader mode, while the application is in front; reading resumes when the person comes back to it. Declare `nfc` in the permissions below (`android.permission.NFC`, granted on install). |
| Web | Web NFC (`NDEFReader`), in Chrome on Android only: NDEF tags only, after the browser asks the person. Start the scan from a tap. |
| iOS, desktop | `NfcError::Unsupported` for now. |

## Picking a contact

`frus::contacts::pick` opens the system's contact picker and answers what the person picked,
or `None` when they backed out. The application never reads the address book: it gets the one
entry chosen, holding only the fields it asked for, and needs no permission.

```rust,no_run
use frus::contacts::{self, Field};

# async fn invite() -> Result<(), contacts::ContactsError> {
if let Some(friend) = contacts::pick(&[Field::Name, Field::Phone]).await? {
    println!("{:?} at {:?}", friend.name, friend.phones);
}
# Ok(()) }
```

On Android, asking for phone numbers alone (with or without the name) lists numbers and the
person picks one; the same goes for email addresses. Asking for several kinds lists whole
contacts: the name always comes back, the numbers and addresses only when the application also
holds `READ_CONTACTS`. One picker opens at a time; a second `pick` meanwhile fails with `Busy`.

| Platform | What it uses |
| --- | --- |
| Android | The contacts application, through `ACTION_PICK`. |
| Web | The Contact Picker API, in Chrome on Android only. Call `pick` from a tap. |
| iOS, desktop | `ContactsError::Unsupported` for now; `contacts::is_supported()` says so. |

## Adding an event to the calendar

`frus::calendar::add_event` opens the event, filled in, for the person to add to their
calendar. They choose the calendar and save it, or not; nothing is written behind their back,
and no permission is needed.

```rust,no_run
use std::time::{Duration, SystemTime};
use frus::calendar::{self, CalendarDate, Event};

# fn book() -> Result<(), calendar::CalendarError> {
let start = SystemTime::now() + Duration::from_secs(24 * 3600);
let visit = Event::new("Dentist", start, start + Duration::from_secs(1800))
    .location("12 High Street")
    .notes("Bring the insurance card.")
    .url("https://example.com/booking/7");
calendar::add_event(&visit)?;

// Whole days, in whichever time zone the person is in.
let trip = Event::all_day("Trip", CalendarDate::new(2027, 7, 1), CalendarDate::new(2027, 7, 3));
calendar::add_event(&trip)?;
# Ok(()) }
```

`Event::to_ics()` gives the same event as an iCalendar file, for an application that sends it
by mail or serves it itself. An event with no title, or ending before it starts, is refused
with `InvalidEvent` before anything opens.

| Platform | What it uses |
| --- | --- |
| Android | The calendar's event editor (`ACTION_INSERT`), on top of the application; backing out returns to it. The address goes in the notes, which is where the editor has room for it. |
| Windows, macOS, Linux | An `.ics` file, opened with the default calendar application. `NoHandler` when none is set. |
| Web | An `.ics` file, downloaded; phones offer to add it to their calendar. |
| iOS | `CalendarError::Unsupported` for now. |

## Printing

`frus::printing::print_pdf` opens the system's print dialog for a PDF document. The person
picks the printer, the pages and the copies there, or saves the document as a PDF; the
application never sees the list of printers and needs no permission.

```rust,no_run
use frus::printing::{self, PrintOutcome};

# async fn print_invoice(pdf: Vec<u8>) -> Result<(), printing::PrintError> {
match printing::print_pdf("Invoice 2041", &pdf).await? {
    PrintOutcome::Sent => println!("sent to the printer"),
    PrintOutcome::Cancelled => println!("not printed"),
    // The browser's or a viewer's print, which does not say.
    PrintOutcome::Opened => {}
}
# Ok(()) }
```

The application makes the PDF itself, with a PDF crate or on a server; frus prints it as it
is. A page is printed at its own size, centred on the sheet, and shrunk to fit when it is
larger than the printable area. The name is the job's in the printer's queue, and the file
name offered when the person saves it. Bytes that are not a PDF are refused with `NotPdf`
before anything opens; a second call while a dialog is still open answers `Busy`.

| Platform | What it uses |
| --- | --- |
| Android | The print dialog of `PrintManager`, with its preview and "Save as PDF". Answers `Sent` or `Cancelled` once the dialog closes. |
| Windows | The print dialog, then each page rendered by Windows' own PDF renderer, at up to 300 dots per inch. Answers `Sent` or `Cancelled`. |
| Web | The browser's print dialog for the document; a browser with no PDF viewer (on a phone, mostly) opens it in a tab instead. Answers `Opened`: call it from a tap. |
| macOS, Linux | The document, opened in the default PDF viewer, whose print command prints it. Answers `Opened`, or `NoHandler` when no viewer is set. |
| iOS | `PrintError::Unsupported` for now. |

## Passkeys

With the `passkeys` feature, `frus::passkeys` creates a passkey for an account and signs in
with one, through the system's own sheet, which asks for the face, the fingerprint, the PIN or
a security key. Both calls take the JSON options the server's WebAuthn library makes, and
answer the JSON it checks: pass them through, the application never reads them.

```rust,no_run
use frus::passkeys::{self, PasskeyError};

# async fn sign_in(options_from_server: String) -> Result<(), PasskeyError> {
match passkeys::get(&options_from_server).await {
    Ok(response) => { /* send `response` to the server, which checks it */ }
    Err(PasskeyError::Cancelled) => { /* the person closed the sheet */ }
    Err(error) => frus::log::warn!("{error}"),
}
# Ok(()) }
```

`passkeys::create` takes the creation options the same way, at sign-up or from the account's
settings. A second call while a sheet is open answers `Busy`; options that are not WebAuthn's
answer `InvalidOptions` before anything opens.

| Platform | What it uses | The origin the server must accept |
| --- | --- | --- |
| Windows | `webauthn.dll`: Windows Hello, a security key or a phone. The sheet stays until the person closes it; the options' timeout does not close it. | `https://` and the relying party's id |
| Android 14 and later | The system's credential manager and the person's password manager. The site must name the application in its `/.well-known/assetlinks.json`. | `android:apk-key-hash:` and the application's signing key |
| Web | `navigator.credentials`. | the page's own |
| Linux | The desktop portal's credential service where there is one (a security key or a phone); elsewhere a security key, through `libfido2`. | `https://` and the relying party's id |
| Older Android, iOS, macOS | `PasskeyError::Unsupported` for now; `passkeys::is_supported()` says so. | |

On Linux the portal's service is new, and few desktops have it. Without it, a notification says
what the security key waits for, with a button to cancel, and the key's PIN is asked for with
`pinentry`, `zenity` or `kdialog`. That PIN goes through the application's memory for the time of
the call, which the other platforms avoid. `libfido2` comes with OpenSSH; without either way, the
answer is `Unsupported`.

## Key attestation

With the `attestation` feature, `frus::attestation::DeviceKey` lets a server trust that the
requests it receives come from the application on a real device. The device makes a signing key
in its secure hardware, where it cannot be copied out, and gives the certificate chain in which
the hardware vouches for it.

```rust,no_run
use frus::attestation::{AttestationError, DeviceKey};

# async fn register(challenge_from_server: Vec<u8>) -> Result<(), AttestationError> {
let key = DeviceKey::new("session");
let attested = key.attest(&challenge_from_server).await?;
// Send `attested.certificates` to the server. Later, sign each request:
let signature = key.sign(b"the request's body").await?;
# Ok(()) }
```

The server's side:

1. It makes a fresh random challenge, keeps it, and sends it to the application.
2. It checks that the chain from `attest` leads up to the platform's attestation root, by
   comparing the root's public key with the ones the platform publishes. The root's dates are
   no guide: older Android phones still chain up to Google's first root, which expired in May
   2026 while the certificates under it run to 2029.
3. In the first certificate's attestation extension it finds its challenge and reads what the
   hardware says: the security level, the application's package and signing certificate, and
   whether the device booted a verified system.
4. It keeps the first certificate's public key, and from then on checks each request's
   signature with it: ECDSA P-256 over SHA-256, DER-encoded.

`attest` replaces any key of the same name. `exists` and `delete` look after the key, and
`strongbox(true)` asks for a separate secure chip, answering `StrongBoxUnavailable` where there
is none. `Attestation::security_level` is what the device says, for the application's own
use: a modified device can say anything to its own application, so only the server's check of
the chain is evidence.

| Platform | What it uses |
| --- | --- |
| Android 7 and later | The Android Keystore's key attestation, in the trusted environment or StrongBox (Android 9). |
| Windows, macOS, Linux, iOS, Web | `AttestationError::Unsupported` for now; `attestation::is_supported()` says so. |

## Bluetooth Low Energy

With the `ble` feature, `frus::ble` finds the BLE devices around (a heart-rate strap, a
sensor, a lock), connects to one, and reads, writes and follows its characteristics.

```rust,no_run
use frus::ble::{self, BleError, ScanFilter, Uuid};

# async fn battery() -> Result<(), BleError> {
let battery = Uuid::from_u16(0x180F);
let mut scan = ble::scan(ScanFilter::new().service(battery));
let found = scan.next().await?;
drop(scan); // stops scanning

let peripheral = ble::connect(&found.device).await?;
let level = peripheral.read(battery, Uuid::from_u16(0x2A19)).await?;
frus::log::info!("{}% left", level.first().copied().unwrap_or(0));
# Ok(()) }
```

Each `scan.next()` answers an advertisement: the device, its name, signal strength, services,
and the manufacturer and service data it carries. `peripheral.services()` lists the services
and what each characteristic allows; `write` sends bytes with or without a response;
`subscribe` answers the characteristic's new values until they are dropped, and ends with
`BleError::Disconnected` if the connection is lost. Dropping the peripheral disconnects.

| Platform | What it uses | Scanning |
| --- | --- | --- |
| Windows | The system's Bluetooth stack. `ble::availability()` says `Disabled` while the radio is off. | Every advertisement heard |
| Android | The system's Bluetooth stack. The first scan and the first connection ask for "Nearby devices" (Android 12 and later) or the precise location (before, and the location must be switched on); declare `bluetooth` in `[package.metadata.frus.permissions]`. | Every advertisement heard |
| Web | Web Bluetooth, in Chrome and Edge. Name every service the page will use in the filter (`service` or `optional_service`), or the browser refuses it. | Each `next()` opens the browser's chooser and answers the device picked; call it from a tap |
| Linux | BlueZ, the system's Bluetooth service, over D-Bus. Nothing to install or declare. The desktop pairs a device that asks for it. Dropping the peripheral closes the connection frus opened, and leaves alone a device that was connected already (a mouse, a headset). Reading a characteristic you also follow gives its value as a notification too. | Every advertisement heard |
| iOS, macOS | `BleError::Unsupported` for now. | |

## Which network

`frus::connectivity()` says which network the device is on: `None`, `Wifi`, `Cellular`,
`Ethernet`, `Other` (a VPN, a tether, or a browser that only says "online"), or `Unknown` where
frus cannot tell. The first call starts watching the system, and every change builds the
interface again, so a view that reads it follows it; a component reads it with
`cx.use_connectivity()`:

```rust
use frus::{component, Connectivity, Text, Widget};

fn offline_banner() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        Box::new(Text::new(match cx.use_connectivity() {
            Connectivity::None => "You are offline",
            Connectivity::Cellular => "On mobile data",
            _ => "",
        }))
    }))
}
```

**On a network is not on the internet.** A captive portal, a router with no line behind it or
a firewall leave the device connected and every request failing. Use it to explain a failure,
or to retry once a network comes back, never to decide that a request will work.

| Platform | What it reads |
| --- | --- |
| Android | The default network, through `ConnectivityManager`'s callback. Needs `android.permission.ACCESS_NETWORK_STATE`, declared by `frus build` and `frus run`. |
| Windows | The connection profile Windows uses for the internet, and its network events. |
| macOS | The path the system routes traffic through (`NWPathMonitor`). |
| Linux | The interface of the default route (`/proc/net/route`), looked at every two seconds. |
| Web | `navigator.onLine` and its `online`/`offline` events; the connection's type where the browser gives it (Chrome on Android). |

## The window

On the desktop the application is one window. It opens at the size the application asks for, and
afterwards where the person left it: its size, its position, maximized or not, are kept when it
closes and given back the next time, fitted to the screens there are then (a window whose
screen is gone opens centred on the main one). A kiosk or a fixed-size tool turns that off:

```rust
use frus::{text, FrusApp};

let app = FrusApp::from_fn(|_| Box::new(text("Kiosk")))
    .title("Kiosk")
    .window_size(1024.0, 768.0) // the first size, in logical pixels
    .remember_window(false); // always open at that size
# let _ = app;
```

The window is never smaller than 360 by 280. On Wayland the system places windows itself, so
only the size and the maximized state are kept there. A browser tab has no window of its own:
these settings change nothing on the web.

**When the display server goes away** (the Wayland compositor or the X server crashes or
restarts), the window goes with it: no Linux toolkit can move a window to a new connection.
`run` then returns an error that says so, "the window system ended the connection", rather
than winit's bare exit code, and the next launch opens the window where it was remembered.
State the application wants to keep across such an ending belongs in its storage, as for any
other way a program can end.

**A menu bar** (File, Edit, View…) belongs to the window, not to a page: it stays while pages
change under it. Put it around the pages with `FrusApp::builder`. On Windows it then sits on the
title bar's line, as in a code editor, while the system keeps the window's icon, its three
buttons and the dragging and double-clicking of the empty part of the line; elsewhere it sits
under the title bar.

```rust
use frus::{text, Callback, FrusApp, GoRoute, GoRouter, MenuBar, MenuPath, SubmenuButton, WindowMenuBar};

let router = GoRouter::new(vec![GoRoute::new("/", |_, _| text("home"))]);
let app = FrusApp::router(router).builder(|cx, pages| {
    // Which menu is open: the window's to keep, as the bar is.
    let menus = cx.use_state(MenuPath::closed);
    let set = menus.clone();
    let bar = MenuBar::new(&menus.get(), move |path: MenuPath| {
        let set = set.clone();
        Callback::new(move || set.set(path.clone()))
    })
    .menu(SubmenuButton::new("File"))
    .menu(SubmenuButton::new("Edit"));
    Box::new(WindowMenuBar::new(bar, pages))
});
# let _ = app;
```

The menus, their items, shortcuts and submenus are in [Screens, navigation and
dialogs](navigation.md#menus-cards-and-panels-over-the-screen).

## One instance at a time

`FrusApp::single_instance("com.example.notes")` makes a second launch hand the link it was
opened with to the instance already running, instead of opening a second window. With [links](navigation.md) it is how `myapp://notes/42`
opens a note in the application already open.

## Preferences

Small settings that should outlive the process — the theme the person chose, whether the
onboarding was seen, the tab that was open — go in `prefs()`. It is synchronous, needs no
feature, and keeps any value serde can write:

```rust
use frus::prefs;
# frus::__use_memory_prefs();

prefs().set("onboarding_done", true).unwrap();
let done = prefs().get::<bool>("onboarding_done").unwrap_or(false);
prefs().remove("onboarding_done").unwrap();
# let _ = done;
```

A component that shows a preference reads it with `cx.use_pref(key, default)`, and is built
again whenever it changes, wherever the change was made:

```rust
use frus::{component, Switch, Widget};

fn dark_mode() -> Box<dyn Widget> {
    Box::new(component(|cx| {
        let dark = cx.use_pref("dark_mode", false);
        let toggle = dark.clone();
        Box::new(Switch::new(dark.get()).on_toggle(move |on| {
            let _ = toggle.set(on);
        }))
    }))
}
```

They are kept in a JSON file in the application's data folder on the desktop
(`%APPDATA%\frus\<program>`, `~/Library/Application Support/frus/<program>`,
`~/.local/share/frus/<program>`), in the application's own folder on Android, and in the
page's `localStorage` on the web. A file is written whole to a temporary file and renamed over
the old one, so a crash never leaves half of it. In a test driven by `Tester` they live in
memory.

Preferences are not [restoration](navigation.md): restoration brings back what was on screen
after the system ended the process, and is forgotten when the person closes the application. A
preference stays until it is removed. Neither is for secrets.

## Secrets

Tokens and passwords go in `secure_store()` (feature `secure-store`), which the system keeps
encrypted and gives to this application only:

```rust,no_run
let store = frus::secure_store();
store.set("token", "eyJhbGciOi…").unwrap();
let token: Option<String> = store.get("token").unwrap();
store.delete("token").unwrap();
# let _ = token;
```

| Platform | Kept in |
| --- | --- |
| Windows | The Credential Manager (`cmdkey /list` shows `frus.<program>/<key>`). At most 2560 bytes a value. |
| macOS, iOS | The Keychain. |
| Linux | The desktop's Secret Service (GNOME Keyring, KWallet); a locked keyring shows its own prompt. |
| Android | An AES-256 key in the Android Keystore encrypts each value; the ciphertext is in the application's folder. |
| Web | Nothing: `SecureStoreError::Unsupported`. Any script of the page could read what a page keeps; keep secrets on the server. |

Every call answers a `Result`, and blocks while the system answers: read a token in `init`, and
write one from an `async` handler.

## Plugins

A capability frus does not wrap comes from a **plugin**: a crate the application adds as one
dependency. Its calls and events are declared once, as a Rust trait under `#[frus::plugin]`;
each platform answers in its own language (Java or Kotlin, Swift, JavaScript, Rust or C), and
`frus build` and `frus run` take the plugin's native code, manifest entries and scripts in from
the dependency graph.

```sh
frus create battery_plugin --template plugin   # a plugin with a side on each platform
cargo add --path ../battery_plugin             # in the application: nothing else to do
```

[Plugins: write, test and publish one](plugins.md) is the whole story: the declaration and the
types it carries, each platform's side, the tables of `Cargo.toml`, threads and errors, testing
on the desktop and on a device, versioning and publishing.

# The system around the application

An application lives among others: it opens the files the person picks, tells them something
when they are looking elsewhere, sits in the tray, answers a shortcut pressed in another
window. frus reaches each of these through the system's own — the dialogs, notifications and
icons the person already knows — behind one API on every platform that has them.

Most are optional features, so an application that does not use them does not carry them:

```toml
[dependencies]
frus = { version = "0.6", features = ["file-dialogs", "notifications", "tray", "taskbar", "global-shortcuts", "secure-store"] }
```

| Service | Feature | Desktop | Android | Web |
| --- | --- | --- | --- | --- |
| [File dialogs](#picking-a-file) | `file-dialogs` | ✓ | — | — |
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

The camera, the microphone and the location are the person's to give. `Permission` says where
one stands and asks for it; both calls are `async`, because the web answers no other way, so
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
```

The camera, the microphone and the location must have a reason: macOS and iOS end an
application that asks without one. Notifications show none, so `true` declares them; `false`
declares nothing. `frus build` and `frus run` stop with an error before building when a reason
is missing or a key is not one of these four, and write each platform's declaration from the
table:

| Platform | What is written |
| --- | --- |
| macOS | The program becomes `name.app`, beside it in the build directory. Its `Info.plist` holds `NSCameraUsageDescription`, `NSMicrophoneUsageDescription` and `NSLocationWhenInUseUsageDescription` (with the older `NSLocationUsageDescription`) as declared. `frus run` starts the program from such a bundle too. |
| Android | Each permission the manifest does not name yet is added to `Cargo.toml` as a `[[package.metadata.android.uses_permission]]`: `CAMERA`, `RECORD_AUDIO`, `ACCESS_FINE_LOCATION` with `ACCESS_COARSE_LOCATION`, `POST_NOTIFICATIONS`. What is already there stays. |
| Web, Windows, Linux | Nothing: they declare nothing ahead. |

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

A capability frus does not wrap can come from a **plugin**: a crate the application adds as
one dependency. Beside its Rust, a plugin declares in its own `Cargo.toml` what the platform's
package needs, and `frus build` and `frus run` take it in.

```toml
[package.metadata.frus.plugin.android]
permissions = ["android.permission.BLUETOOTH_CONNECT"]
manifest = ['<uses-feature android:name="android.hardware.bluetooth" android:required="false"/>']
application = ['<receiver android:name="com.acme.ping.PingReceiver" android:exported="false"/>']
java = ["android/java"]
kotlin = ["android/kotlin"]

[package.metadata.frus.plugin.apple]
info_plist = { NSBluetoothAlwaysUsageDescription = "Finds your tags." }

[package.metadata.frus.plugin.ios]
entitlements = { "com.apple.developer.nfc.readersession.formats" = ["TAG"] }
```

| Table | Keys |
| --- | --- |
| `android` | `permissions`; `manifest` (elements under `<manifest>`); `application` (elements under `<application>`; `${applicationId}` is the application's id); `java`, `kotlin` (source folders); `dex`, `jars` (compiled code, `.jar` or `.aar`); `handler` |
| `apple`, `ios`, `macos` | `info_plist`, `entitlements` (tables of values); `swift`, `objc` (source folders); `frameworks`; `handler` |
| `web` | `scripts`; `handler` |
| `windows`, `linux` | `files`; `handler` |

Paths are relative to the plugin's `Cargo.toml`. The plugin's Java and Kotlin are compiled into
the package when the application is built, with the JDK frus installs if the machine has none
(Kotlin's compiler is fetched the first time a plugin needs it): nobody needs Gradle or Android
Studio. Rust finds a plugin's class with `frus::platform::android::app_class(env, activity,
"com.acme.ping.Ping")`, inside `with_env`.

Two plugins that declare one thing differently stop the build, naming both; the application
chooses by declaring it in its own table, which it can also use for native code of its own.
`frus plugins` (or `frus plugins ios`, `macos`...) lists every plugin of the application and
what the build adds from it.

The other tables are taken in the same way:

- **Web** `scripts`: an `https://` address, or a file of the plugin, added to the end of the
  page's `<head>` by `frus run -d web` and `frus build web` (a file is served under
  `frus-plugins/<plugin>/`).
- **Windows and Linux** `files`: placed beside the program by `frus build desktop` and `frus
  run`, and carried by the installers (a Linux package puts them in `/usr/lib/<program>/`).
- **iOS and macOS** `swift`, `objc` and `frameworks`: compiled on a Mac, with Xcode's
  command-line tools, into one library linked into the program with the frameworks. frus
  builds macOS programs today; the iOS build itself is still to come.

### Calling a plugin's native side

A plugin's Rust calls its native side **by name**, with typed arguments and answers, through
`frus::plugin`. The native side is the class or object the table's `handler` names:

```rust
use frus::plugin::{Events, Invoke, Plugin};

static PLUGIN: Plugin = Plugin::new(env!("CARGO_PKG_NAME"));

#[derive(serde::Deserialize)]
pub struct Battery { pub level: f64 }

/// A call: the native side answers once, on any thread; the answer is decoded as `Battery`.
pub fn battery() -> Invoke<Battery> {
    PLUGIN.invoke("battery", &())
}

/// A stream of events, delivered on the interface's thread. The native side is told to start
/// at the first subscriber and to stop after the last one.
pub fn battery_changes() -> Events<Battery> {
    PLUGIN.events("changed")
}
```

The application awaits them in a task of the interface's thread (`StateHandle::spawn`, as in
[Managing state](managing-state.md)). Arguments and answers are `serde` types; between Rust and
Java, Swift or C they travel in a compact binary format (a version byte, then tagged values),
and in the browser as JavaScript values.

The native sides, which need no JNI and no `objc2`:

| Platform | `handler` | What it is |
| --- | --- | --- |
| Android | `com.acme.battery.BatteryPlugin` | a Java or Kotlin class extending `dev.frus.plugin.FrusPlugin`: `onCall(call, result)`, `onListen(event, sink)`, `onCancel(event)`, run on Android's main thread. frus compiles the classes it extends with the plugin's code. |
| iOS, macOS | `BatteryPlugin` | a Swift class conforming to `FrusPluginHandler`: `handle(_:result:)`, `listen(_:sink:)`, `cancel(_:)`, run on the main thread. |
| Web | `BatteryPlugin` | the global object a plugin's script defines: a method per call, returning the answer or a promise of it; `listen(event, sink)` returning what stops it. |
| Windows, Linux | `battery::windows::handler` | a Rust `frus::plugin::Handler`, given to `Plugin::new(..).with_handler(..)`; or a C, C++ or C# library behind `frus::plugin::CHandler`, loaded from a file the plugin ships in `files`. |

```java
public final class BatteryPlugin extends FrusPlugin {
    @Override
    public void onCall(PluginCall call, PluginResult result) {
        if (call.method.equals("battery")) {
            Map<String, Object> battery = new HashMap<>();
            battery.put("level", 0.8);
            result.success(battery);
        } else {
            result.notImplemented();
        }
    }
}
```

A side answers once, from any thread; one that drops a call without answering answers it
`cancelled`, so a caller never waits forever. An error has a **code**, a **message** and
**details** (`result.error("no_battery", "...", null)` in Java and Swift, a thrown `{code,
message, details}` in JavaScript); Rust receives it as `PluginError`, with frus's own codes
for what went wrong on the way: `unavailable` (no side for this platform, or the runtime is
not in the build), `unimplemented` (no such method or event), `codec` (a value that did not
convert), `exception` (the side threw), `cancelled`.

**Testing a plugin.** `frus::plugin::register(name, handler)` stands a Rust handler in for
the platform, so a plugin's typed API is tested on any computer with `frus test`.

**Direct calls.** The connector costs an encoding and a hop to the native side's thread. For a
call made thousands of times a second, the direct ways in stay: `frus::platform::android`
(`with_env`, `app_class`, `JavaProxy`), `frus::platform::apple` (`objc2`, the main thread,
the key window or the view controller to present from), `frus::platform::windows` (the
`windows` crate, the window's `HWND`, WinRT operations as futures), `frus::platform::linux`
(the display and the window) and `frus::platform::web` (`web_sys`).

`frus create --template plugin` makes a plugin with a side on each of the six platforms, a
battery plugin: Java, Swift, JavaScript and Rust, its tables, and tests that run anywhere.

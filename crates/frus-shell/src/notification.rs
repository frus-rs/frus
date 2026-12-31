// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **System notifications** (milestone 701, part of #219): a message the system shows outside
//! the application's window, where it shows every other application's, and keeps in its list
//! when the person was away.
//!
//! [`SystemNotification`] describes one — a title, a body, buttons, a picture, and whether it
//! makes the system's sound; [`SystemNotification::show`] shows it and **waits** for what the
//! person does with it: a click, which brings the window forward, a button pressed, or nothing,
//! until it is dismissed or the system takes it off the screen. Like the file dialogs, it
//! belongs on a background thread, and its answer comes back as a message:
//!
//! ```no_run
//! # use frus_shell::{Command, NotificationError, NotificationResponse, SystemNotification};
//! # enum Msg { Reminded(Result<NotificationResponse, NotificationError>) }
//! # fn f() -> Command<Msg> {
//! Command::perform(|| {
//!     Msg::Reminded(
//!         SystemNotification::new("Water the plants")
//!             .body("Due today")
//!             .button("done", "Done")
//!             .button("snooze", "Later")
//!             .show(),
//!     )
//! })
//! # }
//! ```
//!
//! A notification is for the person who is not looking at the application: Windows shows no
//! banner for the application whose window is in front.
//!
//! and from a component, `frus_widgets::spawn(|| SystemNotification::new("…").show(), …)`.
//! Asked for on the interface's thread, a notification is **refused** with an error that says
//! where to call it from.
//!
//! It is sent as the application: its window's title names it, and its icon — the frus logo
//! unless the application has its own — goes with it where the system shows one.
//!
//! - **Windows**: a toast. The system needs to know the sender, so the first notification
//!   records the application under the current user (`HKCU\Software\Classes\AppUserModelId`,
//!   one key named after the program, with its name and an icon kept in its cache folder, and
//!   one under `CLSID` with the program to start for a click). A toast that left the screen
//!   waits in the notification centre, and [`show`](SystemNotification::show) waits with it: it
//!   answers when the person clicks it or takes it away, or for the oldest of twenty. With the
//!   application closed, a click opens it again (milestone 1058). In an MSIX package the
//!   manifest says all this, and nothing is recorded.
//! - **macOS**: the system's notifications, as the application's bundle. A program run
//!   outside a bundle is shown as the Finder, which is how macOS attributes it.
//! - **Linux**: the desktop's notification server, over D-Bus; with no server running,
//!   [`show`](SystemNotification::show) returns the error.
//! - **Android**: the system's notifications, under the application's own name and icon, in a
//!   channel the person can tune in the settings (milestone 703). A click opens the application,
//!   and says which notification it was when it had been closed since (milestone 1060). A button
//!   then runs the headless entry point `notification`, or waits for the next start.
//!   From Android 13 the person must allow notifications: the first one asks them, and the
//!   application's manifest must ask for `android.permission.POST_NOTIFICATIONS` — for
//!   cargo-apk, `[[package.metadata.android.uses_permission]]` with that name — or the system
//!   refuses without asking, and `show` says why. A notification stays in the shade until the
//!   person does something with it, so `show` may wait a long time there.
//! - **The Web**: the browser's notifications, through [`show_async`](SystemNotification::show_async)
//!   — a page cannot block (milestone 704). The first asks the person for the page's permission;
//!   some browsers only put the question after a click of theirs, so show the first from a press.
//!   A page's notification has no buttons and no picture (those need a service worker): it is
//!   shown without them, with the tab's icon. A click focuses the page.
//!
//! Behind the `notifications` feature, on the desktop, Android and the Web.

use std::fmt;
#[cfg(desktop)]
use std::path::Path;
use std::path::PathBuf;
#[cfg(desktop)]
use std::sync::{Arc, Mutex, Weak};

#[cfg(desktop)]
use winit::window::Window;

/// A notification from the application, described: its title, the text under it, its buttons,
/// a picture and whether it makes a sound. Shown by [`show`](Self::show), from a background
/// thread.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemNotification {
    pub(crate) title: String,
    pub(crate) body: String,
    /// `(id, label)`, in order.
    pub(crate) buttons: Vec<(String, String)>,
    /// The ids of those that open the application.
    pub(crate) opening: Vec<String>,
    pub(crate) image: Option<PathBuf>,
    pub(crate) silent: bool,
    pub(crate) data: String,
    pub(crate) key: Option<String>,
}

/// What the person did with a [`SystemNotification`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationResponse {
    /// They clicked the notification itself. The application's window has been brought
    /// forward.
    Clicked,
    /// They pressed one of its [buttons](SystemNotification::button): its id. The window is left
    /// where it is — a button such as *Snooze* is answered without coming back — unless it is an
    /// [opening one](SystemNotification::opening_button).
    Button(String),
    /// It went away without a click: dismissed, or taken off the screen by the system.
    Closed,
}

/// Why a [`SystemNotification`] could not be shown: the system refused it, there is no
/// notification server to show it, or it was asked for on the interface's thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationError(pub(crate) String);

impl fmt::Display for NotificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotificationError {}

impl SystemNotification {
    /// A notification titled `title`, with no text under it.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }

    /// The text under the title.
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }

    /// Adds a button labelled `label`, after any added before; a press answers
    /// [`NotificationResponse::Button`] with its `id`.
    ///
    /// Windows shows up to five side by side, Android three, Linux as many as the desktop's
    /// notification server offers, and macOS one: with several, a menu of them on its single
    /// button.
    pub fn button(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        self.buttons.push((id.into(), label.into()));
        self
    }

    /// Adds a button that also **brings the application forward**, or opens it when it was closed:
    /// *Reply*, *Show* (milestone 1060). Otherwise as [`button`](Self::button), and in the same
    /// row. On Android only such a button may show the application: the system refuses it to an
    /// application that asks later, by itself.
    pub fn opening_button(self, id: impl Into<String>, label: impl Into<String>) -> Self {
        let id = id.into();
        let mut with = self.button(id.clone(), label);
        with.opening.push(id);
        with
    }

    /// Whether `button` opens the application.
    #[cfg_attr(web, allow(dead_code))]
    pub(crate) fn opens(&self, button: &str) -> bool {
        self.opening.iter().any(|id| id == button)
    }

    /// A picture shown in the notification: the full path of a PNG or JPEG file. Windows shows
    /// it under the text, macOS beside it, and Linux where its notification server puts one.
    pub fn image(mut self, path: impl Into<PathBuf>) -> Self {
        self.image = Some(path.into());
        self
    }

    /// Shows it **without a sound**. By default a notification makes the system's own sound for
    /// one, as every other application's does.
    pub fn silent(mut self) -> Self {
        self.silent = true;
        self
    }

    /// What the application is told of a click that comes once it was closed: which conversation or
    /// which task it is about, in a few hundred characters at most (milestone 1059). It comes to
    /// [`Application::on_notification`](crate::Application::on_notification), on Windows and
    /// Android. The text is kept by the system beside the notification: no secret belongs there.
    pub fn data(mut self, data: impl Into<String>) -> Self {
        self.data = data.into();
        self
    }

    /// Of the notifications with one key, **only the last stays** (milestone 1061): one for a
    /// conversation, say. The one before goes away as if the person had dismissed it, even one an
    /// earlier run of the application showed. [`dismiss`](Self::dismiss) takes it away by its key.
    /// macOS keeps them all.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Takes away the notification shown with this [`key`](Self::key) (milestone 1061): the person
    /// has read the message in the application, or on another device. Whoever waits for it is
    /// answered [`Closed`](NotificationResponse::Closed). Nothing happens when there is none.
    ///
    /// Also takes away a [`JobNotification`](crate::JobNotification) of that key. On the Web, only
    /// one this page showed.
    ///
    /// # Errors
    ///
    /// On macOS, always: there only the person takes a notification away.
    pub fn dismiss(key: &str) -> Result<(), NotificationError> {
        #[cfg(windows)]
        return crate::notification_windows::dismiss(key);
        #[cfg(all(desktop, not(windows), not(target_os = "macos")))]
        return crate::notification_linux::dismiss(key);
        #[cfg(android)]
        return crate::android_notification::dismiss(key);
        #[cfg(web)]
        {
            crate::notification_web::dismiss(key);
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            let _ = key;
            Err(NotificationError(
                "macOS leaves it to the person to take a notification away".into(),
            ))
        }
    }

    /// Shows the notification and waits for its answer **without blocking**: the call for the
    /// Web, where nothing may block, and for `Command::perform_async` or a component's
    /// `spawn_async` on every platform. Natively it is [`show`](Self::show), moved to a thread
    /// made for waiting.
    pub async fn show_async(self) -> Result<NotificationResponse, NotificationError> {
        #[cfg(web)]
        {
            log::debug!("notification {:?}: showing", self.title);
            let answer = crate::notification_web::show(&self).await;
            log::debug!("notification {:?}: {answer:?}", self.title);
            answer
        }
        #[cfg(not(web))]
        {
            blocking::unblock(move || self.show()).await
        }
    }

    /// Shows the notification and **waits** until the person clicks it or it goes away. A
    /// click also brings the application's window forward. Not on the Web, where nothing may
    /// block: [`show_async`](Self::show_async) is the call there.
    #[cfg(not(web))]
    pub fn show(self) -> Result<NotificationResponse, NotificationError> {
        if crate::interface_thread::current() {
            let error = "SystemNotification::show was called on the interface's thread, which \
                         it would stop: call it from Command::perform, or from spawn in a \
                         component";
            log::error!("{error}");
            return Err(NotificationError(error.to_owned()));
        }
        log::debug!("notification {:?}: showing", self.title);
        #[cfg(android)]
        let answer = crate::android_notification::show(&self)?;
        #[cfg(desktop)]
        let answer = self.show_desktop()?;
        log::debug!("notification {:?}: {answer:?}", self.title);
        Ok(answer)
    }

    /// Shows it through the desktop's library, and brings the window forward on a click.
    #[cfg(desktop)]
    fn show_desktop(&self) -> Result<NotificationResponse, NotificationError> {
        #[cfg(windows)]
        let answer = crate::notification_windows::show(self)?;
        #[cfg(not(windows))]
        let answer = {
            let error = |e: notify_rust::error::Error| NotificationError(e.to_string());
            let mut answer = NotificationResponse::Closed;
            let shown = self.shown().map_err(error)?;
            #[cfg(not(target_os = "macos"))]
            let id = shown.id();
            shown
                .wait_for_response(|platform: &notify_rust::NotificationResponse| {
                    answer = response(platform);
                })
                .map_err(error)?;
            #[cfg(not(target_os = "macos"))]
            if let Some(key) = &self.key {
                crate::notification_linux::forget(key, id);
            }
            answer
        };
        let forward = match &answer {
            NotificationResponse::Clicked => true,
            NotificationResponse::Button(id) => self.opens(id),
            NotificationResponse::Closed => false,
        };
        if forward {
            raise();
        }
        Ok(answer)
    }

    /// Shows it through the desktop's library without waiting for an answer: what a
    /// background job does, with no window to bring forward (milestone 828).
    #[cfg(desktop)]
    pub(crate) fn post_desktop(&self) -> Result<(), NotificationError> {
        #[cfg(windows)]
        return crate::notification_windows::post(self, None);
        #[cfg(not(windows))]
        self.shown()
            .map(drop)
            .map_err(|e| NotificationError(e.to_string()))
    }

    /// Shows it through the desktop's library, in the place of the one with its key.
    #[cfg(all(desktop, not(windows)))]
    fn shown(&self) -> Result<notify_rust::NotificationHandle, notify_rust::error::Error> {
        #[cfg(not(target_os = "macos"))]
        if let Some(key) = &self.key {
            // Not `replaces_id`: a desktop then changes the one it has without a word.
            if let Err(why) = Self::dismiss(key) {
                log::debug!("notification {:?}: {why}", self.title);
            }
        }
        let shown = self.native().show()?;
        #[cfg(not(target_os = "macos"))]
        if let Some(key) = &self.key {
            crate::notification_linux::keep(key, shown.id());
        }
        Ok(shown)
    }

    /// Shows it without waiting (milestone 1058). A click, at once or later, brings the window or
    /// starts the application, and gives `key` to
    /// [`__notification_clicks`](crate::__notification_clicks). What `frus-push` is built on.
    #[cfg(windows)]
    #[doc(hidden)]
    pub fn __post(&self, key: &str) -> Result<(), NotificationError> {
        crate::notification_windows::post(self, Some(key))
    }

    /// The notification, for the desktop's library.
    #[cfg(all(desktop, not(windows)))]
    fn native(&self) -> notify_rust::Notification {
        let sender = sender();
        let mut native = notify_rust::Notification::new();
        native.summary(&self.title).body(&self.body);
        for (id, label) in &self.buttons {
            native.action(&format!("{BUTTON}{id}"), label);
        }
        if let Some(image) = &self.image {
            native.image_path(&image.to_string_lossy());
        }
        if let Some(sound) = sound(self.silent) {
            native.sound_name(sound);
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        if self.silent {
            native.hint(notify_rust::Hint::SuppressSound(true));
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            // A click on the notification itself is the action named "default", which the
            // server only offers when it is listed.
            native.action("default", "Open");
            if let Some(sender) = &sender {
                native.appname(&sender.name);
                if let Some(icon) = sender.icon_file() {
                    native.icon(&icon.to_string_lossy());
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            let _ = &sender;
            // Started from the Finder or the Dock, the bundle's identifier is in the
            // environment; elsewhere the library's default stands.
            if let Ok(bundle) = std::env::var("__CFBundleIdentifier") {
                let _ = notify_rust::set_application(&bundle);
            }
        }
        native
    }
}

#[cfg_attr(web, allow(dead_code))]
/// What a button's id is sent as: marked, so that no id an application chooses can be taken for
/// the click on the notification itself, which Linux names `default`.
const BUTTON: &str = "button:";

/// The button an action names, when it is a marked one.
#[cfg_attr(web, allow(dead_code))]
pub(crate) fn button(action: &str) -> Option<NotificationResponse> {
    action
        .strip_prefix(BUTTON)
        .map(|id| NotificationResponse::Button(id.to_owned()))
}

/// What the person did with a notification that left the shade, from what was recorded for it:
/// a button, a dismissal, or — nothing recorded — a click, which is the one answer Android
/// sends no word of.
#[cfg_attr(not(android), allow(dead_code))]
pub(crate) fn left_the_shade(recorded: Option<&str>) -> NotificationResponse {
    match recorded {
        None => NotificationResponse::Clicked,
        Some(action) => button(action).unwrap_or(NotificationResponse::Closed),
    }
}

/// What the person did, from what the system reported: a marked action is a button, a close is a
/// close, and anything else a click on the notification.
#[cfg(all(desktop, not(windows)))]
fn response(platform: &notify_rust::NotificationResponse) -> NotificationResponse {
    use notify_rust::NotificationResponse as Platform;
    match platform {
        Platform::Closed(_) => NotificationResponse::Closed,
        Platform::Action(action) => button(action).unwrap_or(NotificationResponse::Clicked),
        _ => NotificationResponse::Clicked,
    }
}

/// The sound named for a notification: the system's own, or none when it is `silent`. Linux
/// names none either way — its notification server plays its own, and is told to keep quiet by
/// a hint — while left unnamed, a macOS one is silent.
#[cfg(all(desktop, not(windows)))]
fn sound(silent: bool) -> Option<&'static str> {
    if silent || cfg!(not(target_os = "macos")) {
        None
    } else {
        Some("NSUserNotificationDefaultSoundName")
    }
}

/// Who sends the notifications: the application, as its window presents it.
#[cfg(desktop)]
#[derive(Clone, Debug)]
pub(crate) struct Sender {
    /// The window's title. macOS names the sender from the bundle instead.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(crate) name: String,
    /// The application's icon, as a PNG.
    icon: Option<Vec<u8>>,
}

#[cfg(desktop)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
impl Sender {
    /// The icon written to the application's cache folder, where the system can read it; `None`
    /// without an icon or a cache folder.
    pub(crate) fn icon_file(&self) -> Option<PathBuf> {
        whole(&folder()?.join(ICON), self.icon.as_deref()?)
    }

    /// Kept for the runs without a window, which have no title or icon of their own to send
    /// a notification under (milestone 1055).
    fn keep(&self, folder: &Path) {
        let icon = folder.join(ICON);
        let kept = match &self.icon {
            Some(png) => whole(&icon, png).is_some(),
            None => std::fs::remove_file(&icon).is_ok() || !icon.exists(),
        };
        if whole(&folder.join(NAME), self.name.as_bytes()).is_none() || !kept {
            log::debug!("notifications: the application's name and icon could not be kept");
        }
    }

    /// The one the last window kept, or the program's name when none did.
    fn kept(folder: Option<&Path>, program: &str) -> Self {
        let read = |name| std::fs::read(folder?.join(name)).ok();
        Self {
            name: read(NAME)
                .and_then(|name| String::from_utf8(name).ok())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| program.to_owned()),
            icon: read(ICON),
        }
    }
}

#[cfg(desktop)]
const NAME: &str = "notification-name.txt";
#[cfg(desktop)]
const ICON: &str = "notification-icon.png";

/// A name for `key`, always the same one, short and with no character a file or Windows refuses.
#[cfg(desktop)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn mark(key: &str) -> String {
    format!("{:032x}", fingerprint(key.bytes()))
}

/// FNV-1a on 128 bits.
#[cfg(desktop)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn fingerprint(bytes: impl Iterator<Item = u8>) -> u128 {
    bytes.fold(0x6c62272e07bb014262b821756295c58d_u128, |hash, byte| {
        (hash ^ u128::from(byte)).wrapping_mul(0x0000000001000000000000000000013b)
    })
}

/// The application's cache folder.
#[cfg(desktop)]
pub(crate) fn folder() -> Option<PathBuf> {
    crate::cache_dir::desktop(
        std::env::consts::OS,
        |name| std::env::var_os(name),
        std::env::current_exe().ok()?.file_stem()?,
    )
}

/// The file at `path`, holding `bytes`: written only when it does not already.
#[cfg(desktop)]
fn whole(path: &Path, bytes: &[u8]) -> Option<PathBuf> {
    if std::fs::read(path).ok().as_deref() != Some(bytes) {
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(path, bytes).ok()?;
    }
    Some(path.to_owned())
}

/// Who sends a notification now: the window's application or, with no window, what the last
/// one kept.
#[cfg(desktop)]
pub(crate) fn sender() -> Option<Sender> {
    if let Some(sender) = SENDER.lock().ok()?.clone() {
        return Some(sender);
    }
    let exe = std::env::current_exe().ok()?;
    let program = exe.file_stem()?.to_string_lossy();
    Some(Sender::kept(folder().as_deref(), &program))
}

#[cfg(desktop)]
static SENDER: Mutex<Option<Sender>> = Mutex::new(None);

/// The application's window, which a click on a notification brings forward. On Android the
/// system opens the application itself.
#[cfg(desktop)]
static WINDOW: Mutex<Weak<Window>> = Mutex::new(Weak::new());

/// Brings the window forward, at once: the application may have nothing to do with the click,
/// and send its interface no message (milestone 1055). Called from the thread that waited for
/// the click, never the interface's, which does what is asked here.
#[cfg(desktop)]
pub(crate) fn raise() {
    let Some(window) = WINDOW.lock().ok().and_then(|window| window.upgrade()) else {
        return;
    };
    window.set_minimized(false);
    // A window still minimised cannot take the focus.
    for _ in 0..20 {
        if window.is_minimized() != Some(true) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    window.focus_window();
}

/// Brings the event loop round, which gives the application what came on another thread.
#[cfg(windows)]
pub(crate) fn wake() {
    if let Some(window) = WINDOW.lock().ok().and_then(|window| window.upgrade()) {
        window.request_redraw();
    }
}

/// Whether this process has the application's window.
#[cfg(windows)]
pub(crate) fn has_window() -> bool {
    WINDOW.lock().is_ok_and(|window| window.upgrade().is_some())
}

/// The application's window exists: notifications are sent under its title and icon.
#[cfg(desktop)]
pub(crate) fn window_made(window: &Arc<Window>, title: &str, icon: Option<&[u8]>) {
    let sender = Sender {
        name: title.to_owned(),
        icon: icon.map(<[u8]>::to_vec),
    };
    // Only an application with entry points runs without a window.
    if crate::headless::has_entries() {
        if let Some(folder) = folder() {
            sender.keep(&folder);
        }
    }
    if let Ok(mut slot) = WINDOW.lock() {
        *slot = Arc::downgrade(window);
    }
    if let Ok(mut slot) = SENDER.lock() {
        *slot = Some(sender);
    }
    #[cfg(windows)]
    crate::notification_windows::window_made();
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;

    /// **The description is kept as given.**
    #[test]
    fn the_description_is_kept() {
        let notification = SystemNotification::new("Water the plants").body("Due today");
        assert_eq!(notification.title, "Water the plants");
        assert_eq!(notification.body, "Due today");
        assert_eq!(SystemNotification::new("Done").body, "");
    }

    /// **A key has one mark**, unlike another's.
    #[test]
    fn a_key_has_one_mark() {
        assert_eq!(mark("conversation-42"), mark("conversation-42"));
        assert_ne!(mark("conversation-42"), mark("Conversation-42"));
        assert_eq!(mark("").len(), 32);
        let keyed = SystemNotification::new("Ana").key("conversation-42");
        assert_eq!(keyed.key.as_deref(), Some("conversation-42"));
    }

    /// **A run without a window sends under the name and icon the last window had.**
    #[test]
    fn the_sender_is_kept_for_the_runs_without_a_window() {
        let folder = std::env::temp_dir().join(format!("frus-sender-{}", std::process::id()));
        let kept = || {
            let sender = Sender::kept(Some(&folder), "plants");
            (sender.name, sender.icon)
        };
        assert_eq!(kept(), ("plants".into(), None));
        let mut sender = Sender {
            name: "Water the plants".into(),
            icon: Some(vec![1, 2, 3]),
        };
        sender.keep(&folder);
        assert_eq!(kept(), ("Water the plants".into(), Some(vec![1, 2, 3])));
        // The icon goes with the application that no longer has one.
        sender.icon = None;
        sender.keep(&folder);
        assert_eq!(kept(), ("Water the plants".into(), None));
        assert_eq!(Sender::kept(None, "plants").name, "plants");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// **Buttons keep their order, and the picture and the silence are kept.**
    #[test]
    fn buttons_picture_and_silence_are_kept() {
        let notification = SystemNotification::new("Water the plants")
            .button("done", "Done")
            .button("snooze", "Later")
            .image("/pictures/plant.png")
            .silent();
        assert_eq!(
            notification.buttons,
            vec![
                ("done".to_owned(), "Done".to_owned()),
                ("snooze".to_owned(), "Later".to_owned()),
            ]
        );
        assert_eq!(
            notification.image,
            Some(PathBuf::from("/pictures/plant.png"))
        );
        assert!(notification.silent);
        assert!(!notification.opens("done"));
        let reply = notification.opening_button("reply", "Reply");
        assert_eq!(reply.buttons[2], ("reply".to_owned(), "Reply".to_owned()));
        assert!(reply.opens("reply") && !reply.opens("done"));
        let plain = SystemNotification::new("Done");
        assert!(plain.buttons.is_empty() && plain.image.is_none() && !plain.silent);
    }

    /// **A close is a close, a marked action a button, and anything else a click**: the
    /// notification itself, Linux's `default` action and a reply are all the person acting on
    /// the notification.
    #[cfg(not(windows))]
    #[test]
    fn what_the_system_reports_is_read() {
        use notify_rust::{CloseReason, NotificationResponse as Platform};
        assert_eq!(response(&Platform::Default), NotificationResponse::Clicked);
        assert_eq!(
            response(&Platform::Action("default".into())),
            NotificationResponse::Clicked
        );
        assert_eq!(
            response(&Platform::Action(format!("{BUTTON}snooze"))),
            NotificationResponse::Button("snooze".into())
        );
        // An id that looks like the click on the notification is still the button's.
        assert_eq!(
            response(&Platform::Action(format!("{BUTTON}default"))),
            NotificationResponse::Button("default".into())
        );
        assert_eq!(
            response(&Platform::Reply("ok".into())),
            NotificationResponse::Clicked
        );
        for reason in [
            CloseReason::Expired,
            CloseReason::Dismissed,
            CloseReason::CloseAction,
            CloseReason::Other(4),
        ] {
            assert_eq!(
                response(&Platform::Closed(reason)),
                NotificationResponse::Closed
            );
        }
    }

    /// **On the interface's thread a notification is refused** with an error, before anything
    /// reaches the system.
    #[test]
    fn the_interface_thread_is_refused() {
        if !crate::interface_thread::claim_for_test() {
            return; // another test claimed it first: nothing to check from here
        }
        let refused = SystemNotification::new("Never shown").show();
        assert!(
            refused
                .as_ref()
                .is_err_and(|e| e.to_string().contains("Command::perform")),
            "{refused:?}"
        );
    }

    /// **What Android recorded is read**: nothing is a click, `closed` a dismissal, a marked
    /// id a button, and anything else a dismissal rather than a click it was not.
    #[test]
    fn what_left_the_shade_is_read() {
        assert_eq!(left_the_shade(None), NotificationResponse::Clicked);
        assert_eq!(left_the_shade(Some("closed")), NotificationResponse::Closed);
        assert_eq!(
            left_the_shade(Some(&format!("{BUTTON}done"))),
            NotificationResponse::Button("done".into())
        );
        assert_eq!(left_the_shade(Some("other")), NotificationResponse::Closed);
    }

    /// **A notification makes the system's sound unless it is silent**: named on macOS,
    /// where an unnamed one is silent, and left to the server on Linux.
    #[cfg(not(windows))]
    #[test]
    fn the_systems_sound_unless_silent() {
        assert_eq!(sound(true), None);
        let expected = if cfg!(target_os = "macos") {
            Some("NSUserNotificationDefaultSoundName")
        } else {
            None
        };
        assert_eq!(sound(false), expected);
    }
}

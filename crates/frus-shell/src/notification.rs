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
//!   one key named after the program, with its name and an icon kept in its cache folder). A
//!   click on the toast while it is on the screen comes back; one in the notification centre
//!   later does not, as nothing is registered to start the program again. In an MSIX package
//!   the system has the name and the icon already, and nothing is recorded.
//! - **macOS**: the system's notifications, as the application's bundle. A program run
//!   outside a bundle is shown as the Finder, which is how macOS attributes it.
//! - **Linux**: the desktop's notification server, over D-Bus; with no server running,
//!   [`show`](SystemNotification::show) returns the error.
//! - **Android**: the system's notifications, under the application's own name and icon, in a
//!   channel the person can tune in the settings (milestone 703). A click opens the application.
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
    pub(crate) image: Option<PathBuf>,
    pub(crate) silent: bool,
}

/// What the person did with a [`SystemNotification`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationResponse {
    /// They clicked the notification itself. The application's window has been brought
    /// forward.
    Clicked,
    /// They pressed one of its [buttons](SystemNotification::button): its id. The window is left
    /// where it is — a button such as *Snooze* is answered without coming back — and the
    /// application brings itself forward when the button says to.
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
        let error = |e: notify_rust::error::Error| NotificationError(e.to_string());
        let mut answer = NotificationResponse::Closed;
        #[cfg(windows)]
        if windows::packaged().is_some() {
            answer = windows::toast(self, true)?;
            if answer == NotificationResponse::Clicked {
                raise();
            }
            return Ok(answer);
        }
        self.native()
            .show()
            .map_err(error)?
            .wait_for_response(|platform: &notify_rust::NotificationResponse| {
                answer = response(platform);
            })
            .map_err(error)?;
        if answer == NotificationResponse::Clicked {
            raise();
        }
        Ok(answer)
    }

    /// Shows it through the desktop's library without waiting for an answer: what a
    /// background job does, with no window to bring forward (milestone 828).
    #[cfg(desktop)]
    pub(crate) fn post_desktop(&self) -> Result<(), NotificationError> {
        #[cfg(windows)]
        if windows::packaged().is_some() {
            return windows::toast(self, false).map(drop);
        }
        self.native()
            .show()
            .map(drop)
            .map_err(|e| NotificationError(e.to_string()))
    }

    /// The notification, for the desktop's library.
    #[cfg(desktop)]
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
        #[cfg(windows)]
        if let Some(id) = sender.as_ref().and_then(windows::registered) {
            native.app_id(&id);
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
#[cfg(desktop)]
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
/// a hint — while left unnamed, a Windows toast is silent and a macOS one too.
#[cfg(desktop)]
fn sound(silent: bool) -> Option<&'static str> {
    if silent || cfg!(not(any(windows, target_os = "macos"))) {
        None
    } else if cfg!(windows) {
        Some("Default")
    } else {
        Some("NSUserNotificationDefaultSoundName")
    }
}

/// Who sends the notifications: the application, as its window presents it.
#[cfg(desktop)]
#[derive(Clone, Debug)]
struct Sender {
    /// The window's title. macOS names the sender from the bundle instead.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    name: String,
    /// The application's icon, as a PNG.
    icon: Option<Vec<u8>>,
}

#[cfg(desktop)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
impl Sender {
    /// The icon written to the application's cache folder, where the system can read it; `None`
    /// without an icon or a cache folder.
    fn icon_file(&self) -> Option<PathBuf> {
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

/// The application's cache folder.
#[cfg(desktop)]
fn folder() -> Option<PathBuf> {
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
fn sender() -> Option<Sender> {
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
fn raise() {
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
}

/// The sender's identity on Windows, which a toast cannot be shown without.
#[cfg(windows)]
mod windows {
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};

    use super::{NotificationError, NotificationResponse, Sender, SystemNotification};

    /// Shows a notification of a program in a package (milestone 1057), under the name and icon
    /// Windows has of it; `wait` is until the person clicks it or it goes away.
    ///
    /// The library the others go through has no `activationType`, and without it Windows starts
    /// the program once more for a click, beside the process that waits for it.
    pub(super) fn toast(
        notification: &SystemNotification,
        wait: bool,
    ) -> Result<NotificationResponse, NotificationError> {
        let failed = |why: ::windows::core::Error| NotificationError(why.to_string());
        let (sender, answers) = std::sync::mpsc::channel();
        let shown = show(&toast_xml(notification), sender).map_err(failed)?;
        let answer = if wait {
            answers.recv().ok()
        } else {
            // Windows takes it on a thread of its own, and the process may be about to end.
            std::thread::sleep(std::time::Duration::from_millis(10));
            None
        };
        drop(shown);
        Ok(answer.unwrap_or(NotificationResponse::Closed))
    }

    /// The toast: dropped, it is no longer listened to.
    fn show(
        xml: &str,
        answers: std::sync::mpsc::Sender<NotificationResponse>,
    ) -> ::windows::core::Result<::windows::UI::Notifications::ToastNotification> {
        use ::windows::core::{IInspectable, Interface, Ref, HSTRING};
        use ::windows::Data::Xml::Dom::XmlDocument;
        use ::windows::Foundation::TypedEventHandler;
        use ::windows::UI::Notifications::{
            ToastActivatedEventArgs, ToastDismissedEventArgs, ToastNotification,
            ToastNotificationManager,
        };

        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        let gone = answers.clone();
        toast.Activated(&TypedEventHandler::new(
            move |_, event: Ref<IInspectable>| {
                let button = event
                    .as_ref()
                    .and_then(|event| event.cast::<ToastActivatedEventArgs>().ok())
                    .and_then(|event| event.Arguments().ok())
                    .and_then(|argument| super::button(&argument.to_string_lossy()));
                let _ = answers.send(button.unwrap_or(NotificationResponse::Clicked));
                Ok(())
            },
        ))?;
        toast.Dismissed(&TypedEventHandler::new(
            move |_, _: Ref<ToastDismissedEventArgs>| {
                let _ = gone.send(NotificationResponse::Closed);
                Ok(())
            },
        ))?;
        ToastNotificationManager::CreateToastNotifier()?.Show(&toast)?;
        Ok(toast)
    }

    /// What Windows is told to show.
    pub(super) fn toast_xml(notification: &SystemNotification) -> String {
        let text = |text: &str| {
            // XML has no way to write the other control characters.
            text.replace(|c: char| c.is_control() && !"\t\n\r".contains(c), "")
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        };
        let image = notification.image.as_ref().map_or(String::new(), |image| {
            format!(
                r#"<image src="file:///{}"/>"#,
                text(&image.to_string_lossy())
            )
        });
        let buttons: String = notification
            .buttons
            .iter()
            .map(|(id, label)| {
                format!(
                    r#"<action content="{}" arguments="{}{}" activationType="background"/>"#,
                    text(label),
                    super::BUTTON,
                    text(id)
                )
            })
            .collect();
        let silent = if notification.silent {
            r#"<audio silent="true"/>"#
        } else {
            ""
        };
        format!(
            "<toast activationType=\"background\"><visual><binding template=\"ToastGeneric\">\
             {image}<text>{}</text><text>{}</text></binding></visual>\
             <actions>{buttons}</actions>{silent}</toast>",
            text(&notification.title),
            text(&notification.body)
        )
    }

    /// The application's identity, recorded under the current user the first time it is
    /// needed in this run; `None` when it could not be.
    pub(super) fn registered(sender: &Sender) -> Option<String> {
        static ID: OnceLock<Option<String>> = OnceLock::new();
        ID.get_or_init(|| {
            let exe = std::env::current_exe().ok()?;
            let id = app_id(&exe.file_stem()?.to_string_lossy());
            let icon = sender.icon_file();
            let mut values = vec![("DisplayName", sender.name.clone())];
            if let Some(icon) = icon {
                values.push(("IconUri", icon.to_string_lossy().into_owned()));
            }
            match write(&format!(r"Software\Classes\AppUserModelId\{id}"), &values) {
                Ok(()) => Some(id),
                Err(status) => {
                    log::warn!("notifications: could not record the application ({status})");
                    None
                }
            }
        })
        .clone()
    }

    /// The identity the package of this process gives it; `None` outside of a package.
    pub(super) fn packaged() -> Option<String> {
        use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentApplicationUserModelId;

        // `APPLICATION_USER_MODEL_ID_MAX_LENGTH`, its NUL included.
        let mut id = [0_u16; 130];
        let mut length = id.len() as u32;
        // SAFETY: a live buffer of the length given, which the call sets to what it wrote.
        let status = unsafe { GetCurrentApplicationUserModelId(&mut length, id.as_mut_ptr()) };
        (status == ERROR_SUCCESS)
            .then(|| String::from_utf16_lossy(&id[..(length as usize).saturating_sub(1)]))
    }

    /// The identity a program is recorded under: `frus.app.` and its name, kept to the
    /// characters such an identity may hold.
    pub(super) fn app_id(program: &str) -> String {
        let name: String = program
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .take(100)
            .collect();
        format!("frus.app.{name}")
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// Writes `values` as strings under `HKEY_CURRENT_USER\path`, creating the key.
    fn write(path: &str, values: &[(&str, String)]) -> Result<(), u32> {
        let path = wide(path);
        for (name, value) in values {
            let data = wide(value);
            // SAFETY: the key, name and data are live, NUL-terminated wide strings, and the
            // size is the data's in bytes, its NUL included.
            let status = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    wide(name).as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                )
            };
            if status != ERROR_SUCCESS {
                return Err(status);
            }
        }
        Ok(())
    }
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
        let plain = SystemNotification::new("Done");
        assert!(plain.buttons.is_empty() && plain.image.is_none() && !plain.silent);
    }

    /// **A close is a close, a marked action a button, and anything else a click**: the
    /// notification itself, Linux's `default` action and a reply are all the person acting on
    /// the notification.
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

    /// **A notification makes the system's sound unless it is silent**: named on Windows and
    /// macOS, where an unnamed one is silent, and left to the server on Linux.
    #[test]
    fn the_systems_sound_unless_silent() {
        assert_eq!(sound(true), None);
        let expected = if cfg!(windows) {
            Some("Default")
        } else if cfg!(target_os = "macos") {
            Some("NSUserNotificationDefaultSoundName")
        } else {
            None
        };
        assert_eq!(sound(false), expected);
    }

    /// **A packaged program's toast is Windows' own XML**: whatever the text holds, and with the
    /// clicks left to the process that waits for them.
    #[cfg(windows)]
    #[test]
    fn a_toast_is_xml_whatever_it_says() {
        use ::windows::core::HSTRING;
        use ::windows::Data::Xml::Dom::XmlDocument;

        let notification = SystemNotification::new("a < b & \"c\"\u{1}")
            .body("été\n]]>")
            .button("yes\"", "Yes & no")
            .image("C:/a & b.png")
            .silent();
        let document = XmlDocument::new().unwrap();
        document
            .LoadXml(&HSTRING::from(windows::toast_xml(&notification)))
            .unwrap();
        let find = |path: &str| {
            let node = document.SelectSingleNode(&HSTRING::from(path)).unwrap();
            node.InnerText().unwrap().to_string_lossy()
        };
        assert_eq!(find("/toast/@activationType"), "background");
        assert_eq!(find("//text[1]"), "a < b & \"c\"");
        assert_eq!(find("//text[2]"), "été\n]]>");
        assert_eq!(find("//image/@src"), "file:///C:/a & b.png");
        assert_eq!(find("//action/@content"), "Yes & no");
        assert_eq!(find("//action/@arguments"), "button:yes\"");
        assert_eq!(find("//action/@activationType"), "background");
        assert_eq!(find("//audio/@silent"), "true");
    }

    /// **The Windows identity holds only what one may**: the program's name, with anything
    /// else made a dash, under the framework's prefix.
    #[cfg(windows)]
    #[test]
    fn the_identity_is_the_programs_name() {
        assert_eq!(windows::packaged(), None, "tests are not in a package");
        assert_eq!(windows::app_id("frus-demo"), "frus.app.frus-demo");
        assert_eq!(windows::app_id("my app.v2"), "frus.app.my-app-v2");
        assert_eq!(windows::app_id(&"x".repeat(300)).len(), 109);
    }
}

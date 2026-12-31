// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Notifications on Windows: toasts, and the clicks on them, at once or hours later in the
//! notification centre (milestone 1058).
//!
//! Windows tells of a click through COM. The application's window answers for a class of its own
//! (`INotificationActivationCallback`); when no window does, Windows starts the program, with
//! `--frus-notification`, and tells the window it opens. A program in a package is known by its
//! manifest, another by two keys of the registry.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender as Answers};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use windows::core::{
    implement, IInspectable, IUnknown, Interface, Ref, BOOL, GUID, HSTRING, PCWSTR,
};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::Com::{
    CoIncrementMTAUsage, CoInitializeEx, CoRegisterClassObject, IClassFactory, IClassFactory_Impl,
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, REGCLS_MULTIPLEUSE,
};
use windows::Win32::UI::Notifications::{
    INotificationActivationCallback, INotificationActivationCallback_Impl,
    NOTIFICATION_USER_INPUT_DATA,
};
use windows::UI::Notifications::{
    ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs, ToastNotification,
    ToastNotificationManager,
};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};

use crate::notification::{
    fingerprint, mark, raise, sender, wake, NotificationError, NotificationResponse, Sender,
    SystemNotification,
};

/// Windows keeps this many notifications of one application in its centre, and drops the oldest
/// without a word: no more are waited for.
const MOST: usize = 20;

/// The group of the notifications with a key, in Windows' centre.
const KEYED: &str = "frus";

/// The argument Windows starts the program with, for a click. Also in the manifest
/// `frus build installer --format msix` writes.
const ARGUMENT: &str = "--frus-notification";

/// Who the application is for Windows.
struct Identity {
    /// Its application user model id.
    id: String,
    /// The COM class a click is told to.
    class: u128,
    packaged: bool,
}

/// A notification someone waits for the answer of.
struct Waited {
    id: String,
    /// What Windows has its key as.
    tag: Option<String>,
    answer: Answers<NotificationResponse>,
    /// Listened to for as long as it is kept.
    _toast: ToastNotification,
}

static WAITED: Mutex<Vec<Waited>> = Mutex::new(Vec::new());

fn waited() -> MutexGuard<'static, Vec<Waited>> {
    WAITED.lock().unwrap_or_else(|lock| lock.into_inner())
}

fn answer(id: &str, response: NotificationResponse) -> bool {
    let mut waited = waited();
    let Some(at) = waited.iter().position(|waited| waited.id == id) else {
        return false;
    };
    let _ = waited.remove(at).answer.send(response);
    true
}

/// Nobody waits any more for the one with this tag, which is gone.
fn gone(tag: &str) {
    waited().retain(|waited| {
        let stays = waited.tag.as_deref() != Some(tag);
        if !stays {
            let _ = waited.answer.send(NotificationResponse::Closed);
        }
        stays
    });
}

/// Takes away the notification with this key, from the screen or the notification centre, whatever
/// run of the application showed it (milestone 1061).
pub(crate) fn dismiss(key: &str) -> Result<(), NotificationError> {
    /// `ERROR_NOT_FOUND`: there is none.
    const NONE: windows::core::HRESULT = windows::core::HRESULT(0x80070490_u32 as i32);

    let identity =
        identity().ok_or_else(|| NotificationError("Windows does not know the program".into()))?;
    let tag = mark(key);
    let removed = ToastNotificationManager::History().and_then(|history| {
        let (tag, group) = (HSTRING::from(&tag), HSTRING::from(KEYED));
        if identity.packaged {
            history.RemoveGroupedTag(&tag, &group)
        } else {
            history.RemoveGroupedTagWithId(&tag, &group, &HSTRING::from(&identity.id))
        }
    });
    gone(&tag);
    match removed {
        Err(why) if why.code() != NONE => Err(NotificationError(why.to_string())),
        _ => Ok(()),
    }
}

/// Shows it and waits for the person: a banner that went to the notification centre can still be
/// clicked there.
pub(crate) fn show(
    notification: &SystemNotification,
) -> Result<NotificationResponse, NotificationError> {
    let (answer, answers) = channel();
    put(notification, None, Some(answer))?;
    Ok(answers.recv().unwrap_or(NotificationResponse::Closed))
}

/// Shows it and returns. A click brings the window, or starts the application, and gives `key`
/// to [`__notification_clicks`]; without a key, it is the application's to hear.
pub(crate) fn post(
    notification: &SystemNotification,
    key: Option<&str>,
) -> Result<(), NotificationError> {
    put(notification, key, None)?;
    // Windows takes it on a thread of its own, and the process may be about to end.
    std::thread::sleep(Duration::from_millis(10));
    Ok(())
}

fn put(
    notification: &SystemNotification,
    key: Option<&str>,
    answers: Option<Answers<NotificationResponse>>,
) -> Result<(), NotificationError> {
    let identity =
        identity().ok_or_else(|| NotificationError("Windows does not know the program".into()))?;
    let id = new_id();
    let tag = notification.key.as_deref().map(mark);
    // Without a window, a click is for the window it opens.
    let served = crate::notification::has_window() && serve();
    let toast = || -> windows::core::Result<ToastNotification> {
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(xml(notification, &id, key)))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        if let Some(tag) = &tag {
            // Windows puts it in the place of the one with this tag.
            toast.SetTag(&HSTRING::from(tag))?;
            toast.SetGroup(&HSTRING::from(KEYED))?;
        }
        let gone = id.clone();
        toast.Dismissed(&TypedEventHandler::new(
            move |_, event: Ref<ToastDismissedEventArgs>| {
                let reason = event.as_ref().and_then(|event| event.Reason().ok());
                // The banner went to the notification centre, where it can still be clicked.
                if !(served && reason == Some(ToastDismissalReason::TimedOut)) {
                    answer(&gone, NotificationResponse::Closed);
                }
                Ok(())
            },
        ))?;
        if !served {
            toast.Activated(&TypedEventHandler::new(
                move |_, event: Ref<IInspectable>| {
                    let argument = event
                        .as_ref()
                        .and_then(|event| event.cast::<ToastActivatedEventArgs>().ok())
                        .and_then(|event| event.Arguments().ok());
                    if let Some(click) =
                        argument.and_then(|text| Click::read(&text.to_string_lossy()))
                    {
                        answer(&click.id, click.response());
                    }
                    Ok(())
                },
            ))?;
        }
        Ok(toast)
    };
    let failed = |why: windows::core::Error| NotificationError(why.to_string());
    let toast = toast().map_err(failed)?;
    if let Some(tag) = &tag {
        gone(tag);
    }
    // Before it is shown: an answer may come at once.
    if let Some(answers) = answers {
        let mut waited = waited();
        if waited.len() == MOST {
            let _ = waited.remove(0).answer.send(NotificationResponse::Closed);
        }
        waited.push(Waited {
            id: id.clone(),
            tag,
            answer: answers,
            _toast: toast.clone(),
        });
    }
    let shown = notifier(identity).and_then(|notifier| notifier.Show(&toast));
    if shown.is_err() {
        waited().retain(|waited| waited.id != id);
    }
    shown.map_err(failed)
}

fn notifier(
    identity: &Identity,
) -> windows::core::Result<windows::UI::Notifications::ToastNotifier> {
    if identity.packaged {
        ToastNotificationManager::CreateToastNotifier()
    } else {
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(&identity.id))
    }
}

/// Unlike any other of this program's, even one an earlier run left in the centre.
fn new_id() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    format!(
        "{:x}-{:x}-{:x}",
        std::process::id(),
        since.map_or(0, |since| since.as_nanos()),
        COUNT.fetch_add(1, Ordering::Relaxed)
    )
}

/// What Windows gives back of a click, which may come to another run of the application.
#[derive(Debug, PartialEq, Eq)]
struct Click {
    id: String,
    /// `text` is a plugin's key, and not the application's data.
    plugin: bool,
    text: String,
    button: Option<String>,
    /// The button brings the application forward.
    opens: bool,
}

impl Click {
    /// `id;<p or a><length of the text>;<text>`, and `b<button>` if it was one, or
    /// `o<button>` if it is one that opens the application.
    fn write(&self) -> String {
        let whose = if self.plugin { 'p' } else { 'a' };
        let kind = if self.opens { 'o' } else { 'b' };
        let button = self.button.as_ref().map(|button| format!("{kind}{button}"));
        format!(
            "{};{whose}{};{}{}",
            self.id,
            self.text.len(),
            self.text,
            button.unwrap_or_default()
        )
    }

    fn read(written: &str) -> Option<Self> {
        let mut parts = written.splitn(3, ';');
        let (id, about, rest) = (parts.next()?, parts.next()?, parts.next()?);
        let plugin = about.starts_with('p');
        let length = about.strip_prefix(['p', 'a'])?.parse().ok()?;
        let (text, button) = rest.split_at_checked(length)?;
        Some(Self {
            id: id.to_owned(),
            plugin,
            text: text.to_owned(),
            button: button.strip_prefix(['b', 'o']).map(str::to_owned),
            opens: button.starts_with('o'),
        })
    }

    fn response(&self) -> NotificationResponse {
        match &self.button {
            Some(button) => NotificationResponse::Button(button.clone()),
            None => NotificationResponse::Clicked,
        }
    }
}

/// What Windows is told to show.
fn xml(notification: &SystemNotification, id: &str, key: Option<&str>) -> String {
    let click = |button: Option<&String>| {
        let click = Click {
            id: id.to_owned(),
            plugin: key.is_some(),
            text: key.unwrap_or(&notification.data).to_owned(),
            button: button.cloned(),
            opens: button.is_some_and(|button| notification.opens(button)),
        };
        click.write()
    };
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
        .map(|(button, label)| {
            format!(
                r#"<action content="{}" arguments="{}"/>"#,
                text(label),
                text(&click(Some(button)))
            )
        })
        .collect();
    let silent = if notification.silent {
        r#"<audio silent="true"/>"#
    } else {
        ""
    };
    format!(
        "<toast launch=\"{}\"><visual><binding template=\"ToastGeneric\">\
         {image}<text>{}</text><text>{}</text></binding></visual>\
         <actions>{buttons}</actions>{silent}</toast>",
        text(&click(None)),
        text(&notification.title),
        text(&notification.body)
    )
}

// --- The clicks ---

/// The clicks nobody waited for, until they are asked for.
struct Clicks {
    told: Option<fn(&str)>,
    before: Vec<String>,
}

static CLICKS: Mutex<Clicks> = Mutex::new(Clicks {
    told: None,
    before: Vec::new(),
});

/// Gives `told` the key of each clicked notification that [`SystemNotification::__post`] showed,
/// in this run of the application or an earlier one: those clicked already, then the next. What
/// `frus-push` is built on.
#[doc(hidden)]
pub fn __notification_clicks(told: fn(&str)) {
    let before = {
        let mut clicks = CLICKS.lock().unwrap_or_else(|lock| lock.into_inner());
        clicks.told = Some(told);
        std::mem::take(&mut clicks.before)
    };
    for key in before {
        told(&key);
    }
}

/// Windows says a notification was clicked.
fn clicked(text: &str) {
    let Some(click) = Click::read(text) else {
        return;
    };
    // Whoever waits brings the window forward, or not: a button leaves it where it is.
    if answer(&click.id, click.response()) {
        return;
    }
    if click.button.is_none() || click.opens {
        raise();
    }
    if !click.plugin {
        crate::notification_click::push(crate::NotificationClick {
            data: click.text,
            button: click.button,
            gathered: Vec::new(),
        });
        wake();
        return;
    }
    let told = {
        let mut clicks = CLICKS.lock().unwrap_or_else(|lock| lock.into_inner());
        if clicks.told.is_none() && clicks.before.len() < MOST {
            clicks.before.push(click.text.clone());
        }
        clicks.told
    };
    if let Some(told) = told {
        told(&click.text);
    }
}

#[implement(INotificationActivationCallback)]
struct Activator;

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(
        &self,
        _application: &PCWSTR,
        arguments: &PCWSTR,
        _inputs: *const NOTIFICATION_USER_INPUT_DATA,
        _count: u32,
    ) -> windows::core::Result<()> {
        if !arguments.is_null() {
            // SAFETY: a string of the caller's that ends with a NUL, live during the call.
            clicked(&String::from_utf16_lossy(unsafe { arguments.as_wide() }));
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        _outer: Ref<IUnknown>,
        wanted: *const GUID,
        object: *mut *mut std::ffi::c_void,
    ) -> windows::core::Result<()> {
        let activator: INotificationActivationCallback = Activator.into();
        // SAFETY: the two pointers are COM's, checked by it, and `query` writes the second.
        unsafe { activator.query(wanted, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

/// The application has its window: it answers for the clicks from now on.
pub(crate) fn window_made() {
    let thread = std::thread::Builder::new().name("frus-notifications".into());
    if let Err(why) = thread.spawn(serve) {
        log::warn!("notifications: {why}");
    }
}

/// Answers for the class until the process ends; whether it does.
fn serve() -> bool {
    static SERVED: OnceLock<bool> = OnceLock::new();
    *SERVED.get_or_init(|| {
        let Some(class) = class() else { return false };
        // On a thread of its own: the class belongs to the apartment that registers it, and the
        // interface's thread is in one that would have to be free to answer.
        let served = std::thread::spawn(move || {
            // SAFETY: COM is started on this thread, kept for the process, and the factory is a
            // live object COM takes a reference of.
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
                CoIncrementMTAUsage()?;
                let factory: IClassFactory = Factory.into();
                CoRegisterClassObject(
                    &GUID::from_u128(class),
                    &factory,
                    CLSCTX_LOCAL_SERVER,
                    REGCLS_MULTIPLEUSE,
                )
            }
        });
        match served.join() {
            Ok(Ok(_)) => true,
            Ok(Err(why)) => {
                log::warn!("notifications: clicks will not be heard: {why}");
                false
            }
            Err(_) => false,
        }
    })
}

// --- Who the application is ---

/// The application, recorded under the current user the first time it is needed in this run
/// unless it is in a package; `None` when it could not be.
fn identity() -> Option<&'static Identity> {
    static IDENTITY: OnceLock<Option<Identity>> = OnceLock::new();
    IDENTITY
        .get_or_init(|| {
            if let Some(id) = packaged() {
                return Some(Identity {
                    class: class()?,
                    id,
                    packaged: true,
                });
            }
            let sender = sender()?;
            let identity = Identity {
                id: program_id()?,
                class: class()?,
                packaged: false,
            };
            match record(&identity, &sender) {
                Ok(()) => Some(identity),
                Err(status) => {
                    log::warn!("notifications: could not record the application ({status})");
                    None
                }
            }
        })
        .as_ref()
}

/// The COM class of this application, from the name it is known by.
fn class() -> Option<u128> {
    let name = match packaged() {
        // `<name>_<publisher>!App`: the name is all `frus build` knows.
        Some(id) => id.rsplit_once('_')?.0.to_owned(),
        None => program_id()?,
    };
    Some(class_of(&name))
}

/// A class for `name`, always the same one. `frus build installer` writes it in the manifest of
/// a package (`toast_class`, in `frus-cli`), so the two go together.
fn class_of(name: &str) -> u128 {
    // Marked as a version 8 UUID: one of the maker's own.
    let hash = fingerprint(name.to_ascii_lowercase().bytes());
    hash & !(0xf << 76) & !(0x3 << 62) | (0x8 << 76) | (0x2 << 62)
}

/// The identity the package of this process gives it; `None` outside of a package.
fn packaged() -> Option<String> {
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentApplicationUserModelId;

    // `APPLICATION_USER_MODEL_ID_MAX_LENGTH`, its NUL included.
    let mut id = [0_u16; 130];
    let mut length = id.len() as u32;
    // SAFETY: a live buffer of the length given, which the call sets to what it wrote.
    let status = unsafe { GetCurrentApplicationUserModelId(&mut length, id.as_mut_ptr()) };
    (status == ERROR_SUCCESS)
        .then(|| String::from_utf16_lossy(&id[..(length as usize).saturating_sub(1)]))
}

fn program_id() -> Option<String> {
    let program = std::env::current_exe().ok()?;
    Some(app_id(&program.file_stem()?.to_string_lossy()))
}

/// The identity a program is recorded under: `frus.app.` and its name, kept to the
/// characters such an identity may hold.
fn app_id(program: &str) -> String {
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

/// Tells Windows the application's name and icon, and what to start for a click.
fn record(identity: &Identity, sender: &Sender) -> Result<(), u32> {
    let program = std::env::current_exe().map_err(|_| 0_u32)?;
    let class = format!("{{{:?}}}", GUID::from_u128(identity.class));
    write(
        &format!(r"Software\Classes\CLSID\{class}\LocalServer32"),
        &[("", format!("\"{}\" {ARGUMENT}", program.display()))],
    )?;
    let mut values = vec![
        ("DisplayName", sender.name.clone()),
        ("CustomActivator", class),
    ];
    if let Some(icon) = sender.icon_file() {
        values.push(("IconUri", icon.to_string_lossy().into_owned()));
    }
    write(
        &format!(r"Software\Classes\AppUserModelId\{}", identity.id),
        &values,
    )
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Writes `values` as strings under `HKEY_CURRENT_USER\path`, creating the key. The one with no
/// name is the key's own.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// **A toast is Windows' own XML**, whatever the text holds, and says which it is and which
    /// button when it is clicked.
    #[test]
    fn a_toast_is_xml_whatever_it_says() {
        let notification = SystemNotification::new("a < b & \"c\"\u{1}")
            .body("été\n]]>")
            .button("yes;\"", "Yes & no")
            .image("C:/a & b.png")
            .data("né;1b\"")
            .silent();
        let document = XmlDocument::new().unwrap();
        document
            .LoadXml(&HSTRING::from(xml(&notification, "i1", None)))
            .unwrap();
        let find = |path: &str| {
            let node = document.SelectSingleNode(&HSTRING::from(path)).unwrap();
            node.InnerText().unwrap().to_string_lossy()
        };
        assert_eq!(find("//text[1]"), "a < b & \"c\"");
        assert_eq!(find("//text[2]"), "été\n]]>");
        assert_eq!(find("//image/@src"), "file:///C:/a & b.png");
        assert_eq!(find("//action/@content"), "Yes & no");
        assert_eq!(find("//audio/@silent"), "true");
        let click = |button: Option<&str>| {
            Some(Click {
                id: "i1".into(),
                plugin: false,
                text: "né;1b\"".into(),
                button: button.map(str::to_owned),
                opens: button == Some("reply"),
            })
        };
        assert_eq!(Click::read(&find("/toast/@launch")), click(None));
        assert_eq!(
            Click::read(&find("//action/@arguments")),
            click(Some("yes;\""))
        );
        let reply = SystemNotification::new("")
            .data("né;1b\"")
            .opening_button("reply", "Reply");
        document
            .LoadXml(&HSTRING::from(xml(&reply, "i1", None)))
            .unwrap();
        assert_eq!(
            Click::read(&find("//action/@arguments")),
            click(Some("reply"))
        );
        let plugin = Click::read(&Click::write(&Click {
            id: "2".into(),
            plugin: true,
            text: "k".into(),
            button: None,
            opens: false,
        }));
        assert!(plugin.is_some_and(|click| click.plugin && click.text == "k"));
        assert_eq!(Click::read("i;a9;short"), None);
        assert_eq!(Click::read("something else"), None);
    }

    /// **A click nobody waits for is kept until it is asked for**, by the plugin whose
    /// notification it was or by the application.
    #[test]
    fn a_late_click_waits_for_who_asks() {
        static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());
        clicked("1;p6;before");
        clicked("2;a4;noteb");
        clicked("2;a4;notebdone");
        clicked("not ours");
        __notification_clicks(|key| TOLD.lock().unwrap().push(key.to_owned()));
        clicked("3;p5;after");
        assert_eq!(*TOLD.lock().unwrap(), ["before", "after"]);
        let click = |button: &str| crate::NotificationClick {
            data: "note".into(),
            button: Some(button.into()),
            gathered: Vec::new(),
        };
        assert_eq!(
            crate::notification_click::take(),
            [click(""), click("done")]
        );
        assert_eq!(crate::notification_click::take(), []);
    }

    /// **The Windows identity holds only what one may**: the program's name, with anything
    /// else made a dash, under the framework's prefix.
    #[test]
    fn the_identity_is_the_programs_name() {
        assert_eq!(packaged(), None, "tests are not in a package");
        assert_eq!(app_id("frus-demo"), "frus.app.frus-demo");
        assert_eq!(app_id("my app.v2"), "frus.app.my-app-v2");
        assert_eq!(app_id(&"x".repeat(300)).len(), 109);
    }

    /// **The class of a name does not change**: `frus build installer` writes the same.
    #[test]
    fn a_name_has_one_class() {
        let class = |name| format!("{:?}", GUID::from_u128(class_of(name))).to_lowercase();
        assert_eq!(class("com.acme.app"), class("Com.Acme.App"));
        assert_ne!(class("com.acme.app"), class("com.acme.app2"));
        assert_eq!(
            class("com.acme.app"),
            "a114d401-5773-8541-89c1-37cf2dbf2e2b"
        );
    }
}

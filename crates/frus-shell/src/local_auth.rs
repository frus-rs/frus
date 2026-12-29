// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Local authentication** (milestone 900): the system's own check that the person holding
//! the device is its owner — a fingerprint, a face, or the screen lock — before an
//! application shows or does something sensitive.
//!
//! ```no_run
//! use frus_shell::local_auth::{LocalAuth, LocalAuthError};
//!
//! # async fn f() {
//! match LocalAuth::new("Confirm the payment of 42 €").authenticate().await {
//!     Ok(()) => { /* the owner is here: go on */ }
//!     Err(LocalAuthError::Cancelled) => { /* they changed their mind */ }
//!     Err(other) => { /* say why, offer another way in */ let _ = other; }
//! }
//! # }
//! ```
//!
//! The check is the system's: its own dialog, its own sensors, its own retry and lockout
//! rules. The application only learns whether it succeeded. Nothing about the fingerprint or
//! the face ever reaches it. Pair it with `secure_store()` (feature `secure-store`) to keep a
//! secret that is shown only after a check.
//!
//! **Call it from an `async` handler** (`cx.async_callback`): the answer comes when the person
//! has answered, and waiting is not allowed on the interface's thread.
//!
//! What each platform does:
//!
//! - **Android 9 and later**: the platform's `BiometricPrompt`, with no support library. By
//!   default the screen lock may stand in for a biometric (Android 10 and later); with
//!   [`LocalAuth::biometric_only`] it may not, and the prompt has a cancel button instead. The
//!   application's manifest must ask for `android.permission.USE_BIOMETRIC`, a permission
//!   granted at install: declare `biometrics = "…"` in `[package.metadata.frus.permissions]`
//!   and `frus build` adds it. Android 7 and 8 answer [`LocalAuthError::Unsupported`].
//! - **Windows 10 and later**: Windows Hello (`UserConsentVerifier`), its dialog attached to
//!   the application's window. Windows Hello may be a fingerprint, a face or the Hello PIN,
//!   and does not say which. [`available_biometrics`] is empty there.
//! - **Linux**: the desktop's own dialog (polkit), which asks for the password, or for a finger
//!   where the system is set up for it. Declare `biometrics = "…"` in
//!   `[package.metadata.frus.permissions]`: the `.deb` and `.rpm` of `frus build installer` then
//!   install the file polkit needs, and the dialog says the declared reason, not the call's.
//!   With [`LocalAuth::biometric_only`], or while that file is not installed (`frus run`), the
//!   fingerprint reader (fprintd) is asked directly, and a desktop notification gives the title,
//!   the subtitle and the reason, with a button to cancel.
//! - **macOS, iOS and the web**: [`LocalAuthError::Unsupported`] for now, and
//!   [`availability`] answers [`Availability::Unsupported`], so the same code runs everywhere.
//!   (A browser's passkeys are a sign-in, not this check.)

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a check can be made now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Availability {
    /// It can.
    Available,
    /// The device has nothing to check with.
    NoHardware,
    /// It has, but nothing is enrolled: no finger, no face (and, where the screen lock may
    /// stand in, no screen lock either).
    NotEnrolled,
    /// It has, but cannot be used now: busy, or switched off by a policy.
    Unavailable,
    /// This platform has no such check in frus (yet).
    Unsupported,
}

/// A kind of biometric sensor the device has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BiometricKind {
    /// A fingerprint sensor.
    Fingerprint,
    /// Face recognition.
    Face,
    /// An iris scanner.
    Iris,
}

/// Why a check did not succeed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LocalAuthError {
    /// The person called it off, or [`stop_authentication`] did.
    Cancelled,
    /// The device has nothing to check with, or cannot use it now.
    NotAvailable,
    /// Nothing is enrolled to check against.
    NotEnrolled,
    /// Too many failed tries: the system refuses for a while.
    LockedOut,
    /// Too many failed tries: the system refuses until the screen lock is used.
    LockedOutPermanently,
    /// The system gave up waiting for the person.
    Timeout,
    /// Another check is already showing.
    Busy,
    /// This platform has no such check in frus (yet).
    Unsupported,
    /// The system failed, in its own words.
    Failed(String),
}

impl fmt::Display for LocalAuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LocalAuthError::Cancelled => f.write_str("the check was cancelled"),
            LocalAuthError::NotAvailable => f.write_str("there is nothing to check with now"),
            LocalAuthError::NotEnrolled => f.write_str("nothing is enrolled to check against"),
            LocalAuthError::LockedOut => f.write_str("too many tries: locked for a while"),
            LocalAuthError::LockedOutPermanently => {
                f.write_str("too many tries: locked until the screen lock is used")
            }
            LocalAuthError::Timeout => f.write_str("the check timed out"),
            LocalAuthError::Busy => f.write_str("another check is already showing"),
            LocalAuthError::Unsupported => {
                f.write_str("local authentication is not supported here")
            }
            LocalAuthError::Failed(why) => write!(f, "the check failed: {why}"),
        }
    }
}

impl std::error::Error for LocalAuthError {}

/// A check to ask the system for: what the person is told, and what may stand in for a
/// biometric.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalAuth {
    reason: String,
    title: Option<String>,
    subtitle: Option<String>,
    cancel_label: Option<String>,
    biometric_only: bool,
    confirmation_required: bool,
}

impl LocalAuth {
    /// A check whose dialog tells the person `reason`: what they are confirming.
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            title: None,
            subtitle: None,
            cancel_label: None,
            biometric_only: false,
            confirmation_required: true,
        }
    }

    /// The dialog's title, where it has one apart from the reason (Android). By default
    /// "Authentication required". Linux shows it when the fingerprint reader is asked directly,
    /// like the subtitle and the cancel button's label.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// A line under the title (Android).
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// The button that calls the check off, shown when the screen lock is not offered
    /// (Android). By default "Cancel".
    pub fn cancel_label(mut self, label: impl Into<String>) -> Self {
        self.cancel_label = Some(label.into());
        self
    }

    /// Only a biometric will do: the screen lock may not stand in. Off by default.
    ///
    /// Android and Linux honour it. Windows Hello does not say whether a finger, a face or the Hello
    /// PIN answered, so there it changes nothing.
    pub fn biometric_only(mut self, only: bool) -> Self {
        self.biometric_only = only;
        self
    }

    /// Whether a face recognised must still be confirmed with a tap (Android 10 and later),
    /// as a payment should be. On by default; off lets a face unlock as soon as it is seen.
    pub fn confirmation_required(mut self, required: bool) -> Self {
        self.confirmation_required = required;
        self
    }

    /// Shows the system's check and waits for the answer.
    pub async fn authenticate(self) -> Result<(), LocalAuthError> {
        if IN_PROGRESS.swap(true, Ordering::AcqRel) {
            return Err(LocalAuthError::Busy);
        }
        // Moved into the check: a caller that stops waiting must not leave the next one busy.
        let showing = Showing;
        run_blocking(move || {
            let answer = platform::authenticate(&self);
            drop(showing);
            answer
        })
        .await
    }
}

/// A check is showing until this is dropped.
struct Showing;

impl Drop for Showing {
    fn drop(&mut self) {
        IN_PROGRESS.store(false, Ordering::Release);
    }
}

/// Whether a check is showing: one at a time.
static IN_PROGRESS: AtomicBool = AtomicBool::new(false);

/// Shows the system's check with `reason`, the screen lock allowed to stand in:
/// `LocalAuth::new(reason).authenticate()`.
pub async fn authenticate(reason: impl Into<String>) -> Result<(), LocalAuthError> {
    LocalAuth::new(reason).authenticate().await
}

/// Whether a biometric check can be made now.
pub async fn availability() -> Availability {
    run_blocking(|| platform::availability(true)).await
}

/// Whether the device can check its owner at all: a biometric, or a screen lock that may
/// stand in for one.
pub async fn is_device_supported() -> bool {
    run_blocking(|| platform::availability(false) == Availability::Available).await
}

/// The kinds of biometric sensor the device has, enrolled or not.
pub async fn available_biometrics() -> Vec<BiometricKind> {
    run_blocking(platform::kinds).await
}

/// Calls off the check that is showing, which then ends with [`LocalAuthError::Cancelled`].
/// Returns whether one was showing and could be called off: Windows Hello's dialog cannot be
/// dismissed by the application, so there it answers `false` and the dialog stays.
pub fn stop_authentication() -> bool {
    if !IN_PROGRESS.load(Ordering::Acquire) {
        return false;
    }
    platform::cancel()
}

/// Runs `f` where waiting is allowed: a thread of the blocking pool natively.
#[cfg(not(web))]
async fn run_blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    blocking::unblock(f).await
}

#[cfg(web)]
async fn run_blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    f()
}

/// The answer for platforms without the check.
#[cfg(any(web, ios, target_os = "macos"))]
mod platform {
    use super::{Availability, BiometricKind, LocalAuth, LocalAuthError};

    pub(super) fn authenticate(_: &LocalAuth) -> Result<(), LocalAuthError> {
        Err(LocalAuthError::Unsupported)
    }
    pub(super) fn availability(_biometric_only: bool) -> Availability {
        Availability::Unsupported
    }
    pub(super) fn kinds() -> Vec<BiometricKind> {
        Vec::new()
    }
    pub(super) fn cancel() -> bool {
        false
    }
}

#[cfg(all(unix, desktop, not(target_os = "macos")))]
#[path = "local_auth_linux.rs"]
mod platform;

#[cfg(android)]
pub(crate) use platform::install;

#[cfg(android)]
mod platform {
    //! `FrusBiometrics` in the bundled dex.

    use std::sync::OnceLock;
    use std::time::Duration;

    use jni::objects::{GlobalRef, JClass, JIntArray, JObject, JString, JValue};
    use jni::{JNIEnv, JavaVM};

    use super::{Availability, BiometricKind, LocalAuth, LocalAuthError};

    struct Handle {
        vm: JavaVM,
        class: GlobalRef,
        activity: GlobalRef,
    }

    // SAFETY: JavaVM and the GlobalRefs are shareable across threads, per the JNI contract.
    unsafe impl Send for Handle {}
    unsafe impl Sync for Handle {}

    static HANDLE: OnceLock<Handle> = OnceLock::new();

    /// Loads `FrusBiometrics` through the loader the input bridge made.
    pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
        let loaded = (|| -> Result<Handle, jni::errors::Error> {
            let name = env.new_string("dev.frus.input.FrusBiometrics")?;
            let class = env
                .call_method(
                    loader,
                    "loadClass",
                    "(Ljava/lang/String;)Ljava/lang/Class;",
                    &[JValue::Object(&name)],
                )?
                .l()?;
            Ok(Handle {
                vm: env.get_java_vm()?,
                class: env.new_global_ref(&class)?,
                activity: env.new_global_ref(activity)?,
            })
        })();
        match loaded {
            Ok(handle) => {
                let _ = HANDLE.set(handle);
            }
            Err(err) => {
                clear(env);
                log::warn!("local authentication unavailable ({err})");
            }
        }
    }

    fn clear(env: &mut JNIEnv) {
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
    }

    /// Runs `f` with the bridge, or answers `None` when there is none or the call failed.
    fn with_bridge<T>(
        f: impl FnOnce(&mut JNIEnv, &JClass, &JObject) -> Result<T, jni::errors::Error>,
    ) -> Option<T> {
        let handle = HANDLE.get()?;
        let mut env = handle.vm.attach_current_thread_permanently().ok()?;
        let class: &JClass = handle.class.as_obj().into();
        match env.with_local_frame(16, |env| f(env, class, handle.activity.as_obj())) {
            Ok(value) => Some(value),
            Err(err) => {
                clear(&mut env);
                log::warn!("local authentication: call failed ({err})");
                None
            }
        }
    }

    pub(super) fn availability(biometric_only: bool) -> Availability {
        let code = with_bridge(|env, class, activity| {
            env.call_static_method(
                class,
                "availability",
                "(Landroid/app/Activity;Z)I",
                &[
                    JValue::Object(activity),
                    JValue::Bool((!biometric_only) as u8),
                ],
            )?
            .i()
        });
        match code {
            Some(0) => Availability::Available,
            Some(1) => Availability::NoHardware,
            Some(2) => Availability::NotEnrolled,
            Some(3) => Availability::Unavailable,
            _ => Availability::Unsupported,
        }
    }

    pub(super) fn kinds() -> Vec<BiometricKind> {
        with_bridge(|env, class, activity| {
            let array = env
                .call_static_method(
                    class,
                    "kinds",
                    "(Landroid/app/Activity;)[I",
                    &[JValue::Object(activity)],
                )?
                .l()?;
            let array = JIntArray::from(array);
            let len = env.get_array_length(&array)? as usize;
            let mut codes = vec![0i32; len];
            env.get_int_array_region(&array, 0, &mut codes)?;
            Ok(codes)
        })
        .unwrap_or_default()
        .into_iter()
        .filter_map(|code| match code {
            0 => Some(BiometricKind::Fingerprint),
            1 => Some(BiometricKind::Face),
            2 => Some(BiometricKind::Iris),
            _ => None,
        })
        .collect()
    }

    pub(super) fn authenticate(request: &LocalAuth) -> Result<(), LocalAuthError> {
        let shown = with_bridge(|env, class, activity| {
            fn text<'l>(
                env: &mut JNIEnv<'l>,
                value: Option<&str>,
            ) -> Result<JObject<'l>, jni::errors::Error> {
                Ok(match value {
                    Some(value) => env.new_string(value)?.into(),
                    None => JObject::null(),
                })
            }
            let title = text(
                env,
                Some(
                    request
                        .title
                        .as_deref()
                        .unwrap_or("Authentication required"),
                ),
            )?;
            let subtitle = text(env, request.subtitle.as_deref())?;
            let description = text(
                env,
                Some(&request.reason)
                    .filter(|r| !r.is_empty())
                    .map(|r| r.as_str()),
            )?;
            let cancel = text(
                env,
                Some(request.cancel_label.as_deref().unwrap_or("Cancel")),
            )?;
            env.call_static_method(
                class,
                "authenticate",
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZZ)V",
                &[
                    JValue::Object(activity),
                    JValue::Object(&title),
                    JValue::Object(&subtitle),
                    JValue::Object(&description),
                    JValue::Object(&cancel),
                    JValue::Bool((!request.biometric_only) as u8),
                    JValue::Bool(request.confirmation_required as u8),
                ],
            )?;
            Ok(())
        });
        if shown.is_none() {
            return Err(if HANDLE.get().is_none() {
                LocalAuthError::Unsupported
            } else {
                LocalAuthError::Failed("the prompt could not be shown".into())
            });
        }
        // The person answers in their own time; the prompt's answer is read as it comes.
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let code = with_bridge(|env, class, _| {
                env.call_static_method(class, "result", "()I", &[])?.i()
            });
            let Some(code) = code else {
                return Err(LocalAuthError::Failed(
                    "the prompt's answer was lost".into(),
                ));
            };
            return match code {
                -1 => continue,
                0 => Ok(()),
                1 => Err(LocalAuthError::Cancelled),
                2 => Err(LocalAuthError::NotAvailable),
                3 => Err(LocalAuthError::NotEnrolled),
                4 => Err(LocalAuthError::LockedOut),
                5 => Err(LocalAuthError::LockedOutPermanently),
                6 => Err(LocalAuthError::Timeout),
                _ => Err(LocalAuthError::Failed(message())),
            };
        }
    }

    fn message() -> String {
        with_bridge(|env, class, _| {
            let text = env
                .call_static_method(class, "message", "()Ljava/lang/String;", &[])?
                .l()?;
            let text: String = env.get_string(&JString::from(text))?.into();
            Ok(text)
        })
        .unwrap_or_default()
    }

    pub(super) fn cancel() -> bool {
        with_bridge(|env, class, activity| {
            env.call_static_method(
                class,
                "cancel",
                "(Landroid/app/Activity;)V",
                &[JValue::Object(activity)],
            )?;
            Ok(())
        })
        .is_some()
    }
}

#[cfg(windows)]
mod platform {
    //! Windows Hello, through `UserConsentVerifier` and its interop for a desktop window.

    use windows::core::{factory, HSTRING};
    use windows::Security::Credentials::UI::{
        UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
    use windows_future::IAsyncOperation;

    use super::{Availability, BiometricKind, LocalAuth, LocalAuthError};

    pub(super) fn availability(_biometric_only: bool) -> Availability {
        join_apartment();
        let answer = UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.join());
        match answer {
            Ok(UserConsentVerifierAvailability::Available) => Availability::Available,
            Ok(UserConsentVerifierAvailability::DeviceNotPresent) => Availability::NoHardware,
            Ok(UserConsentVerifierAvailability::NotConfiguredForUser) => Availability::NotEnrolled,
            Ok(_) => Availability::Unavailable,
            Err(err) => {
                log::warn!("Windows Hello: availability unknown ({err})");
                Availability::Unavailable
            }
        }
    }

    pub(super) fn kinds() -> Vec<BiometricKind> {
        Vec::new()
    }

    /// WinRT on a thread of the blocking pool: a thread that never said which apartment it
    /// is in joins the process's shared one. Already joined is fine.
    fn join_apartment() {
        // SAFETY: plain initialisation; failure (already initialised otherwise) is harmless.
        let _ = unsafe {
            windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
            )
        };
    }

    pub(super) fn authenticate(request: &LocalAuth) -> Result<(), LocalAuthError> {
        join_apartment();
        let message = HSTRING::from(request.reason.as_str());
        let operation: windows::core::Result<IAsyncOperation<UserConsentVerificationResult>> =
            match crate::share::own_window() {
                Some(hwnd) => factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
                    // SAFETY: `hwnd` is a top-level window of this process.
                    .and_then(|interop| unsafe {
                        interop.RequestVerificationForWindowAsync(HWND(hwnd), &message)
                    }),
                // No window (a run without one): the dialog is the system's own.
                None => UserConsentVerifier::RequestVerificationAsync(&message),
            };
        let answer = operation.and_then(|op| op.join());
        match answer {
            Ok(UserConsentVerificationResult::Verified) => Ok(()),
            Ok(UserConsentVerificationResult::Canceled) => Err(LocalAuthError::Cancelled),
            Ok(UserConsentVerificationResult::DeviceNotPresent) => {
                Err(LocalAuthError::NotAvailable)
            }
            Ok(UserConsentVerificationResult::NotConfiguredForUser) => {
                Err(LocalAuthError::NotEnrolled)
            }
            Ok(UserConsentVerificationResult::DisabledByPolicy) => {
                Err(LocalAuthError::NotAvailable)
            }
            Ok(UserConsentVerificationResult::DeviceBusy) => Err(LocalAuthError::NotAvailable),
            Ok(UserConsentVerificationResult::RetriesExhausted) => Err(LocalAuthError::LockedOut),
            Ok(other) => Err(LocalAuthError::Failed(format!("result {}", other.0))),
            Err(err) => Err(LocalAuthError::Failed(err.to_string())),
        }
    }

    /// Windows Hello's dialog cannot be called off from the application.
    pub(super) fn cancel() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_defaults_to_the_screen_lock_allowed_and_a_confirmation() {
        let check = LocalAuth::new("Pay");
        assert!(!check.biometric_only);
        assert!(check.confirmation_required);
        let only = check.biometric_only(true).confirmation_required(false);
        assert!(only.biometric_only);
        assert!(!only.confirmation_required);
    }

    #[test]
    fn stopping_with_nothing_showing_says_so() {
        assert!(!stop_authentication());
    }

    #[test]
    fn every_error_reads_as_a_sentence() {
        for error in [
            LocalAuthError::Cancelled,
            LocalAuthError::NotAvailable,
            LocalAuthError::NotEnrolled,
            LocalAuthError::LockedOut,
            LocalAuthError::LockedOutPermanently,
            LocalAuthError::Timeout,
            LocalAuthError::Busy,
            LocalAuthError::Unsupported,
            LocalAuthError::Failed("x".into()),
        ] {
            assert!(!error.to_string().is_empty());
        }
    }
}

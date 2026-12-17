// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Permissions on Android** (milestone 730): [`crate::Permission`] through `FrusPermissions`
//! in the bundled dex.
//!
//! The status is the system's own (`checkSelfPermission`), told apart further by whether the
//! system would explain itself before asking again and whether this application asked before.
//! A request asks with `requestPermissions` and waits for the answer the way notifications do
//! (milestone 705): a NativeActivity is not told it, so a yes is read from the permission and a
//! no from the question's dialog going away — the window getting its focus back. Waiting
//! happens on a thread made for it, never on the interface's.
//!
//! As with the other bridges, every failure clears the Java exception it left, and a bridge
//! that did not load answers [`PermissionStatus::Unavailable`].

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use jni::objects::{GlobalRef, JClass, JObject, JObjectArray, JValue};
use jni::{JNIEnv, JavaVM};

use crate::permission::{android_names, combine, from_android, question, Question};
use crate::{Permission, PermissionStatus};

struct Handle {
    vm: JavaVM,
    class: GlobalRef,
    activity: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRefs are shareable across threads, per the JNI contract.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

static HANDLE: OnceLock<Handle> = OnceLock::new();

/// How often the permission is looked at while its question is up.
const POLL: Duration = Duration::from_millis(200);

/// Loads `FrusPermissions` from the bundled dex, through the loader the input bridge made. A
/// failure costs the permissions only.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    match try_install(env, loader, activity) {
        Ok(handle) => {
            let _ = HANDLE.set(handle);
        }
        Err(err) => {
            clear_exception(env);
            log::warn!("permissions unavailable ({err})");
        }
    }
}

fn try_install(
    env: &mut JNIEnv,
    loader: &JObject,
    activity: &JObject,
) -> Result<Handle, jni::errors::Error> {
    let name = env.new_string("dev.frus.input.FrusPermissions")?;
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
}

fn clear_exception(env: &mut JNIEnv) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

/// Runs `work` with the bridge, on the calling thread; `None` if the bridge did not load or JNI
/// failed.
fn with_bridge<T>(
    work: impl FnOnce(&mut JNIEnv, &JClass, &JObject) -> Result<T, jni::errors::Error>,
) -> Option<T> {
    let handle = HANDLE.get()?;
    let mut env = handle.vm.attach_current_thread_permanently().ok()?;
    let class: &JClass = handle.class.as_obj().into();
    let result = work(&mut env, class, handle.activity.as_obj());
    if result.is_err() {
        clear_exception(&mut env);
    }
    result.ok()
}

fn names<'a>(
    env: &mut JNIEnv<'a>,
    wanted: &[&str],
) -> Result<JObjectArray<'a>, jni::errors::Error> {
    let array = env.new_object_array(wanted.len() as i32, "java/lang/String", JObject::null())?;
    for (index, name) in wanted.iter().enumerate() {
        let name = env.new_string(name)?;
        env.set_object_array_element(&array, index as i32, name)?;
    }
    Ok(array)
}

/// Android permissions asked together, and how their codes make one.
#[derive(Clone, Copy)]
struct Wanted {
    names: &'static [&'static str],
    combine: fn(&[i32]) -> i32,
}

impl Wanted {
    /// What stands for `permission` on this device's version of Android.
    fn of(permission: Permission) -> Wanted {
        Wanted {
            names: android_names(permission, sdk()),
            combine: match permission {
                // Granted by either of its two.
                Permission::Location => |codes| combine(Permission::Location, codes),
                Permission::LocationAlways if sdk() < 29 => {
                    |codes| combine(Permission::Location, codes)
                }
                // Every one of the others.
                _ => |codes| combine(Permission::Camera, codes),
            },
        }
    }
}

fn code(
    env: &mut JNIEnv,
    class: &JClass,
    activity: &JObject,
    wanted: Wanted,
) -> Result<i32, jni::errors::Error> {
    // Each Android permission on its own: the location is granted by either of its two, so
    // the codes are combined by `combine` rather than by the Java side's "every one".
    let mut codes = Vec::new();
    for name in wanted.names {
        let one = env.new_object_array(1, "java/lang/String", JObject::null())?;
        let name = env.new_string(name)?;
        env.set_object_array_element(&one, 0, name)?;
        codes.push(
            env.call_static_method(
                class,
                "status",
                "(Landroid/app/Activity;[Ljava/lang/String;)I",
                &[JValue::Object(activity), JValue::Object(&one)],
            )?
            .i()?,
        );
    }
    Ok((wanted.combine)(&codes))
}

/// Where `permission` stands.
pub(crate) fn status(permission: Permission) -> PermissionStatus {
    // Nothing to ask on this version: notifications before Android 13 (on unless the person
    // turned them off), Bluetooth before 12, the activity before 10.
    if android_names(permission, sdk()).is_empty() {
        return PermissionStatus::Granted;
    }
    status_of(Wanted::of(permission), &permission.to_string())
}

fn status_of(wanted: Wanted, what: &str) -> PermissionStatus {
    let answer = with_bridge(|env, class, activity| code(env, class, activity, wanted));
    match answer {
        Some(-3) => {
            log::warn!(
                "{what} is refused without asking: the application's manifest does not ask \
                 for {}",
                wanted.names.join(" and ")
            );
            PermissionStatus::Blocked
        }
        Some(code) => from_android(code),
        None => PermissionStatus::Unavailable,
    }
}

/// Asks for `permission` when there is something to ask, and waits for the answer — on a
/// thread made for waiting.
pub(crate) async fn request(permission: Permission) -> PermissionStatus {
    blocking::unblock(move || request_blocking(permission)).await
}

fn request_blocking(permission: Permission) -> PermissionStatus {
    if android_names(permission, sdk()).is_empty() {
        return PermissionStatus::Granted;
    }
    // Android asks for the background location only once the location is granted, and only
    // on its own (from Android 11, in its settings page).
    if permission == Permission::LocationAlways
        && sdk() >= 29
        && status(Permission::Location) != PermissionStatus::Granted
        && request_blocking(Permission::Location) != PermissionStatus::Granted
    {
        return status(permission);
    }
    ask(Wanted::of(permission), &permission.to_string())
}

/// Asks for every one of `names` (Bluetooth's, milestone 941) when there is something to ask,
/// and waits for the answer, blocking the calling thread: never call it on the interface's.
#[cfg(feature = "ble")]
pub(crate) fn ask_every(names: &'static [&'static str], what: &str) -> PermissionStatus {
    ask(
        Wanted {
            names,
            combine: |codes| combine(Permission::Camera, codes),
        },
        what,
    )
}

fn ask(wanted: Wanted, what: &str) -> PermissionStatus {
    let before = status_of(wanted, what);
    if !matches!(before, PermissionStatus::Ask | PermissionStatus::Denied) {
        return before;
    }
    let asked = with_bridge(|env, class, activity| {
        let names = names(env, wanted.names)?;
        env.call_static_method(
            class,
            "ask",
            "(Landroid/app/Activity;[Ljava/lang/String;)V",
            &[JValue::Object(activity), JValue::Object(&names)],
        )
        .map(|_| ())
    });
    if asked.is_none() {
        return PermissionStatus::Unavailable;
    }
    let started = Instant::now();
    let mut was_away = false;
    loop {
        let seen = with_bridge(|env, class, activity| {
            let granted = code(env, class, activity, wanted)? == 1;
            let focused = env
                .call_static_method(
                    class,
                    "focused",
                    "(Landroid/app/Activity;)Z",
                    &[JValue::Object(activity)],
                )?
                .z()?;
            Ok((granted, focused))
        });
        let Some((granted, focused)) = seen else {
            return PermissionStatus::Unavailable;
        };
        was_away |= !focused;
        match question(i32::from(granted), focused, was_away, started.elapsed()) {
            Question::Open => std::thread::sleep(POLL),
            Question::Settled | Question::Unanswered => break,
        }
    }
    status_of(wanted, what)
}

/// Opens the application's page in the system's settings.
pub(crate) fn open_settings() {
    let opened = with_bridge(|env, class, activity| {
        env.call_static_method(
            class,
            "openSettings",
            "(Landroid/app/Activity;)V",
            &[JValue::Object(activity)],
        )
        .map(|_| ())
    });
    if opened.is_none() {
        log::warn!("the application's settings could not be opened");
    }
}

/// The device's Android version, as its API level: read once.
pub(crate) fn sdk() -> i32 {
    static SDK: OnceLock<i32> = OnceLock::new();
    if let Some(&sdk) = SDK.get() {
        return sdk;
    }
    let sdk = with_bridge(|env, _, _| {
        env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
            .i()
    })
    .unwrap_or(0);
    if sdk > 0 {
        let _ = SDK.set(sdk);
    }
    sdk
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Where the device is, on Android** (milestone 896): [`crate::geolocation`] through
//! `FrusLocation` in the bundled dex.
//!
//! The Java side listens to the location providers and keeps the freshest fix; this side asks
//! it to start and stop and reads the fix on a thread made for waiting, never the interface's.
//! Listening is shared: the first reader starts it, the last one to finish stops it, so a
//! position read while a watch runs does not stop the watch.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use jni::objects::{GlobalRef, JClass, JDoubleArray, JObject, JValue};
use jni::{JNIEnv, JavaVM};

use crate::geolocation::{from_fix, LocationError, Position, FIX_LEN};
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

/// How many readers are listening; the providers are listened to while it is above zero.
static LISTENERS: Mutex<usize> = Mutex::new(0);

/// How often the kept fix is looked at.
const POLL: Duration = Duration::from_millis(100);

/// How long a single read waits for a fresh fix before settling for the last known one.
const FIRST_FIX: Duration = Duration::from_secs(15);

/// Loads `FrusLocation` from the bundled dex. A failure costs the location only.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    match try_install(env, loader, activity) {
        Ok(handle) => {
            let _ = HANDLE.set(handle);
        }
        Err(err) => {
            clear_exception(env);
            log::warn!("location unavailable ({err})");
        }
    }
}

fn try_install(
    env: &mut JNIEnv,
    loader: &JObject,
    activity: &JObject,
) -> Result<Handle, jni::errors::Error> {
    let name = env.new_string("dev.frus.input.FrusLocation")?;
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

/// Calls a static `double[] name(…)` and reads what it answers; `None` for a null.
fn fix(name: &str, with_activity: bool) -> Option<Position> {
    with_bridge(|env, class, activity| {
        let answer = if with_activity {
            env.call_static_method(
                class,
                name,
                "(Landroid/app/Activity;)[D",
                &[JValue::Object(activity)],
            )?
        } else {
            env.call_static_method(class, name, "()[D", &[])?
        }
        .l()?;
        if answer.is_null() {
            return Ok(None);
        }
        let array = JDoubleArray::from(answer);
        let mut values = [0.0; FIX_LEN];
        env.get_double_array_region(&array, 0, &mut values)?;
        Ok(from_fix(&values))
    })
    .flatten()
}

fn call_bool(name: &str) -> Option<bool> {
    with_bridge(|env, class, activity| {
        env.call_static_method(
            class,
            name,
            "(Landroid/app/Activity;)Z",
            &[JValue::Object(activity)],
        )?
        .z()
    })
}

fn enabled() -> bool {
    call_bool("enabled").unwrap_or(false)
}

/// What stands between the application and a position before any listening: the bridge, the
/// permission, the location being on.
fn ready() -> Result<(), LocationError> {
    if HANDLE.get().is_none() {
        return Err(LocationError::Unsupported);
    }
    if crate::android_permission::status(Permission::Location) != PermissionStatus::Granted {
        return Err(LocationError::PermissionDenied);
    }
    if !enabled() {
        return Err(LocationError::ServiceDisabled);
    }
    Ok(())
}

/// One reader listening, for as long as it lives.
struct Listening;

impl Listening {
    fn start() -> Self {
        let mut count = LISTENERS.lock().unwrap_or_else(|e| e.into_inner());
        if *count == 0 && call_bool("start") != Some(true) {
            log::warn!("the location providers could not be listened to");
        }
        *count += 1;
        Listening
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        let mut count = LISTENERS.lock().unwrap_or_else(|e| e.into_inner());
        *count = count.saturating_sub(1);
        if *count == 0 {
            let stopped = with_bridge(|env, class, activity| {
                env.call_static_method(
                    class,
                    "stop",
                    "(Landroid/app/Activity;)V",
                    &[JValue::Object(activity)],
                )
                .map(|_| ())
            });
            if stopped.is_none() {
                log::warn!("the location providers could not be let go of");
            }
        }
    }
}

/// The position now: a fresh fix, waited for on a thread made for waiting.
pub(crate) async fn current_position() -> Result<Position, LocationError> {
    blocking::unblock(current_blocking).await
}

fn current_blocking() -> Result<Position, LocationError> {
    ready()?;
    let _listening = Listening::start();
    let started = Instant::now();
    while started.elapsed() < FIRST_FIX {
        if let Some(position) = fix("latest", false) {
            return Ok(position);
        }
        std::thread::sleep(POLL);
    }
    // Nothing fresh in time (indoors, the satellites unseen): the newest fix a provider still
    // holds is better than nothing, and is what the person's maps would show.
    fix("lastKnown", true).ok_or(LocationError::Timeout)
}

/// Positions as they change, while it lives.
pub(crate) struct Watch {
    listening: Option<Listening>,
    /// Set when the watch goes, so that a wait still running on its thread ends.
    gone: Arc<AtomicBool>,
    /// The time of the last fix handed out, in milliseconds since the epoch.
    last: Arc<Mutex<Option<f64>>>,
}

impl Watch {
    pub(crate) fn start() -> Self {
        Watch {
            listening: None,
            gone: Arc::new(AtomicBool::new(false)),
            last: Arc::new(Mutex::new(None)),
        }
    }

    pub(crate) async fn next(&mut self) -> Result<Position, LocationError> {
        if self.listening.is_none() {
            ready()?;
            self.listening = Some(Listening::start());
        }
        let gone = self.gone.clone();
        let last = self.last.clone();
        blocking::unblock(move || {
            let mut polls = 0u32;
            while !gone.load(Ordering::Relaxed) {
                if let Some(position) = fix("latest", false) {
                    let millis = crate::geolocation::millis(&position);
                    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
                    if *last != Some(millis) {
                        *last = Some(millis);
                        return Ok(position);
                    }
                }
                // About once a second, whether the person turned the location off meanwhile.
                polls += 1;
                if polls.is_multiple_of(10) && !enabled() {
                    return Err(LocationError::ServiceDisabled);
                }
                std::thread::sleep(POLL);
            }
            Err(LocationError::Unavailable)
        })
        .await
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.gone.store(true, Ordering::Relaxed);
    }
}

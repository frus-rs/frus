// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Which ways up the screen may be held**, on Android (audit T-21).
//!
//! What to ask for is decided on the Rust side — the innermost
//! `frus_widgets::PreferredOrientations` shown, turned into an `ActivityInfo` constant by
//! `DeviceOrientations::android_screen_orientation`. This only carries the number across, to
//! `Activity.setRequestedOrientation`.
//!
//! **Called straight from here**, unlike the system bars: `setRequestedOrientation` is a call to
//! the activity manager, not to a view, and does not check the thread it is made on — so no Java
//! helper is needed in the bundled dex. It does need the **activity**: the context the process
//! keeps (`ndk_context`) is the application, which has no such method.
//!
//! **Best-effort, like the other bridges.** A call that fails leaves the orientation as it was,
//! with a log line, and clears the Java exception it left — an exception left pending takes the
//! process down on the next JNI call anybody makes.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JObject, JValue};
use jni::{JNIEnv, JavaVM};

struct Handle {
    vm: JavaVM,
    activity: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRef are shareable across threads, per the JNI contract.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

static HANDLE: OnceLock<Handle> = OnceLock::new();

/// Keeps the activity, to ask it later. A failure costs the orientation only.
pub(crate) fn install(env: &mut JNIEnv, activity: &JObject) {
    let handle = env.get_java_vm().and_then(|vm| {
        Ok(Handle {
            vm,
            activity: env.new_global_ref(activity)?,
        })
    });
    match handle {
        Ok(handle) => {
            let _ = HANDLE.set(handle);
        }
        Err(err) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            log::warn!("orientation unavailable ({err}) — the platform's rule stays");
        }
    }
}

/// Asks for `screen_orientation`, an `ActivityInfo.SCREEN_ORIENTATION_*` value. Returns whether
/// the request reached the activity, so that the shell asks again next frame rather than
/// believing a request that was never made.
pub(crate) fn apply(screen_orientation: i32) -> bool {
    let Some(handle) = HANDLE.get() else {
        return false;
    };
    let Ok(mut env) = handle.vm.attach_current_thread_permanently() else {
        return false;
    };
    let called = env.call_method(
        handle.activity.as_obj(),
        "setRequestedOrientation",
        "(I)V",
        &[JValue::Int(screen_orientation)],
    );
    match called {
        Ok(_) => {
            log::info!("orientation: requested {screen_orientation}");
            true
        }
        Err(err) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            log::warn!("orientation: setRequestedOrientation({screen_orientation}) failed ({err})");
            false
        }
    }
}

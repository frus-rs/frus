// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The **system bars** on Android (#46): their colour and the brightness of their icons,
//! the line above the navigation bar and the platform's contrast scrims, and whether the
//! bars show at all (milestone 898, `crate::system_chrome`).
//!
//! What to ask for is decided on the Rust side — the regions under each bar, then the
//! theme (`frus_widgets::SystemUiOverlayStyle`). This only carries the answer across, to
//! `FrusSystemBars.apply` in the bundled dex, which makes the calls on the Java UI thread:
//! the window and decor view calls check the thread they are made on, and the native code
//! runs on its own.
//!
//! **Which calls, for which versions.** The colours are `Window.setStatusBarColor` and
//! `setNavigationBarColor` everywhere this builds for (API 24 and up), with the window told
//! to draw the bars' backgrounds. The icons are the `WindowInsetsController` appearance
//! flags from API 30, and the decor view's light-bar flags before it (the navigation bar's
//! from API 26). From API 35 an application targeting it is drawn edge to edge and the
//! colour setters do nothing; this one targets 34, and the icon half is the part that
//! survives that change.
//!
//! **The colours do not show, even before API 35** (found in milestone 898). The window
//! paints a bar's colour, its divider and its contrast scrim with views of its own, and a
//! `NativeActivity` takes the window's surface, so those views are never drawn: the window
//! reports the colour asked for (`dumpsys window`), and the screen shows the frame frus drew
//! under the bar. The shell therefore paints them itself, over its frame
//! (`app::paint_system_bars`). They are still sent here: the window keeps them for anything
//! that reads them, and they cost one call per change.
//!
//! **Showing and hiding** (`set_mode`) is `WindowInsetsController.hide`/`show` from API 30,
//! and the decor view's visibility flags before it. Once a mode is set, a layout listener on
//! the window calls `nativeBarsMoved` back: nothing else tells the shell that the content
//! rect moved, and the insets would stay stale until the next frame something else asked for.
//!
//! **Best-effort, like the other bridges.** A call that fails leaves the bars as they were,
//! with a log line, and clears the Java exception it left — an exception left pending takes
//! the process down on the next JNI call anybody makes (see `android_settings`).

use std::sync::OnceLock;

use frus_widgets::{Brightness, Color, SystemBars};
use jni::objects::{GlobalRef, JClass, JObject, JValue};
use jni::{JNIEnv, JavaVM};

struct Handle {
    vm: JavaVM,
    class: GlobalRef,
    activity: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRefs are shareable across threads, per the JNI contract.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

static HANDLE: OnceLock<Handle> = OnceLock::new();

/// Loads `FrusSystemBars` from the bundled dex, through the loader the input bridge made.
///
/// A failure here costs the system bars only: the input bridge is installed either way.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    match try_install(env, loader, activity) {
        Ok(handle) => {
            let _ = HANDLE.set(handle);
        }
        Err(err) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            log::warn!("system bars unavailable ({err}) — the platform's defaults stay");
        }
    }
}

fn try_install(
    env: &mut JNIEnv,
    loader: &JObject,
    activity: &JObject,
) -> Result<Handle, jni::errors::Error> {
    let name = env.new_string("dev.frus.input.FrusSystemBars")?;
    let class = env
        .call_method(
            loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?;
    // The layout listener's native (milestone 898). Without it the bars still work; the
    // insets then follow a mode change at the next frame anything else asks for.
    let as_class: &JClass = (&class).into();
    if let Err(err) = env.register_native_methods(
        as_class,
        &[jni::NativeMethod {
            name: "nativeBarsMoved".into(),
            sig: "()V".into(),
            fn_ptr: native_bars_moved as *mut _,
        }],
    ) {
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        log::warn!("system bars: the layout listener is not wired ({err})");
    }
    Ok(Handle {
        vm: env.get_java_vm()?,
        class: env.new_global_ref(&class)?,
        activity: env.new_global_ref(activity)?,
    })
}

/// `FrusSystemBars.nativeBarsMoved`, on the Java UI thread: the window was laid out again.
extern "system" fn native_bars_moved(_env: JNIEnv, _class: JClass) {
    crate::system_chrome::bars_moved();
}

/// A colour the way Android spells one: `0xAARRGGBB`, in sRGB, which is what `Color` holds.
fn argb(color: Color) -> i32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    ((byte(color.a) << 24) | (byte(color.r) << 16) | (byte(color.g) << 8) | byte(color.b)) as i32
}

/// Asks for `bars`. Returns whether the request reached the Java side, so that the shell
/// asks again next frame rather than believing a request that was never made.
pub(crate) fn apply(bars: SystemBars) -> bool {
    let Some(handle) = HANDLE.get() else {
        return false;
    };
    let Ok(mut env) = handle.vm.attach_current_thread_permanently() else {
        return false;
    };
    let class: &JClass = handle.class.as_obj().into();
    let called = env.call_static_method(
        class,
        "apply",
        "(Landroid/app/Activity;IIZZZIII)V",
        &[
            JValue::Object(handle.activity.as_obj()),
            JValue::Int(argb(bars.status_bar_color)),
            JValue::Int(argb(bars.navigation_bar_color)),
            JValue::Bool((bars.status_bar_icons == Brightness::Dark) as u8),
            JValue::Bool((bars.navigation_bar_icons == Brightness::Dark) as u8),
            JValue::Bool(bars.navigation_bar_divider_color.is_some() as u8),
            JValue::Int(bars.navigation_bar_divider_color.map_or(0, argb)),
            JValue::Int(tri_state(bars.status_bar_contrast_enforced)),
            JValue::Int(tri_state(bars.navigation_bar_contrast_enforced)),
        ],
    );
    finish(&mut env, called, "apply")
}

/// A switch the platform may be left to decide, the way `FrusSystemBars` reads one:
/// `1` on, `0` off, `-1` untouched.
fn tri_state(value: Option<bool>) -> i32 {
    match value {
        Some(true) => 1,
        Some(false) => 0,
        None => -1,
    }
}

/// Shows or hides the bars: `mode` is one of `FrusSystemBars.MODE_*`, and the two flags say
/// which bar stays in its manual mode. Returns whether the request reached the Java side.
pub(crate) fn set_mode(mode: i32, show_status: bool, show_navigation: bool) -> bool {
    let Some(handle) = HANDLE.get() else {
        return false;
    };
    let Ok(mut env) = handle.vm.attach_current_thread_permanently() else {
        return false;
    };
    let class: &JClass = handle.class.as_obj().into();
    let called = env.call_static_method(
        class,
        "setMode",
        "(Landroid/app/Activity;IZZ)V",
        &[
            JValue::Object(handle.activity.as_obj()),
            JValue::Int(mode),
            JValue::Bool(show_status as u8),
            JValue::Bool(show_navigation as u8),
        ],
    );
    finish(&mut env, called, "setMode")
}

/// Keeps the window out of screenshots, recordings, screen sharing and the recent-apps
/// preview — `FLAG_SECURE` — or lets it be captured again (milestone 989). Returns whether
/// the request reached the Java side.
///
/// Through Java, not android-activity's `set_window_flags`: in android-activity 0.6.1 that
/// takes its state's lock for writing, while the shell runs inside `poll_events`, which
/// holds it for reading. Called from the loop it never returned; called from another thread
/// it waited for a write that the loop's next read then queued behind, and the application
/// stopped responding either way (both seen on an emulator).
pub(crate) fn set_secure(secure: bool) -> bool {
    let Some(handle) = HANDLE.get() else {
        return false;
    };
    let Ok(mut env) = handle.vm.attach_current_thread_permanently() else {
        return false;
    };
    let class: &JClass = handle.class.as_obj().into();
    let called = env.call_static_method(
        class,
        "setSecure",
        "(Landroid/app/Activity;Z)V",
        &[
            JValue::Object(handle.activity.as_obj()),
            JValue::Bool(secure as u8),
        ],
    );
    finish(&mut env, called, "setSecure")
}

/// Whether a call went through, clearing the exception a failed one leaves behind.
fn finish(
    env: &mut JNIEnv,
    called: Result<jni::objects::JValueOwned<'_>, jni::errors::Error>,
    what: &str,
) -> bool {
    match called {
        Ok(_) => true,
        Err(err) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            log::warn!("system bars: {what} failed ({err})");
            false
        }
    }
}

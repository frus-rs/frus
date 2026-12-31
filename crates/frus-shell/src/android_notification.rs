// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Notifications on Android** (milestone 703): [`crate::SystemNotification`] posted through
//! `FrusNotifications` in the bundled dex.
//!
//! - **The channel.** Android 8 and later file every notification under a channel the person
//!   can tune in the settings: one for notifications, one for silent ones, made the first time.
//! - **The permission.** From Android 13 the person must allow notifications. The first one asks
//!   them, and waits for their answer; the application's manifest must ask for the permission
//!   (`android.permission.POST_NOTIFICATIONS`), or the system answers no without asking. A
//!   refusal leaves the permission as it was, so it is read from the question's dialog going
//!   away — the window getting its focus back — or from no dialog coming at all, which is how
//!   Android answers once the person has said no twice (milestone 705).
//! - **The answer.** A click opens the application through its launch intent, which brings the
//!   running one forward. A button or a dismissal is a broadcast the Java side records. So a
//!   notification that left the shade with nothing recorded was clicked: this polls for that,
//!   as the call is waiting anyway.
//!
//! As with the other bridges, every failure clears the Java exception it left.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};

use crate::notification::{
    left_the_shade, NotificationError, NotificationResponse, SystemNotification,
};
use crate::permission::{question, Question};

struct Handle {
    vm: JavaVM,
    class: GlobalRef,
    activity: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRefs are shareable across threads, per the JNI contract.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

static HANDLE: OnceLock<Handle> = OnceLock::new();

/// The package's receiver of the buttons (milestone 1060). `frus build` declares it, with its code,
/// for an application whose library holds this name: it is written nowhere else.
const RECEIVER: &str = "dev.frus.FrusNotificationReceiver";

/// How often the shade is looked at while a notification waits for its answer.
const POLL: Duration = Duration::from_millis(250);

/// How long a notification may take to be in the shade.
const APPEARS: Duration = Duration::from_secs(5);

/// Loads `FrusNotifications` from the bundled dex, through the loader the input bridge made. A
/// failure costs the notifications only.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    match try_install(env, loader, activity) {
        Ok(handle) => {
            let _ = HANDLE.set(handle);
        }
        Err(err) => {
            clear_exception(env);
            log::warn!("notifications unavailable ({err})");
        }
    }
}

fn try_install(
    env: &mut JNIEnv,
    loader: &JObject,
    activity: &JObject,
) -> Result<Handle, jni::errors::Error> {
    let name = env.new_string("dev.frus.input.FrusNotifications")?;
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

/// The buttons go to this window from now on, and those pressed while the application was closed are
/// given to it (milestone 1060). Once, before the first frame.
pub(crate) fn listen() {
    let Some(handle) = HANDLE.get() else {
        return;
    };
    let Ok(mut env) = handle.vm.attach_current_thread_permanently() else {
        return;
    };
    let class: &JClass = handle.class.as_obj().into();
    let listening = env.new_string(RECEIVER).and_then(|name| {
        env.call_static_method(
            class,
            "listen",
            "(Landroid/app/Activity;Ljava/lang/String;)V",
            &[
                JValue::Object(handle.activity.as_obj()),
                JValue::Object(&name),
            ],
        )
    });
    if let Err(err) = listening {
        clear_exception(&mut env);
        log::warn!("the buttons of notifications are not heard ({err})");
    }
}

/// Takes away the notification with this key, a background job's too (milestone 1061).
pub(crate) fn dismiss(key: &str) -> Result<(), NotificationError> {
    let handle = HANDLE
        .get()
        .ok_or_else(|| failed("the notification bridge was not loaded"))?;
    let mut env = handle
        .vm
        .attach_current_thread_permanently()
        .map_err(|err| failed(&format!("no Java thread ({err})")))?;
    let class: &JClass = handle.class.as_obj().into();
    let gone = string(&mut env, key).and_then(|key| {
        env.call_static_method(
            class,
            "dismiss",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[
                JValue::Object(handle.activity.as_obj()),
                JValue::Object(&key),
            ],
        )
    });
    gone.map(drop).map_err(|err| {
        clear_exception(&mut env);
        NotificationError(format!("the notification could not be taken away: {err}"))
    })
}

/// Shows `notification` and waits for its answer.
pub(crate) fn show(
    notification: &SystemNotification,
) -> Result<NotificationResponse, NotificationError> {
    let handle = HANDLE
        .get()
        .ok_or_else(|| failed("the notification bridge was not loaded"))?;
    let mut env = handle
        .vm
        .attach_current_thread_permanently()
        .map_err(|err| failed(&format!("no Java thread ({err})")))?;
    let result = run(&mut env, handle, notification);
    if result.is_err() {
        clear_exception(&mut env);
    }
    result
}

fn failed(why: &str) -> NotificationError {
    NotificationError(format!("the notification could not be shown: {why}"))
}

fn run(
    env: &mut JNIEnv,
    handle: &Handle,
    notification: &SystemNotification,
) -> Result<NotificationResponse, NotificationError> {
    let jni = |err: jni::errors::Error| failed(&err.to_string());
    let class: &JClass = handle.class.as_obj().into();
    let activity = handle.activity.as_obj();
    let allowed = |env: &mut JNIEnv| {
        env.call_static_method(
            class,
            "allowed",
            "(Landroid/app/Activity;)I",
            &[JValue::Object(activity)],
        )
        .and_then(|value| value.i())
    };
    let focused = |env: &mut JNIEnv| {
        env.call_static_method(
            class,
            "focused",
            "(Landroid/app/Activity;)Z",
            &[JValue::Object(activity)],
        )
        .and_then(|value| value.z())
    };
    // Android 13 and later: ask, then wait for the person's answer — which a refusal does not
    // show in the permission, only in the dialog going away (see `question`).
    let mut unanswered = false;
    if allowed(env).map_err(jni)? == 0 {
        env.call_static_method(
            class,
            "ask",
            "(Landroid/app/Activity;)V",
            &[JValue::Object(activity)],
        )
        .map_err(jni)?;
        let asked = Instant::now();
        let mut was_away = false;
        loop {
            let has_focus = focused(env).map_err(jni)?;
            was_away |= !has_focus;
            match question(
                allowed(env).map_err(jni)?,
                has_focus,
                was_away,
                asked.elapsed(),
            ) {
                Question::Open => std::thread::sleep(POLL),
                Question::Settled => break,
                Question::Unanswered => {
                    unanswered = true;
                    break;
                }
            }
        }
    }
    match allowed(env).map_err(jni)? {
        1 => {}
        0 if unanswered => return Err(failed("the person did not answer whether it may")),
        0 => return Err(failed("the person did not allow notifications")),
        _ => {
            return Err(failed(
                "notifications are turned off for the application, or its manifest does not \
                 ask for android.permission.POST_NOTIFICATIONS",
            ))
        }
    }

    let title = string(env, &notification.title).map_err(jni)?;
    let body = string(env, &notification.body).map_err(jni)?;
    let ids: Vec<&str> = notification
        .buttons
        .iter()
        .map(|(id, _)| id.as_str())
        .collect();
    let labels: Vec<&str> = notification
        .buttons
        .iter()
        .map(|(_, label)| label.as_str())
        .collect();
    let opens: Vec<u8> = ids.iter().map(|id| notification.opens(id).into()).collect();
    let ids = strings(env, &ids).map_err(jni)?;
    let labels = strings(env, &labels).map_err(jni)?;
    let flags = env.new_boolean_array(opens.len() as i32).map_err(jni)?;
    env.set_boolean_array_region(&flags, 0, &opens)
        .map_err(jni)?;
    let data = string(env, &notification.data).map_err(jni)?;
    let key = match &notification.key {
        Some(key) => string(env, key).map_err(jni)?,
        None => JObject::null(),
    };
    let image = match &notification.image {
        Some(path) => string(env, &path.to_string_lossy()).map_err(jni)?,
        None => JObject::null(),
    };
    let id = env
        .call_static_method(
            class,
            "post",
            "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;\
             [Ljava/lang/String;[ZLjava/lang/String;ZLjava/lang/String;Ljava/lang/String;)I",
            &[
                JValue::Object(activity),
                JValue::Object(&title),
                JValue::Object(&body),
                JValue::Object(&ids),
                JValue::Object(&labels),
                JValue::Object(&flags),
                JValue::Object(&image),
                JValue::Bool(notification.silent.into()),
                JValue::Object(&data),
                JValue::Object(&key),
            ],
        )
        .and_then(|value| value.i())
        .map_err(jni)?;
    if id == 0 {
        return Err(failed("the system has no notification service"));
    }

    let answer = |env: &mut JNIEnv| -> Result<Option<String>, jni::errors::Error> {
        let object = env
            .call_static_method(class, "answer", "(I)Ljava/lang/String;", &[JValue::Int(id)])?
            .l()?;
        if object.is_null() {
            return Ok(None);
        }
        Ok(Some(env.get_string(&JString::from(object))?.into()))
    };
    let active = |env: &mut JNIEnv| {
        env.call_static_method(
            class,
            "active",
            "(Landroid/app/Activity;I)Z",
            &[JValue::Object(activity), JValue::Int(id)],
        )
        .and_then(|value| value.z())
    };
    // The system puts it in the shade a moment after it was posted: not there yet is not gone
    // (milestone 1060).
    let posted = Instant::now();
    let mut seen = false;
    loop {
        if let Some(recorded) = answer(env).map_err(jni)? {
            return Ok(left_the_shade(Some(&recorded)));
        }
        if active(env).map_err(jni)? {
            seen = true;
        } else if !seen {
            if posted.elapsed() > APPEARS {
                log::warn!("a notification was not shown: its channel is turned off, or too many were posted at once");
                return Ok(NotificationResponse::Closed);
            }
        } else {
            // Gone from the shade: a dismissal's broadcast may still be on its way.
            std::thread::sleep(POLL * 2);
            return Ok(left_the_shade(answer(env).map_err(jni)?.as_deref()));
        }
        std::thread::sleep(POLL);
    }
}

/// A Java string.
fn string<'local>(
    env: &mut JNIEnv<'local>,
    text: &str,
) -> Result<JObject<'local>, jni::errors::Error> {
    env.new_string(text).map(JObject::from)
}

/// A Java array of strings.
fn strings<'local>(
    env: &mut JNIEnv<'local>,
    texts: &[&str],
) -> Result<JObject<'local>, jni::errors::Error> {
    let array = env.new_object_array(texts.len() as i32, "java/lang/String", JObject::null())?;
    for (i, text) in texts.iter().enumerate() {
        let text = env.new_string(text)?;
        env.set_object_array_element(&array, i as i32, text)?;
    }
    Ok(array.into())
}

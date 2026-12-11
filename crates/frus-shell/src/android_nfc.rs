// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **NFC on Android** (milestone 934), through `FrusNfc` in the bundled dex: the adapter's
//! reader mode, the tags it reads handed to [`crate::nfc::deliver`] from the system's thread,
//! the pending write done there too, while the tag is still held.

use std::sync::{Arc, OnceLock};

use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JObjectArray, JString, JValue};
use jni::sys::jint;
use jni::{JNIEnv, JavaVM};

use crate::nfc::{self, Availability, NdefInfo, NdefMessage, NfcError, Tag, WriteSlot};

struct Handle {
    vm: JavaVM,
    class: GlobalRef,
    activity: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRefs are shareable across threads, per the JNI contract.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

static HANDLE: OnceLock<Handle> = OnceLock::new();

fn clear_exception(env: &mut JNIEnv) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

/// Loads `FrusNfc` from the bundled dex and wires its natives. A failure costs only NFC.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    let loaded = (|| -> Result<GlobalRef, jni::errors::Error> {
        let name = env.new_string("dev.frus.input.FrusNfc")?;
        let class = env
            .call_method(
                loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        let class: JClass = class.into();
        env.register_native_methods(
            &class,
            &[
                jni::NativeMethod {
                    name: "nativeTag".into(),
                    sig: "([B[Ljava/lang/String;[BII)V".into(),
                    fn_ptr: native_tag as *mut _,
                },
                jni::NativeMethod {
                    name: "nativeWritten".into(),
                    sig: "(IILjava/lang/String;)V".into(),
                    fn_ptr: native_written as *mut _,
                },
            ],
        )?;
        env.new_global_ref(&class)
    })();
    let class = match loaded {
        Ok(class) => class,
        Err(err) => {
            clear_exception(env);
            log::warn!("nfc unavailable ({err})");
            return;
        }
    };
    let (Ok(vm), Ok(activity)) = (env.get_java_vm(), env.new_global_ref(activity)) else {
        clear_exception(env);
        return;
    };
    let _ = HANDLE.set(Handle {
        vm,
        class,
        activity,
    });
}

/// Calls a static method of `FrusNfc` with the activity, on the calling thread.
fn call<T>(
    work: impl FnOnce(&mut JNIEnv, &JClass, &JObject) -> Result<T, jni::errors::Error>,
) -> Option<T> {
    let handle = HANDLE.get()?;
    let mut env = handle.vm.attach_current_thread_permanently().ok()?;
    let class: &JClass = handle.class.as_obj().into();
    let result = work(&mut env, class, handle.activity.as_obj());
    if let Err(err) = &result {
        clear_exception(&mut env);
        log::warn!("nfc: {err}");
    }
    result.ok()
}

pub(crate) fn availability() -> Availability {
    let state = call(|env, class, activity| {
        env.call_static_method(
            class,
            "state",
            "(Landroid/app/Activity;)I",
            &[JValue::Object(activity)],
        )?
        .i()
    });
    match state {
        Some(1) => Availability::Enabled,
        Some(0) => Availability::Disabled,
        _ => Availability::Unsupported,
    }
}

pub(crate) fn open_settings() -> bool {
    call(|env, class, activity| {
        env.call_static_method(
            class,
            "openSettings",
            "(Landroid/app/Activity;)Z",
            &[JValue::Object(activity)],
        )?
        .z()
    })
    .unwrap_or(false)
}

pub(crate) fn listen(on: bool) {
    log::debug!("nfc: listening {on}");
    call(|env, class, activity| {
        env.call_static_method(
            class,
            "listen",
            "(Landroid/app/Activity;Z)V",
            &[JValue::Object(activity), JValue::Bool(on.into())],
        )?
        .v()
    });
}

fn set_pending(message: Option<&[u8]>) {
    call(|env, class, activity| {
        let bytes = match message {
            Some(bytes) => JObject::from(env.byte_array_from_slice(bytes)?),
            None => JObject::null(),
        };
        env.call_static_method(
            class,
            "setPending",
            "(Landroid/app/Activity;[B)V",
            &[JValue::Object(activity), JValue::Object(&bytes)],
        )?
        .v()
    });
}

pub(crate) fn write(message: &NdefMessage, slot: Arc<WriteSlot>) {
    if HANDLE.get().is_none() {
        slot.answer(Err(NfcError::Unsupported));
        return;
    }
    set_pending(Some(&message.to_bytes()));
}

pub(crate) fn cancel_write() {
    set_pending(None);
}

/// `FrusNfc.nativeTag`: a tag held to the device, on a thread of the system's.
extern "system" fn native_tag(
    mut env: JNIEnv,
    _class: JClass,
    id: JByteArray,
    technologies: JObjectArray,
    message: JByteArray,
    ndef: jint,
    capacity: jint,
) {
    let id = if id.is_null() {
        Vec::new()
    } else {
        env.convert_byte_array(&id).unwrap_or_default()
    };
    let mut names = Vec::new();
    if !technologies.is_null() {
        let count = env.get_array_length(&technologies).unwrap_or(0);
        for index in 0..count {
            let Ok(name) = env.get_object_array_element(&technologies, index) else {
                continue;
            };
            let name = JString::from(name);
            let text: Option<String> = env.get_string(&name).ok().map(String::from);
            names.extend(text);
        }
    }
    let message = if message.is_null() {
        None
    } else {
        env.convert_byte_array(&message).ok().and_then(|bytes| {
            match NdefMessage::from_bytes(&bytes) {
                Ok(message) => Some(message),
                Err(err) => {
                    log::warn!("nfc: the tag's message is unreadable ({err})");
                    None
                }
            }
        })
    };
    clear_exception(&mut env);
    let tag = Tag {
        id,
        technologies: names,
        message,
        ndef: (ndef >= 0).then_some(NdefInfo {
            writable: ndef == 1,
            capacity: capacity.max(0) as usize,
        }),
    };
    log::debug!(
        "nfc: tag {} ({} technologies, {} records)",
        tag.id_hex(),
        tag.technologies.len(),
        tag.message.as_ref().map_or(0, |m| m.records.len())
    );
    nfc::deliver(tag);
}

/// `FrusNfc.nativeWritten`: the pending write's outcome.
extern "system" fn native_written(
    mut env: JNIEnv,
    _class: JClass,
    code: jint,
    capacity: jint,
    why: JString,
) {
    let why: Option<String> = if why.is_null() {
        None
    } else {
        env.get_string(&why).ok().map(String::from)
    };
    clear_exception(&mut env);
    nfc::written(outcome(code, capacity, why));
}

/// What `FrusNfc` reports a write did.
fn outcome(code: i32, capacity: i32, why: Option<String>) -> Result<(), NfcError> {
    match code {
        0 => Ok(()),
        1 => Err(NfcError::NotNdef),
        2 => Err(NfcError::ReadOnly),
        3 => Err(NfcError::TooLarge {
            capacity: capacity.max(0) as usize,
        }),
        4 => Err(NfcError::Lost),
        _ => Err(NfcError::Failed(
            why.unwrap_or_else(|| format!("answer {code}")),
        )),
    }
}

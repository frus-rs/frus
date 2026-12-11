// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The contact picker on Android** (milestone 935), through `FrusContacts` in the bundled
//! dex: `ACTION_PICK` started from a fragment, the entry read off the main thread and handed
//! to [`crate::contacts::answered`] as tagged values.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JObjectArray, JString, JValue};
use jni::sys::jint;
use jni::{JNIEnv, JavaVM};

use crate::contacts::{self, Contact, ContactsError, Field};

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

/// Loads `FrusContacts` from the bundled dex and wires its native. A failure costs only the
/// picker.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    let loaded = (|| -> Result<GlobalRef, jni::errors::Error> {
        let name = env.new_string("dev.frus.input.FrusContacts")?;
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
            &[jni::NativeMethod {
                name: "nativePicked".into(),
                sig: "(I[Ljava/lang/String;)V".into(),
                fn_ptr: native_picked as *mut _,
            }],
        )?;
        env.new_global_ref(&class)
    })();
    let class = match loaded {
        Ok(class) => class,
        Err(err) => {
            clear_exception(env);
            log::warn!("contact picker unavailable ({err})");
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

pub(crate) fn is_supported() -> bool {
    HANDLE.get().is_some()
}

/// Asks `FrusContacts.pick` to open the picker; false when it could not be asked.
fn open(mode: contacts::Mode) -> bool {
    let Some(handle) = HANDLE.get() else {
        return false;
    };
    let Ok(mut env) = handle.vm.attach_current_thread_permanently() else {
        return false;
    };
    let class: &JClass = handle.class.as_obj().into();
    let opened = env
        .call_static_method(
            class,
            "pick",
            "(Landroid/app/Activity;I)Z",
            &[
                JValue::Object(handle.activity.as_obj()),
                JValue::Int(mode as i32),
            ],
        )
        .and_then(|value| value.z());
    match opened {
        Ok(opened) => opened,
        Err(err) => {
            clear_exception(&mut env);
            log::warn!("contacts: {err}");
            false
        }
    }
}

pub(crate) async fn pick(fields: &[Field]) -> Result<Option<Contact>, ContactsError> {
    if HANDLE.get().is_none() {
        return Err(ContactsError::Unsupported);
    }
    let mode = contacts::mode_for(fields);
    contacts::waiting(|| open(mode)).await
}

/// `FrusContacts.nativePicked`: the picker's answer, on a thread of the system's.
extern "system" fn native_picked(
    mut env: JNIEnv,
    _class: JClass,
    code: jint,
    values: JObjectArray,
) {
    let mut texts = Vec::new();
    if !values.is_null() {
        let count = env.get_array_length(&values).unwrap_or(0);
        for index in 0..count {
            let Ok(value) = env.get_object_array_element(&values, index) else {
                continue;
            };
            let value = JString::from(value);
            let text: Option<String> = env.get_string(&value).ok().map(String::from);
            texts.extend(text);
        }
    }
    clear_exception(&mut env);
    let answer = match code {
        0 => Ok(None),
        1 => Ok(Some(Contact::from_tagged(&texts))),
        _ => Err(ContactsError::Failed(
            texts
                .into_iter()
                .next()
                .unwrap_or_else(|| format!("answer {code}")),
        )),
    };
    if let Ok(Some(contact)) = &answer {
        // Counts only: what a contact holds is the user's own.
        log::debug!(
            "contacts: picked (name {}, {} phones, {} emails, {} addresses)",
            contact.name.is_some(),
            contact.phones.len(),
            contact.emails.len(),
            contact.addresses.len()
        );
    }
    contacts::answered(answer);
}

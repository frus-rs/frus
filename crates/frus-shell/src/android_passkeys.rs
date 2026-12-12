// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Passkeys on Android** (feature `passkeys`, milestone 938), through `FrusPasskey` in the
//! bundled dex: the system's `CredentialManager`, Android 14 and later. Its outcome reaches
//! [`crate::passkeys::answered`] when the sheet closes.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jint;
use jni::{JNIEnv, JavaVM};

use crate::passkeys::{self, PasskeyError};

struct Handle {
    vm: JavaVM,
    class: GlobalRef,
    activity: GlobalRef,
    supported: bool,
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

/// Loads `FrusPasskey` from the bundled dex and wires its native. A failure costs only
/// passkeys.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    let loaded = (|| -> Result<(GlobalRef, bool), jni::errors::Error> {
        let name = env.new_string("dev.frus.input.FrusPasskey")?;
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
                name: "nativePasskey".into(),
                sig: "(ILjava/lang/String;)V".into(),
                fn_ptr: native_passkey as *mut _,
            }],
        )?;
        let supported = env
            .call_static_method(
                &class,
                "supported",
                "(Landroid/app/Activity;)Z",
                &[JValue::Object(activity)],
            )?
            .z()?;
        Ok((env.new_global_ref(&class)?, supported))
    })();
    let (class, supported) = match loaded {
        Ok(loaded) => loaded,
        Err(err) => {
            clear_exception(env);
            log::warn!("passkeys unavailable ({err})");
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
        supported,
    });
}

pub(crate) fn is_supported() -> bool {
    HANDLE.get().is_some_and(|handle| handle.supported)
}

/// Asks `FrusPasskey.<method>` to open the sheet; false when it could not be asked.
fn open(method: &str, json: &str) -> bool {
    let Some(handle) = HANDLE.get() else {
        return false;
    };
    let Ok(mut env) = handle.vm.attach_current_thread_permanently() else {
        return false;
    };
    let class: &JClass = handle.class.as_obj().into();
    let opened = (|| -> Result<bool, jni::errors::Error> {
        let json = env.new_string(json)?;
        env.call_static_method(
            class,
            method,
            "(Landroid/app/Activity;Ljava/lang/String;)Z",
            &[
                JValue::Object(handle.activity.as_obj()),
                JValue::Object(&json),
            ],
        )?
        .z()
    })();
    match opened {
        Ok(opened) => opened,
        Err(err) => {
            clear_exception(&mut env);
            log::warn!("passkeys: {err}");
            false
        }
    }
}

pub(crate) async fn create(json: &str) -> Result<String, PasskeyError> {
    if !is_supported() {
        return Err(PasskeyError::Unsupported);
    }
    passkeys::waiting(|| open("create", json)).await
}

pub(crate) async fn get(json: &str) -> Result<String, PasskeyError> {
    if !is_supported() {
        return Err(PasskeyError::Unsupported);
    }
    passkeys::waiting(|| open("get", json)).await
}

/// What `FrusPasskey`'s codes mean.
pub(crate) fn outcome(code: jint, text: Option<String>) -> Result<String, PasskeyError> {
    match code {
        0 => match text {
            Some(json) if serde_json::from_str::<serde_json::Value>(&json).is_ok() => Ok(json),
            _ => Err(PasskeyError::Failed("the answer is not JSON".into())),
        },
        1 => Err(PasskeyError::Cancelled),
        2 => Err(PasskeyError::AlreadyRegistered),
        3 => Err(PasskeyError::NoCredential),
        4 => Err(PasskeyError::Unsupported),
        _ => Err(PasskeyError::Failed(
            text.unwrap_or_else(|| format!("outcome {code}")),
        )),
    }
}

/// `FrusPasskey.nativePasskey`: the sheet's outcome, on the main thread.
extern "system" fn native_passkey(mut env: JNIEnv, _class: JClass, code: jint, text: JString) {
    let text: Option<String> = if text.is_null() {
        None
    } else {
        env.get_string(&text).ok().map(String::from)
    };
    clear_exception(&mut env);
    let outcome = outcome(code, text);
    log::debug!("passkeys: {:?}", outcome.as_ref().map(|_| "answered"));
    passkeys::answered(outcome);
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Printing on Android** (milestone 937), through `FrusPrint` in the bundled dex: the
//! document handed to `PrintManager`, its outcome handed to [`crate::printing::answered`] when
//! the print dialog finishes.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jint;
use jni::{JNIEnv, JavaVM};

use crate::printing::{self, PrintError, PrintOutcome};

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

/// Loads `FrusPrint` from the bundled dex and wires its native. A failure costs only printing.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    let loaded = (|| -> Result<GlobalRef, jni::errors::Error> {
        let name = env.new_string("dev.frus.input.FrusPrint")?;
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
                name: "nativePrinted".into(),
                sig: "(ILjava/lang/String;)V".into(),
                fn_ptr: native_printed as *mut _,
            }],
        )?;
        env.new_global_ref(&class)
    })();
    let class = match loaded {
        Ok(class) => class,
        Err(err) => {
            clear_exception(env);
            log::warn!("printing unavailable ({err})");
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

/// Asks `FrusPrint.print` to open the dialog; false when it could not be asked.
fn open(name: &str, pdf: &[u8]) -> bool {
    let Some(handle) = HANDLE.get() else {
        return false;
    };
    let Ok(mut env) = handle.vm.attach_current_thread_permanently() else {
        return false;
    };
    let class: &JClass = handle.class.as_obj().into();
    let opened = (|| -> Result<bool, jni::errors::Error> {
        let name = env.new_string(name)?;
        let pdf = env.byte_array_from_slice(pdf)?;
        env.call_static_method(
            class,
            "print",
            "(Landroid/app/Activity;Ljava/lang/String;[B)Z",
            &[
                JValue::Object(handle.activity.as_obj()),
                JValue::Object(&name),
                JValue::Object(&pdf),
            ],
        )?
        .z()
    })();
    match opened {
        Ok(opened) => opened,
        Err(err) => {
            clear_exception(&mut env);
            log::warn!("printing: {err}");
            false
        }
    }
}

pub(crate) async fn print_pdf(name: &str, pdf: &[u8]) -> Result<PrintOutcome, PrintError> {
    if HANDLE.get().is_none() {
        return Err(PrintError::Unsupported);
    }
    printing::waiting(|| open(name, pdf)).await
}

/// `FrusPrint.nativePrinted`: the dialog's outcome, on the main thread.
extern "system" fn native_printed(mut env: JNIEnv, _class: JClass, code: jint, why: JString) {
    let why: Option<String> = if why.is_null() {
        None
    } else {
        env.get_string(&why).ok().map(String::from)
    };
    clear_exception(&mut env);
    let outcome = match code {
        0 => Ok(PrintOutcome::Cancelled),
        1 => Ok(PrintOutcome::Sent),
        _ => Err(PrintError::Failed(
            why.unwrap_or_else(|| format!("outcome {code}")),
        )),
    };
    log::debug!("printing: {outcome:?}");
    printing::answered(outcome);
}

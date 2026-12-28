// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Android**: Google Play services' SMS User Consent and SMS Retriever APIs, through
//! `FrusSms` (a dex of its own, compiled in with the `sms-code` feature and loaded the first
//! time it is needed). The libraries are not in that dex: `frus build` finds
//! [`PLAY_SMS_MARKER`] in the application's library and puts them into the package, and
//! `FrusSms` reaches them through its parent class loader.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, JavaVM};

use super::{Answer, SmsCodeError, SmsMessage};

/// What `frus build` looks for in an application's library to put Google Play services' SMS
/// libraries into its package, with the version of the SMS library: the one `FrusSms` is
/// compiled against (`scripts/build-sms-dex.sh`). It must be kept in the library: [`loaded`]
/// logs it.
pub(crate) const PLAY_SMS_MARKER: &str = "frus-play-services-sms=18.1.0;";

static SMS_DEX: &[u8] = include_bytes!("../../assets/frus_sms.dex");

struct Origin {
    vm: JavaVM,
    loader: GlobalRef,
    activity: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRefs are shareable across threads, per the JNI contract.
unsafe impl Send for Origin {}
unsafe impl Sync for Origin {}

static ORIGIN: OnceLock<Origin> = OnceLock::new();

/// `FrusSms`, once loaded; `None` when it could not be.
static CLASS: OnceLock<Option<GlobalRef>> = OnceLock::new();

fn clear_exception(env: &mut JNIEnv) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

/// Keeps what loading the class will take, at start-up: nothing is loaded yet.
pub(crate) fn remember(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    let origin = (|| -> jni::errors::Result<Origin> {
        Ok(Origin {
            vm: env.get_java_vm()?,
            loader: env.new_global_ref(loader)?,
            activity: env.new_global_ref(activity)?,
        })
    })();
    match origin {
        Ok(origin) => {
            let _ = ORIGIN.set(origin);
        }
        Err(err) => {
            clear_exception(env);
            log::warn!("sms codes unavailable ({err})");
        }
    }
}

fn load_class<'a>(
    env: &mut JNIEnv<'a>,
    loader: &JObject,
    name: &str,
) -> jni::errors::Result<JClass<'a>> {
    let name = env.new_string(name)?;
    Ok(env
        .call_method(
            loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?
        .into())
}

/// `FrusSms`, loaded the first time: the libraries must be in the package.
fn loaded() -> Option<&'static GlobalRef> {
    CLASS
        .get_or_init(|| {
            log::info!(
                "sms codes: Google Play services ({})",
                std::hint::black_box(PLAY_SMS_MARKER)
            );
            let origin = ORIGIN.get()?;
            let mut env = origin.vm.attach_current_thread_permanently().ok()?;
            if load_class(
                &mut env,
                origin.loader.as_obj(),
                "com.google.android.gms.auth.api.phone.SmsRetriever",
            )
            .is_err()
            {
                clear_exception(&mut env);
                log::warn!(
                    "sms codes: Google Play services' SMS library is not in the package; build \
                     the application with `frus build` or `frus run`, which add it"
                );
                return None;
            }
            let made = env.with_local_frame(8, |env| -> jni::errors::Result<GlobalRef> {
                // SAFETY: the bytes are static; the buffer only reads them.
                let buffer = unsafe {
                    env.new_direct_byte_buffer(SMS_DEX.as_ptr() as *mut u8, SMS_DEX.len())
                }?;
                let loader = env.new_object(
                    "dalvik/system/InMemoryDexClassLoader",
                    "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
                    &[
                        JValue::Object(&buffer),
                        JValue::Object(origin.loader.as_obj()),
                    ],
                )?;
                let class = load_class(env, &loader, "dev.frus.sms.FrusSms")?;
                env.register_native_methods(
                    &class,
                    &[jni::NativeMethod {
                        name: "nativeAnswer".into(),
                        sig: "(JILjava/lang/String;)V".into(),
                        fn_ptr: native_answer as *mut _,
                    }],
                )?;
                env.new_global_ref(class)
            });
            match made {
                Ok(class) => Some(class),
                Err(err) => {
                    clear_exception(&mut env);
                    log::warn!("sms codes unavailable ({err})");
                    None
                }
            }
        })
        .as_ref()
}

/// Calls `FrusSms.<method>` with the activity first; `Err` when it could not be called.
fn call(
    method: &str,
    sig: &str,
    args: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<Vec<GlobalRef>>,
    tail: &[JValue],
) -> Result<(), SmsCodeError> {
    let unavailable = || {
        SmsCodeError::Unavailable("Google Play services' SMS library is not in the package".into())
    };
    let class = loaded().ok_or_else(unavailable)?;
    let origin = ORIGIN.get().ok_or_else(unavailable)?;
    let mut env = origin
        .vm
        .attach_current_thread_permanently()
        .map_err(|e| SmsCodeError::Failed(e.to_string()))?;
    let called = env.with_local_frame(8, |env| -> jni::errors::Result<()> {
        let extra = args(env)?;
        let mut values: Vec<JValue> = vec![JValue::Object(origin.activity.as_obj())];
        values.extend(tail.iter().copied());
        values.extend(extra.iter().map(|r| JValue::Object(r.as_obj())));
        let class: &JClass = class.as_obj().into();
        env.call_static_method(class, method, sig, &values)?;
        Ok(())
    });
    called.map_err(|err| {
        clear_exception(&mut env);
        SmsCodeError::Failed(err.to_string())
    })
}

pub(super) fn is_supported() -> bool {
    let Some(class) = loaded() else {
        return false;
    };
    let Some(origin) = ORIGIN.get() else {
        return false;
    };
    let Ok(mut env) = origin.vm.attach_current_thread_permanently() else {
        return false;
    };
    let class: &JClass = class.as_obj().into();
    let available = env
        .call_static_method(
            class,
            "availability",
            "(Landroid/content/Context;)I",
            &[JValue::Object(origin.activity.as_obj())],
        )
        .and_then(|v| v.i());
    match available {
        Ok(code) => code == 0,
        Err(_) => {
            clear_exception(&mut env);
            false
        }
    }
}

/// Starts the consent wait for request `request`.
pub(super) fn start_consent(request: u64, sender: Option<String>) -> Result<(), SmsCodeError> {
    call(
        "consent",
        "(Landroid/app/Activity;JLjava/lang/String;)V",
        |env| {
            Ok(vec![match &sender {
                Some(sender) => {
                    let text = env.new_string(sender)?;
                    env.new_global_ref(text)?
                }
                None => env.new_global_ref(JObject::null())?,
            }])
        },
        &[JValue::Long(request as jlong)],
    )
}

pub(super) async fn consent(sender: Option<String>) -> Answer {
    super::wait(|request| start_consent(request, sender)).await
}

pub(super) async fn retrieve() -> Answer {
    super::wait(|request| {
        call(
            "retrieve",
            "(Landroid/app/Activity;J)V",
            |_| Ok(Vec::new()),
            &[JValue::Long(request as jlong)],
        )
    })
    .await
}

pub(super) fn app_hash() -> Option<String> {
    let class = loaded()?;
    let origin = ORIGIN.get()?;
    let mut env = origin.vm.attach_current_thread_permanently().ok()?;
    let hash = env.with_local_frame(4, |env| -> jni::errors::Result<Option<String>> {
        let class: &JClass = class.as_obj().into();
        let value = env
            .call_static_method(
                class,
                "appHash",
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[JValue::Object(origin.activity.as_obj())],
            )?
            .l()?;
        if value.is_null() {
            return Ok(None);
        }
        let value = JString::from(value);
        let hash: String = env.get_string(&value)?.into();
        Ok(Some(hash))
    });
    hash.unwrap_or_else(|_| {
        clear_exception(&mut env);
        None
    })
}

pub(super) fn cancel(request: u64) {
    if CLASS.get().and_then(Option::as_ref).is_none() {
        return;
    }
    let Some(origin) = ORIGIN.get() else {
        return;
    };
    let (Some(class), Ok(mut env)) = (loaded(), origin.vm.attach_current_thread_permanently())
    else {
        return;
    };
    let class: &JClass = class.as_obj().into();
    if env
        .call_static_method(class, "cancel", "(J)V", &[JValue::Long(request as jlong)])
        .is_err()
    {
        clear_exception(&mut env);
    }
}

/// `FrusSms.nativeAnswer`: a request's answer, on the main thread.
extern "system" fn native_answer(
    mut env: JNIEnv,
    _class: JClass,
    request: jlong,
    code: jint,
    text: JString,
) {
    let text: Option<String> = if text.is_null() {
        None
    } else {
        env.get_string(&text).ok().map(String::from)
    };
    clear_exception(&mut env);
    let answer = match code {
        0 => Ok(SmsMessage {
            text: text.unwrap_or_default(),
        }),
        1 => Err(SmsCodeError::Declined),
        2 => Err(SmsCodeError::TimedOut),
        3 => Err(SmsCodeError::Unavailable(text.unwrap_or_default())),
        _ => Err(SmsCodeError::Failed(
            text.unwrap_or_else(|| format!("answer {code}")),
        )),
    };
    super::answered(request as u64, answer);
}

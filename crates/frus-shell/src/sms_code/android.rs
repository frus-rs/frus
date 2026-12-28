// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Android**: the system's own application-specific SMS, through `FrusSmsToken`, and, with
//! the `sms-code` feature, Google Play services' SMS User Consent and SMS Retriever APIs,
//! through `FrusSms`. Each is a dex of its own, loaded the first time it is needed. Google's
//! libraries are not in it: `frus build` finds [`PLAY_SMS_MARKER`] in the application's library
//! and puts them into the package, and `FrusSms` reaches them through its parent class loader.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, JavaVM};

use super::{SmsCodeError, SmsMessage};

/// What `frus build` looks for in an application's library to put Google Play services' SMS
/// libraries into its package, with the version of the SMS library: the one `FrusSms` is
/// compiled against (`scripts/build-sms-dex.sh`). It must be kept in the library:
/// [`play_class`] logs it.
#[cfg(feature = "sms-code")]
pub(crate) const PLAY_SMS_MARKER: &str = "frus-play-services-sms=18.1.0;";

#[cfg(feature = "sms-code")]
static SMS_DEX: &[u8] = include_bytes!("../../assets/frus_sms.dex");
static TOKEN_DEX: &[u8] = include_bytes!("../../assets/frus_sms_token.dex");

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
#[cfg(feature = "sms-code")]
static PLAY: OnceLock<Option<GlobalRef>> = OnceLock::new();

/// `FrusSmsToken`, once loaded; `None` when it could not be.
static TOKEN: OnceLock<Option<GlobalRef>> = OnceLock::new();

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

/// The class `name` of `dex`, loaded over the application's own classes, with its
/// `nativeAnswer` bound.
fn load_dex(
    env: &mut JNIEnv,
    origin: &Origin,
    dex: &'static [u8],
    name: &str,
) -> Option<GlobalRef> {
    let made = env.with_local_frame(8, |env| -> jni::errors::Result<GlobalRef> {
        // SAFETY: the bytes are static; the buffer only reads them.
        let buffer = unsafe { env.new_direct_byte_buffer(dex.as_ptr() as *mut u8, dex.len()) }?;
        let loader = env.new_object(
            "dalvik/system/InMemoryDexClassLoader",
            "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
            &[
                JValue::Object(&buffer),
                JValue::Object(origin.loader.as_obj()),
            ],
        )?;
        let class = load_class(env, &loader, name)?;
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
            clear_exception(env);
            log::warn!("sms codes: {name} unavailable ({err})");
            None
        }
    }
}

/// `FrusSmsToken`, loaded the first time.
fn token_class() -> Option<&'static GlobalRef> {
    TOKEN
        .get_or_init(|| {
            let origin = ORIGIN.get()?;
            let mut env = origin.vm.attach_current_thread_permanently().ok()?;
            load_dex(
                &mut env,
                origin,
                TOKEN_DEX,
                "dev.frus.smstoken.FrusSmsToken",
            )
        })
        .as_ref()
}

/// `FrusSms`, loaded the first time: the libraries must be in the package.
#[cfg(feature = "sms-code")]
fn play_class() -> Option<&'static GlobalRef> {
    PLAY.get_or_init(|| {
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
                "sms codes: Google Play services' SMS library is not in the package; build the \
                 application with `frus build` or `frus run`, which add it"
            );
            return None;
        }
        load_dex(&mut env, origin, SMS_DEX, "dev.frus.sms.FrusSms")
    })
    .as_ref()
}

/// An `int` that `class.<method>(Context)` answers.
fn ask(class: Option<&GlobalRef>, method: &str) -> Option<i32> {
    let class: &JClass = class?.as_obj().into();
    let origin = ORIGIN.get()?;
    let mut env = origin.vm.attach_current_thread_permanently().ok()?;
    let answer = env
        .call_static_method(
            class,
            method,
            "(Landroid/content/Context;)I",
            &[JValue::Object(origin.activity.as_obj())],
        )
        .and_then(|v| v.i());
    answer.map_err(|_| clear_exception(&mut env)).ok()
}

/// Calls `FrusSms.<method>` with the activity first; `Err` when it could not be called.
#[cfg(feature = "sms-code")]
fn call(
    method: &str,
    sig: &str,
    args: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<Vec<GlobalRef>>,
    tail: &[JValue],
) -> Result<(), SmsCodeError> {
    let unavailable = || {
        SmsCodeError::Unavailable("Google Play services' SMS library is not in the package".into())
    };
    let class = play_class().ok_or_else(unavailable)?;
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

/// Whether Google Play services can take a request now.
#[cfg(feature = "sms-code")]
pub(super) fn play_available() -> bool {
    ask(play_class(), "availability") == Some(0)
}

/// Whether Google Play services can take a request now: never, without the feature that brings
/// them.
#[cfg(not(feature = "sms-code"))]
pub(super) fn play_available() -> bool {
    false
}

/// The tokens the system makes: 0 for none, 1 for one made for a request, 2 for the
/// application's hash as well.
fn token_support() -> i32 {
    static SUPPORT: OnceLock<i32> = OnceLock::new();
    *SUPPORT.get_or_init(|| ask(token_class(), "support").unwrap_or(0))
}

pub(super) fn token_supported(hash: bool) -> bool {
    token_support() >= if hash { 2 } else { 1 }
}

/// Starts the consent wait for request `request`.
#[cfg(feature = "sms-code")]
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

#[cfg(not(feature = "sms-code"))]
pub(super) fn start_consent(_request: u64, _sender: Option<String>) -> Result<(), SmsCodeError> {
    Err(SmsCodeError::Unavailable(
        "asking the person needs Google Play services: turn the `sms-code` feature on".into(),
    ))
}

/// Starts the wait for an SMS ending with the application's hash: through Google Play services
/// where they are, through the system otherwise.
pub(super) fn start_retrieve(request: u64) -> Result<(), SmsCodeError> {
    #[cfg(feature = "sms-code")]
    if play_available() {
        return call(
            "retrieve",
            "(Landroid/app/Activity;J)V",
            |_| Ok(Vec::new()),
            &[JValue::Long(request as jlong)],
        );
    }
    start_token(request, true, None).map(|_| ())
}

/// Asks the system for the SMS holding the token answered: the application's hash with `hash`,
/// one made for this request otherwise. With `prefixes`, separated by commas, the SMS must
/// start with one of them.
pub(super) fn start_token(
    request: u64,
    hash: bool,
    prefixes: Option<String>,
) -> Result<String, SmsCodeError> {
    if !token_supported(hash) {
        return Err(SmsCodeError::Unavailable(
            if hash {
                "the system hands over no SMS holding the application's hash (Android 10 and a \
                 phone are needed)"
            } else {
                "the system makes no SMS token (Android 8 and a phone are needed)"
            }
            .into(),
        ));
    }
    let failed = |why: &str| SmsCodeError::Failed(why.to_owned());
    let class = token_class().ok_or_else(|| failed("FrusSmsToken did not load"))?;
    let origin = ORIGIN.get().ok_or_else(|| failed("no activity"))?;
    let mut env = origin
        .vm
        .attach_current_thread_permanently()
        .map_err(|e| failed(&e.to_string()))?;
    let made = env.with_local_frame(8, |env| -> jni::errors::Result<String> {
        let prefixes = match &prefixes {
            Some(text) => JObject::from(env.new_string(text)?),
            None => JObject::null(),
        };
        let class: &JClass = class.as_obj().into();
        let token = env
            .call_static_method(
                class,
                "create",
                "(Landroid/app/Activity;JZLjava/lang/String;)Ljava/lang/String;",
                &[
                    JValue::Object(origin.activity.as_obj()),
                    JValue::Long(request as jlong),
                    JValue::Bool(hash.into()),
                    JValue::Object(&prefixes),
                ],
            )?
            .l()?;
        let token = JString::from(token);
        let token: String = env.get_string(&token)?.into();
        Ok(token)
    });
    let made = made.map_err(|err| {
        clear_exception(&mut env);
        failed(&err.to_string())
    })?;
    match made.strip_prefix('!') {
        Some(why) => Err(failed(why)),
        None => Ok(made),
    }
}

pub(super) fn app_hash() -> Option<String> {
    let class = token_class()?;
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

/// Stops waiting for request `request`, whichever of the two holds it. A class never loaded
/// holds none.
pub(super) fn cancel(request: u64) {
    #[cfg(feature = "sms-code")]
    cancel_in(PLAY.get(), request);
    cancel_in(TOKEN.get(), request);
}

fn cancel_in(class: Option<&Option<GlobalRef>>, request: u64) {
    let (Some(Some(class)), Some(origin)) = (class, ORIGIN.get()) else {
        return;
    };
    let Ok(mut env) = origin.vm.attach_current_thread_permanently() else {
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

/// `nativeAnswer` of either class: a request's answer, on the main thread.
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

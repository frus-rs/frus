// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The Android side of the connector (milestone 863): `dev.frus.plugin.PluginRuntime`, which
//! `frus build` compiles into the package with the plugins' Java and Kotlin, reached through
//! JNI. Calls cross as the wire format's bytes; answers and events come back through the
//! runtime's two natives, on whichever thread the plugin's Java answers.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::OnceLock;

use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong};
use jni::JNIEnv;

use super::{codec, wire, Call, EventSink, Handler, PluginError, Reply};
use crate::platform::android::{app_class, with_env};
use crate::platform::PlatformError;

const RUNTIME: &str = "dev.frus.plugin.PluginRuntime";

/// The runtime class, loaded through the activity's class loader, its natives registered.
static CLASS: OnceLock<GlobalRef> = OnceLock::new();

fn runtime(env: &mut JNIEnv, activity: &JObject) -> Result<GlobalRef, PlatformError> {
    if let Some(class) = CLASS.get() {
        return Ok(class.clone());
    }
    let class = app_class(env, activity, RUNTIME).map_err(|error| {
        PlatformError::Unavailable(format!(
            "the plugin runtime is not in the package ({error}); `frus build` and `frus run` \
             put it there with the plugins' code"
        ))
    })?;
    env.register_native_methods(
        &class,
        &[
            jni::NativeMethod {
                name: "nativeReply".into(),
                sig: "(JZ[B)V".into(),
                fn_ptr: native_reply as *mut _,
            },
            jni::NativeMethod {
                name: "nativeEvent".into(),
                sig: "(Ljava/lang/String;Ljava/lang/String;I[B)V".into(),
                fn_ptr: native_event as *mut _,
            },
        ],
    )?;
    let class = env.new_global_ref(&class)?;
    Ok(CLASS.get_or_init(|| class).clone())
}

fn plugin_error(error: PlatformError) -> PluginError {
    match error {
        PlatformError::Unavailable(why) => PluginError::unavailable(why),
        PlatformError::Exception(text) => PluginError::exception(text),
        other => PluginError::exception(other.to_string()),
    }
}

/// A plugin answered by its Java or Kotlin class.
pub(super) struct JavaSide {
    plugin: String,
}

impl JavaSide {
    pub(super) fn new(plugin: &str) -> Self {
        JavaSide {
            plugin: plugin.to_owned(),
        }
    }

    fn listen_call(&self, event: &str, on: bool) -> Result<(), PlatformError> {
        with_env(|env, activity| {
            let class = runtime(env, activity)?;
            let plugin = env.new_string(&self.plugin)?;
            let event = env.new_string(event)?;
            env.call_static_method(
                <&JClass>::from(class.as_obj()),
                "listen",
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Z)V",
                &[
                    JValue::Object(activity),
                    JValue::Object(&plugin),
                    JValue::Object(&event),
                    JValue::Bool(on.into()),
                ],
            )?;
            Ok(())
        })
    }
}

impl Handler for JavaSide {
    fn call(&self, call: Call, reply: Reply) {
        let args = codec::encode(call.value());
        let id = wire::hold(reply);
        let made = with_env(|env, activity| {
            let class = runtime(env, activity)?;
            let plugin = env.new_string(&self.plugin)?;
            let method = env.new_string(call.method())?;
            let bytes = env.byte_array_from_slice(&args)?;
            env.call_static_method(
                <&JClass>::from(class.as_obj()),
                "invoke",
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;J[B)V",
                &[
                    JValue::Object(activity),
                    JValue::Object(&plugin),
                    JValue::Object(&method),
                    JValue::Long(id as jlong),
                    JValue::Object(&bytes),
                ],
            )?;
            Ok(())
        });
        if let Err(error) = made {
            if let Some(reply) = wire::release(id) {
                reply.error(plugin_error(error));
            }
        }
    }

    fn listen(&self, event: &str, sink: EventSink) {
        if let Err(error) = self.listen_call(event, true) {
            sink.error(plugin_error(error));
            sink.end();
        }
    }

    fn cancel(&self, event: &str) {
        if let Err(error) = self.listen_call(event, false) {
            log::warn!("plugin {}: could not stop `{event}` ({error})", self.plugin);
        }
    }
}

/// `PluginRuntime.nativeReply(long, boolean, byte[])`: the plugin's Java answered a call.
extern "system" fn native_reply<'l>(
    env: JNIEnv<'l>,
    _class: JClass<'l>,
    call: jlong,
    ok: jboolean,
    payload: JByteArray<'l>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let bytes = env.convert_byte_array(&payload).unwrap_or_default();
        wire::complete(call as u64, ok != 0, &bytes);
    }));
}

/// `PluginRuntime.nativeEvent(String, String, int, byte[])`: the plugin's Java emitted.
extern "system" fn native_event<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    plugin: JString<'l>,
    event: JString<'l>,
    kind: jint,
    payload: JByteArray<'l>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let text = |env: &mut JNIEnv<'l>, s: &JString<'l>| -> Option<String> {
            env.get_string(s).ok().map(String::from)
        };
        let (Some(plugin), Some(event)) = (text(&mut env, &plugin), text(&mut env, &event)) else {
            return;
        };
        let bytes = env.convert_byte_array(&payload).unwrap_or_default();
        wire::event(&plugin, &event, kind, &bytes);
    }));
}

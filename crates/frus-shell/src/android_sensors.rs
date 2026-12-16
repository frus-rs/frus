// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The motion sensors, on Android** (milestone 901): [`crate::sensors`] through
//! `FrusSensors` in the bundled dex.
//!
//! Each watch is a listener of its own on the Java side, known by a number. Its readings come
//! back through `nativeReading`, on the Java side's sensor thread, and go straight into the
//! watch's queue: nothing polls.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use jni::objects::{GlobalRef, JClass, JObject, JValue};
use jni::sys::{jfloat, jlong};
use jni::{JNIEnv, JavaVM};

use crate::sensors::{Queue, Reading, Sensor, SensorError};

struct Handle {
    vm: JavaVM,
    class: GlobalRef,
    activity: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRefs are shareable across threads, per the JNI contract.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

static HANDLE: OnceLock<Handle> = OnceLock::new();

/// The watches running, by the number the Java side knows them by.
static WATCHES: Mutex<Option<HashMap<i64, Weak<Queue>>>> = Mutex::new(None);

static NEXT_ID: AtomicI64 = AtomicI64::new(1);

/// The fastest pace asked of Android: faster needs a permission from Android 12.
const FASTEST: Duration = Duration::from_millis(5);

/// Loads `FrusSensors` and wires its native. A failure costs the sensors only.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    match try_install(env, loader, activity) {
        Ok(handle) => {
            let _ = HANDLE.set(handle);
        }
        Err(err) => {
            clear_exception(env);
            log::warn!("sensors unavailable ({err})");
        }
    }
}

fn try_install(
    env: &mut JNIEnv,
    loader: &JObject,
    activity: &JObject,
) -> Result<Handle, jni::errors::Error> {
    let name = env.new_string("dev.frus.input.FrusSensors")?;
    let class: JClass = env
        .call_method(
            loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?
        .into();
    env.register_native_methods(
        &class,
        &[jni::NativeMethod {
            name: "nativeReading".into(),
            sig: "(JFFFJ)V".into(),
            fn_ptr: native_reading as *mut _,
        }],
    )?;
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

fn with_bridge<T>(
    work: impl FnOnce(&mut JNIEnv, &JClass, &JObject) -> Result<T, jni::errors::Error>,
) -> Option<T> {
    let handle = HANDLE.get()?;
    let mut env = handle.vm.attach_current_thread_permanently().ok()?;
    let class: &JClass = handle.class.as_obj().into();
    let result = work(&mut env, class, handle.activity.as_obj());
    if result.is_err() {
        clear_exception(&mut env);
    }
    result.ok()
}

extern "system" fn native_reading(
    _env: JNIEnv,
    _class: JClass,
    id: jlong,
    x: jfloat,
    y: jfloat,
    z: jfloat,
    nanos: jlong,
) {
    let queue = WATCHES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|watches| watches.get(&id))
        .and_then(Weak::upgrade);
    if let Some(queue) = queue {
        queue.push(Reading {
            x: f64::from(x),
            y: f64::from(y),
            z: f64::from(z),
            timestamp: Duration::from_nanos(nanos.max(0) as u64),
        });
    }
}

/// The number `FrusSensors` knows each sensor by.
fn kind(sensor: Sensor) -> i32 {
    match sensor {
        Sensor::Accelerometer => 0,
        Sensor::UserAccelerometer => 1,
        Sensor::Gyroscope => 2,
        Sensor::Magnetometer => 3,
        Sensor::Barometer => 4,
        Sensor::StepCounter => 5,
        Sensor::HeartRate => 6,
    }
}

pub(crate) fn available(sensor: Sensor) -> bool {
    with_bridge(|env, class, activity| {
        env.call_static_method(
            class,
            "available",
            "(Landroid/app/Activity;I)Z",
            &[JValue::Object(activity), JValue::Int(kind(sensor))],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// One listener on the Java side; dropping it unregisters the listener.
pub(crate) struct Source {
    id: i64,
}

impl Source {
    pub(crate) fn start(
        sensor: Sensor,
        interval: Duration,
        queue: Arc<Queue>,
    ) -> Result<Self, SensorError> {
        if HANDLE.get().is_none() {
            return Err(SensorError::Unsupported);
        }
        // Without its permission the step counter (Android 10 and later) or the heart rate
        // registers and never reports: say so rather than wait for ever.
        let needs = match sensor {
            Sensor::StepCounter => Some(crate::Permission::ActivityRecognition),
            Sensor::HeartRate => Some(crate::Permission::BodySensors),
            _ => None,
        };
        if let Some(permission) = needs {
            if crate::android_permission::status(permission) != crate::PermissionStatus::Granted {
                return Err(SensorError::PermissionDenied);
            }
        }
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        WATCHES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(id, Arc::downgrade(&queue));
        let period = i32::try_from(interval.max(FASTEST).as_micros()).unwrap_or(i32::MAX);
        let started = with_bridge(|env, class, activity| {
            env.call_static_method(
                class,
                "start",
                "(Landroid/app/Activity;JII)Z",
                &[
                    JValue::Object(activity),
                    JValue::Long(id),
                    JValue::Int(kind(sensor)),
                    JValue::Int(period),
                ],
            )?
            .z()
        });
        if started == Some(true) {
            Ok(Source { id })
        } else {
            forget(id);
            Err(SensorError::NotAvailable)
        }
    }
}

fn forget(id: i64) {
    if let Some(watches) = WATCHES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        watches.remove(&id);
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let id = self.id;
        let stopped = with_bridge(|env, class, activity| {
            env.call_static_method(
                class,
                "stop",
                "(Landroid/app/Activity;J)V",
                &[JValue::Object(activity), JValue::Long(id)],
            )
            .map(|_| ())
        });
        if stopped.is_none() {
            log::warn!("a sensor could not be let go of");
        }
        forget(id);
    }
}

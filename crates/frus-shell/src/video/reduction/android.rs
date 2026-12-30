// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Android**: `MediaCodec` twice, with a texture between the two, through `FrusVideoReducer`
//! in the video's dex. The Java side holds everything; this side makes it go on, and stop.

use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use jni::objects::{GlobalRef, JClass, JObject, JValue};
use jni::{JNIEnv, JavaVM};

use super::watch::Watch;
use super::{Made, Place, VideoReduction, VideoReductionError};

pub(super) fn format() -> Result<(&'static str, &'static str), VideoReductionError> {
    Ok(("mp4", "video/mp4"))
}

type Bridge = (&'static JavaVM, GlobalRef);

fn bridge() -> Result<&'static Bridge, VideoReductionError> {
    static BRIDGE: OnceLock<Option<Bridge>> = OnceLock::new();
    BRIDGE
        .get_or_init(|| crate::video::dex_class("dev.frus.video.FrusVideoReducer"))
        .as_ref()
        .ok_or(VideoReductionError::Unsupported(
            "the Android video bridge could not be loaded",
        ))
}

/// Runs `work` in a frame of its own; a pending exception becomes the error, in its words.
fn guarded<T>(
    env: &mut JNIEnv,
    work: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<T>,
) -> Result<T, String> {
    env.with_local_frame(16, |env| -> jni::errors::Result<_> {
        Ok(work(env).map_err(|err| thrown(env).unwrap_or_else(|| err.to_string())))
    })
    .unwrap_or_else(|err| Err(err.to_string()))
}

fn thrown(env: &mut JNIEnv) -> Option<String> {
    if !env.exception_check().unwrap_or(false) {
        return None;
    }
    let exception = env.exception_occurred().ok();
    let _ = env.exception_clear();
    let text = exception.and_then(|exception| {
        let text = env.call_method(&exception, "toString", "()Ljava/lang/String;", &[]);
        let text = text.ok()?.l().ok()?;
        env.get_string(&text.into()).ok().map(String::from)
    });
    let _ = env.exception_clear();
    Some(text.unwrap_or_else(|| "Android refused".into()))
}

/// The Java side, let go whatever happens.
struct Reducer(GlobalRef, &'static JavaVM);

impl Drop for Reducer {
    fn drop(&mut self) {
        if let Ok(mut env) = self.1.attach_current_thread() {
            let let_go = guarded(&mut env, |env| {
                env.call_method(&self.0, "release", "()V", &[]).map(|_| ())
            });
            if let Err(why) = let_go {
                log::warn!("video: {why}");
            }
        }
    }
}

fn int(env: &mut JNIEnv, of: &JObject, name: &str) -> jni::errors::Result<i32> {
    env.get_field(of, name, "I")?.i()
}

pub(super) fn reduce(
    from: &Place,
    to: &Path,
    how: &VideoReduction,
    watch: &Watch,
) -> Result<Made, VideoReductionError> {
    let (vm, class) = bridge()?;
    let failed = VideoReductionError::Failed;
    let mut env = vm
        .attach_current_thread()
        .map_err(|why| failed(why.to_string()))?;
    let env = &mut *env;
    let from = match from {
        Place::File(path) => path.to_string_lossy().into_owned(),
        Place::Address(url) => url.clone(),
    };
    let reducer = guarded(env, |env| {
        let from = env.new_string(from)?;
        let class: &JClass = class.as_obj().into();
        let opened = env.call_static_method(
            class,
            "open",
            "(Ljava/lang/String;)Ldev/frus/video/FrusVideoReducer;",
            &[JValue::Object(&from)],
        )?;
        let opened = opened.l()?;
        env.new_global_ref(opened)
    })
    .map(|reducer| Reducer(reducer, vm))
    .map_err(VideoReductionError::Source)?;
    let object = &reducer.0;

    let (held, degrees, has, duration) = guarded(env, |env| {
        Ok((
            (int(env, object, "width")?, int(env, object, "height")?),
            int(env, object, "degrees")?,
            int(env, object, "bitRate")?,
            env.get_field(object, "duration", "J")?.j()?,
        ))
    })
    .map_err(VideoReductionError::Source)?;
    // Limited as it stands, written as it is held.
    let lying = degrees.rem_euclid(180) == 90;
    let turned = |(a, b): (u32, u32)| if lying { (b, a) } else { (a, b) };
    let stands = turned((held.0.max(0) as u32, held.1.max(0) as u32));
    let size = how.size(stands.0, stands.1);
    let rate = how.rate(size, u32::try_from(has).ok());
    let (width, height) = turned(size);
    guarded(env, |env| {
        let to = env.new_string(to.to_string_lossy())?;
        let sound = if how.sound { how.audio_bit_rate } else { 0 };
        let numbers = [width, height, rate, sound].map(|n| JValue::Int(n as i32));
        let [width, height, rate, sound] = numbers;
        env.call_method(
            object,
            "begin",
            "(Ljava/lang/String;IIII)V",
            &[JValue::Object(&to), width, height, rate, sound],
        )
        .map(|_| ())
    })
    .map_err(failed)?;

    let mut at = 0;
    loop {
        if watch.given_up() {
            return Err(failed("given up".into()));
        }
        let ended = guarded(env, |env| {
            let ended = env.call_method(object, "step", "()Z", &[])?.z()?;
            at = env.get_field(object, "at", "J")?.j()?;
            Ok(ended)
        })
        .map_err(failed)?;
        if duration > 0 {
            watch.tell((at as f64 / duration as f64) as f32);
        }
        if ended {
            break;
        }
    }
    let length = if duration > 0 { duration } else { at };
    Ok(Made {
        duration: Duration::from_micros(length.max(0) as u64),
        size,
    })
}

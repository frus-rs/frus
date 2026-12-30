// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Android**: `MediaMetadataRetriever`, the system's own, which turns the picture upright.

use std::time::Duration;

use frus_widgets::ImageData;
use jni::errors::Result;
use jni::objects::{JObject, JValue};
use jni::JNIEnv;

use super::{Place, VideoError};
use crate::system_images::android::{pixels, with_env};

/// `OPTION_CLOSEST`: the picture of that moment, decoded from the one before that stands by
/// itself.
const CLOSEST: i32 = 3;
/// `OPTION_PREVIOUS_SYNC`: one that stands by itself.
const PREVIOUS_SYNC: i32 = 0;

pub(super) fn take(place: &Place, at: Duration) -> std::result::Result<ImageData, VideoError> {
    with_env(|env| {
        let retriever = env.new_object("android/media/MediaMetadataRetriever", "()V", &[])?;
        let taken = read(env, &retriever, place, at);
        // It holds a decoder: let go whatever happened, and with no exception waiting.
        if env.exception_check()? {
            env.exception_clear()?;
        }
        let _ = env.call_method(&retriever, "release", "()V", &[]);
        taken
    })
    .ok_or_else(|| {
        VideoError::Source("Android cannot read it, or there is no picture in it".to_owned())
    })
}

fn read(
    env: &mut JNIEnv,
    retriever: &JObject,
    place: &Place,
    at: Duration,
) -> Result<Option<ImageData>> {
    match place {
        Place::File(path) => {
            let path = env.new_string(path.to_string_lossy())?;
            let path = [JValue::Object(&path)];
            env.call_method(retriever, "setDataSource", "(Ljava/lang/String;)V", &path)?;
        }
        Place::Address(url) => {
            let url = env.new_string(url)?;
            let headers = env.new_object("java/util/HashMap", "()V", &[])?;
            env.call_method(
                retriever,
                "setDataSource",
                "(Ljava/lang/String;Ljava/util/Map;)V",
                &[JValue::Object(&url), JValue::Object(&headers)],
            )?;
        }
    }
    let at = i64::try_from(at.as_micros()).unwrap_or(i64::MAX);
    // METADATA_KEY_DURATION, in milliseconds: past the end there is nothing.
    let whole = env
        .call_method(
            retriever,
            "extractMetadata",
            "(I)Ljava/lang/String;",
            &[JValue::Int(9)],
        )?
        .l()?;
    let end = if whole.is_null() {
        i64::MAX
    } else {
        let whole: String = env.get_string(&whole.into())?.into();
        // Zero is what it says of a live recording, whose length nothing tells.
        let whole = whole.parse::<i64>().ok().filter(|whole| *whole > 0);
        whole.map_or(i64::MAX, |whole| whole.saturating_mul(1000))
    };
    // Some decoders give nothing near the end, or for a moment between two pictures: what is
    // shown a little before is nearer than nothing.
    for (at, option) in [
        (at.min(end), CLOSEST),
        (at.min(end.saturating_sub(100_000)).max(0), CLOSEST),
        (at.min(end), PREVIOUS_SYNC),
        // A WebM without an index, as a browser records one: Android cannot move in it.
        (0, CLOSEST),
    ] {
        let bitmap = env
            .call_method(
                retriever,
                "getFrameAtTime",
                "(JI)Landroid/graphics/Bitmap;",
                &[JValue::Long(at), JValue::Int(option)],
            )?
            .l()?;
        if !bitmap.is_null() {
            return pixels(env, bitmap);
        }
    }
    Ok(None)
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **What splits the screen** (milestone 1020, #594): a foldable's hinge or fold, and the
//! display's cut-outs, as the platform reports them, for
//! [`MediaQuery::display_features`](frus_widgets::MediaQuery::display_features).
//!
//! On Android the reports come from `dev.frus.input.FrusDisplayFeatures`, which listens to the
//! window manager's extensions (the system library the window manager's Jetpack library is
//! built on) and to the window's cut-outs. They arrive on the Java UI thread, in the window's
//! physical pixels; the shell reads the last one for every frame and turns it into logical
//! pixels. Every other platform reports none.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use frus_widgets::{
    DisplayFeature, DisplayFeatureState, DisplayFeatureType, DisplayFeatures, Rect,
};

/// The last report, packed six numbers a feature: left, top, width, height in the window's
/// physical pixels, the kind (1 fold, 2 hinge, 3 cut-out) and the posture (1 flat, 2 half
/// opened).
static REPORTED: Mutex<Vec<i32>> = Mutex::new(Vec::new());

/// A report came that the next frame has not read.
static CHANGED: AtomicBool = AtomicBool::new(false);

/// Keeps `packed` as the last report, and says whether it differs from the one before.
#[cfg_attr(not(android), allow(dead_code))]
pub(crate) fn store(packed: Vec<i32>) -> bool {
    let mut reported = REPORTED.lock().unwrap_or_else(|e| e.into_inner());
    if *reported == packed {
        return false;
    }
    *reported = packed;
    CHANGED.store(true, Ordering::Release);
    true
}

/// Whether a report came since the last call: the interface is built again for it.
pub(crate) fn take_changed() -> bool {
    CHANGED.swap(false, Ordering::AcqRel)
}

/// The features last reported, in logical pixels at `scale` physical pixels to one.
pub(crate) fn current(scale: f32) -> DisplayFeatures {
    let reported = REPORTED.lock().unwrap_or_else(|e| e.into_inner());
    decode(&reported, scale)
}

/// Turns a packed report into features, in logical pixels at `scale`. A feature of an
/// unknown kind is kept as [`DisplayFeatureType::Unknown`]; an incomplete one at the end is
/// dropped.
pub(crate) fn decode(packed: &[i32], scale: f32) -> DisplayFeatures {
    let scale = scale.max(0.01);
    DisplayFeatures::new(packed.as_chunks::<6>().0.iter().map(|f| {
        let kind = match f[4] {
            1 => DisplayFeatureType::Fold,
            2 => DisplayFeatureType::Hinge,
            3 => DisplayFeatureType::Cutout,
            _ => DisplayFeatureType::Unknown,
        };
        let state = match f[5] {
            1 => DisplayFeatureState::PostureFlat,
            2 => DisplayFeatureState::PostureHalfOpened,
            _ => DisplayFeatureState::Unknown,
        };
        let px = |n: i32| n as f32 / scale;
        DisplayFeature::new(
            Rect::new(px(f[0]), px(f[1]), px(f[2]), px(f[3])),
            kind,
            state,
        )
    }))
}

/// Starts the Android listener, through the bundled dex's loader. A device without the
/// window manager's extensions reports its cut-outs only.
#[cfg(android)]
pub(crate) fn install(
    env: &mut jni::JNIEnv,
    loader: &jni::objects::JObject,
    activity: &jni::objects::JObject,
) {
    use jni::objects::{JClass, JValue};
    let started = (|| -> Result<bool, jni::errors::Error> {
        let name = env.new_string("dev.frus.input.FrusDisplayFeatures")?;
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
                name: "nativeFeatures".into(),
                sig: "([I)V".into(),
                fn_ptr: native_features as *mut _,
            }],
        )?;
        env.call_static_method(
            &class,
            "start",
            "(Landroid/app/Activity;)Z",
            &[JValue::Object(activity)],
        )?
        .z()
    })();
    match started {
        Ok(true) => log::info!("display features: the window manager's extensions answer"),
        Ok(false) => log::info!("display features: no window manager extensions, cut-outs only"),
        Err(err) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            log::warn!("display features unavailable ({err})");
        }
    }
}

/// A report from the Java side: kept, and a frame asked for when it changed anything.
#[cfg(android)]
extern "system" fn native_features(
    env: jni::JNIEnv,
    _class: jni::objects::JClass,
    packed: jni::sys::jintArray,
) {
    let array = unsafe { jni::objects::JIntArray::from_raw(packed) };
    let len = env.get_array_length(&array).unwrap_or(0).max(0) as usize;
    let mut values = vec![0; len];
    if env.get_int_array_region(&array, 0, &mut values).is_err() {
        let _ = env.exception_clear();
        return;
    }
    if store(values) {
        log::info!(
            "display features: {:?}",
            decode(&REPORTED.lock().unwrap(), 1.0).as_slice()
        );
        crate::android_ime::wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packed_report_becomes_features_in_logical_pixels() {
        // The Pixel Fold half opened: a fold across the middle of a 2208 × 1840 window.
        let features = decode(&[1104, 0, 0, 1840, 1, 2, 100, 0, 40, 60, 3, 0, 1, 2], 2.0);
        assert_eq!(features.len(), 2);
        let fold = features.as_slice()[0];
        assert_eq!(fold.bounds, Rect::new(552.0, 0.0, 0.0, 920.0));
        assert_eq!(fold.kind, DisplayFeatureType::Fold);
        assert_eq!(fold.state, DisplayFeatureState::PostureHalfOpened);
        assert!(fold.obstructs());
        let cutout = features.as_slice()[1];
        assert_eq!(cutout.kind, DisplayFeatureType::Cutout);
        assert_eq!(cutout.state, DisplayFeatureState::Unknown);
    }

    #[test]
    fn a_report_is_a_change_only_when_it_differs() {
        let hinge = vec![500, 0, 20, 900, 2, 1];
        let _ = take_changed();
        assert!(store(hinge.clone()));
        assert!(take_changed());
        assert!(!store(hinge));
        assert!(!take_changed());
        assert!(store(Vec::new()));
        assert!(current(1.0).is_empty());
        let _ = take_changed();
    }
}

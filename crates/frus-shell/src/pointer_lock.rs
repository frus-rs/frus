// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What a browser and Android say of a captured pointer (milestone 1071): both answer a request
//! later, and take the pointer back on their own. `app::capture` reads it after each frame.

use std::sync::Mutex;

/// Whether the pointer is held, each time that changed or was refused.
static NEWS: Mutex<Vec<bool>> = Mutex::new(Vec::new());

/// What was said since the last time.
pub(crate) fn news() -> Vec<bool> {
    std::mem::take(&mut *NEWS.lock().unwrap_or_else(|held| held.into_inner()))
}

fn say(on: bool) {
    NEWS.lock()
        .unwrap_or_else(|held| held.into_inner())
        .push(on);
}

/// Listens to the page's pointer lock. Called once.
#[cfg(web)]
pub(crate) fn listen(window: &std::sync::Arc<winit::window::Window>) {
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    for name in ["pointerlockchange", "pointerlockerror"] {
        let (page, window) = (document.clone(), window.clone());
        let heard = Closure::<dyn FnMut()>::new(move || {
            say(name == "pointerlockchange" && page.pointer_lock_element().is_some());
            window.request_redraw();
        });
        let _ = document.add_event_listener_with_callback(name, heard.as_ref().unchecked_ref());
        // For the life of the page.
        heard.forget();
    }
}

/// Asks Android to capture the pointer, or to let go of it: whether it can, which takes Android 8.
#[cfg(android)]
pub(crate) fn ask(on: bool) -> bool {
    let mut asked = false;
    crate::android_ime::with_bridge("the pointer's capture", |env, class, _| {
        asked = env
            .call_static_method(class, "capturePointer", "(Z)Z", &[on.into()])?
            .z()?;
        Ok(())
    });
    asked
}

/// `FrusTextBridge.nativePointerCaptured`, on the thread of the views.
#[cfg(android)]
pub(crate) extern "system" fn native_pointer_captured(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    on: jni::sys::jboolean,
) {
    say(on != 0);
    crate::android_ime::wake();
}

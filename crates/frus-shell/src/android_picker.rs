// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The file and photo pickers on Android** (feature `file-picker`, milestone 907):
//! [`crate::FilePicker`] through `FrusPicker`, in a dex of its own.
//!
//! At start-up only the class loader and the activity are kept (by [`remember`]); the dex is
//! loaded the first time a picker is shown. One picker at a time: its answer comes back
//! through `nativePicked` to the request waiting for it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

use jni::objects::{GlobalRef, JClass, JLongArray, JObject, JObjectArray, JString, JValue};
use jni::sys::jlong;
use jni::{JNIEnv, JavaVM};

use crate::file_picker::{FileKind, FilePicker, PickError, PickedFile};

struct Origin {
    vm: JavaVM,
    loader: GlobalRef,
    activity: GlobalRef,
}

struct Handle {
    vm: JavaVM,
    class: GlobalRef,
    activity: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRefs are shareable across threads, per the JNI contract.
unsafe impl Send for Origin {}
unsafe impl Sync for Origin {}
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

static ORIGIN: OnceLock<Origin> = OnceLock::new();
static HANDLE: OnceLock<Option<Handle>> = OnceLock::new();

/// What a picker answered: the files, or `None` when the person cancelled.
type Answer = Option<Vec<Picked>>;

/// One file as the Java side reports it.
struct Picked {
    uri: String,
    name: String,
    size: Option<u64>,
    mime_type: Option<String>,
}

/// The picker open, by its number, and where its answer goes.
static WAITING: Mutex<Option<(i64, async_channel::Sender<Answer>)>> = Mutex::new(None);
static NEXT_ID: AtomicI64 = AtomicI64::new(1);

/// `FrusPicker`, compiled in with the `file-picker` feature only
/// (`scripts/build-picker-dex.sh`).
static PICKER_DEX: &[u8] = include_bytes!("../assets/frus_picker.dex");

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
            log::warn!("file picker unavailable ({err})");
        }
    }
}

fn handle() -> Option<&'static Handle> {
    HANDLE
        .get_or_init(|| {
            let origin = ORIGIN.get()?;
            let mut env = origin.vm.attach_current_thread_permanently().ok()?;
            match load(&mut env, origin) {
                Ok(handle) => Some(handle),
                Err(err) => {
                    clear_exception(&mut env);
                    log::warn!("file picker unavailable ({err})");
                    None
                }
            }
        })
        .as_ref()
}

fn load(env: &mut JNIEnv, origin: &Origin) -> jni::errors::Result<Handle> {
    // SAFETY: the bytes are static; the buffer only reads them.
    let buffer =
        unsafe { env.new_direct_byte_buffer(PICKER_DEX.as_ptr() as *mut u8, PICKER_DEX.len()) }?;
    let loader = env.new_object(
        "dalvik/system/InMemoryDexClassLoader",
        "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
        &[
            JValue::Object(&buffer),
            JValue::Object(origin.loader.as_obj()),
        ],
    )?;
    let name = env.new_string("dev.frus.picker.FrusPicker")?;
    let class: JClass = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?
        .into();
    env.register_native_methods(
        &class,
        &[jni::NativeMethod {
            name: "nativePicked".into(),
            sig: "(J[Ljava/lang/String;[Ljava/lang/String;[J[Ljava/lang/String;)V".into(),
            fn_ptr: native_picked as *mut _,
        }],
    )?;
    Ok(Handle {
        vm: env.get_java_vm()?,
        class: env.new_global_ref(&class)?,
        activity: origin.activity.clone(),
    })
}

/// Runs `work` with the class and the activity; `Err` carries the Java exception's message.
fn with_bridge<T>(
    work: impl FnOnce(&mut JNIEnv, &JClass, &JObject) -> Result<T, jni::errors::Error>,
) -> Option<Result<T, String>> {
    let handle = handle()?;
    let mut env = handle.vm.attach_current_thread_permanently().ok()?;
    let class: &JClass = handle.class.as_obj().into();
    let result = work(&mut env, class, handle.activity.as_obj());
    Some(result.map_err(|err| {
        let why = exception_message(&mut env).unwrap_or_else(|| err.to_string());
        clear_exception(&mut env);
        why
    }))
}

fn exception_message(env: &mut JNIEnv) -> Option<String> {
    if !env.exception_check().ok()? {
        return None;
    }
    let throwable = env.exception_occurred().ok()?;
    env.exception_clear().ok()?;
    let text: JString = env
        .call_method(&throwable, "toString", "()Ljava/lang/String;", &[])
        .ok()?
        .l()
        .ok()?
        .into();
    env.get_string(&text).ok().map(Into::into)
}

fn strings(env: &mut JNIEnv, array: &JObjectArray) -> jni::errors::Result<Vec<Option<String>>> {
    let mut out = Vec::new();
    for i in 0..env.get_array_length(array)? {
        let item: JString = env.get_object_array_element(array, i)?.into();
        out.push(if item.is_null() {
            None
        } else {
            Some(env.get_string(&item)?.into())
        });
    }
    Ok(out)
}

fn answer(
    env: &mut JNIEnv,
    uris: &JObjectArray,
    names: &JObjectArray,
    sizes: &JLongArray,
    types: &JObjectArray,
) -> jni::errors::Result<Vec<Picked>> {
    let uris = strings(env, uris)?;
    let names = strings(env, names)?;
    let types = strings(env, types)?;
    let mut lengths = vec![0i64; env.get_array_length(sizes)? as usize];
    env.get_long_array_region(sizes, 0, &mut lengths)?;
    Ok(uris
        .into_iter()
        .enumerate()
        .filter_map(|(i, uri)| {
            let uri = uri?;
            Some(Picked {
                name: names
                    .get(i)
                    .cloned()
                    .flatten()
                    .unwrap_or_else(|| uri.rsplit('/').next().unwrap_or_default().to_owned()),
                size: lengths.get(i).and_then(|&n| u64::try_from(n).ok()),
                mime_type: types.get(i).cloned().flatten(),
                uri,
            })
        })
        .collect())
}

extern "system" fn native_picked(
    mut env: JNIEnv,
    _class: JClass,
    id: jlong,
    uris: JObjectArray,
    names: JObjectArray,
    sizes: JLongArray,
    types: JObjectArray,
) {
    let files = if uris.is_null() {
        None
    } else {
        match answer(&mut env, &uris, &names, &sizes, &types) {
            Ok(files) => Some(files),
            Err(err) => {
                clear_exception(&mut env);
                log::warn!("the picker's answer could not be read ({err})");
                None
            }
        }
    };
    let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((waiting_id, sender)) = waiting.as_ref() {
        if *waiting_id == id {
            let _ = sender.try_send(files);
            *waiting = None;
        }
    }
}

/// `FrusPicker`'s kinds.
fn kind(kind: &FileKind) -> i32 {
    match kind {
        FileKind::Images => 1,
        FileKind::Videos => 2,
        FileKind::Media => 3,
        _ => 0,
    }
}

/// Lets the next picker open whatever becomes of this one's request.
struct Release(i64);

impl Drop for Release {
    fn drop(&mut self) {
        let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        if waiting.as_ref().is_some_and(|(id, _)| *id == self.0) {
            *waiting = None;
        }
    }
}

pub(crate) async fn pick(picker: FilePicker) -> Result<Vec<PickedFile>, PickError> {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let (sender, receiver) = async_channel::bounded(1);
    {
        let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        if waiting.is_some() {
            return Err(PickError::Busy);
        }
        *waiting = Some((id, sender));
    }
    let _release = Release(id);
    let shown = with_bridge(|env, class, activity| {
        let extensions = env.new_object_array(
            picker_extensions(&picker).len() as i32,
            "java/lang/String",
            JObject::null(),
        )?;
        for (i, extension) in picker_extensions(&picker).iter().enumerate() {
            let text = env.new_string(extension)?;
            env.set_object_array_element(&extensions, i as i32, text)?;
        }
        env.call_static_method(
            class,
            "pick",
            "(Landroid/app/Activity;JI[Ljava/lang/String;Z)V",
            &[
                JValue::Object(activity),
                JValue::Long(id),
                JValue::Int(kind(picker.kind())),
                JValue::Object(&extensions),
                JValue::Bool(u8::from(picker_multiple(&picker))),
            ],
        )
        .map(drop)
    });
    match shown {
        Some(Ok(())) => {}
        Some(Err(why)) => return Err(PickError::Failed(why)),
        None => return Err(PickError::Unsupported),
    }
    let files = receiver.recv().await.ok().flatten().unwrap_or_default();
    Ok(files
        .into_iter()
        .map(|f| PickedFile::from_uri(f.uri, f.name, f.size, f.mime_type))
        .collect())
}

fn picker_extensions(picker: &FilePicker) -> &[String] {
    picker.extension_list()
}

fn picker_multiple(picker: &FilePicker) -> bool {
    picker.is_multiple()
}

pub(crate) async fn read_uri(uri: String) -> std::io::Result<Vec<u8>> {
    blocking::unblock(move || {
        let read = with_bridge(|env, class, activity| {
            let text = env.new_string(&uri)?;
            let bytes: jni::objects::JByteArray = env
                .call_static_method(
                    class,
                    "read",
                    "(Landroid/app/Activity;Ljava/lang/String;)[B",
                    &[JValue::Object(activity), JValue::Object(&text)],
                )?
                .l()?
                .into();
            env.convert_byte_array(&bytes)
        });
        match read {
            Some(Ok(bytes)) => Ok(bytes),
            Some(Err(why)) => Err(std::io::Error::other(why)),
            None => Err(std::io::ErrorKind::Unsupported.into()),
        }
    })
    .await
}

pub(crate) async fn save_uri(uri: String, to: PathBuf) -> std::io::Result<()> {
    blocking::unblock(move || {
        let saved = with_bridge(|env, class, activity| {
            let text = env.new_string(&uri)?;
            let path = env.new_string(to.to_string_lossy())?;
            env.call_static_method(
                class,
                "save",
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)V",
                &[
                    JValue::Object(activity),
                    JValue::Object(&text),
                    JValue::Object(&path),
                ],
            )
            .map(drop)
        });
        match saved {
            Some(Ok(())) => Ok(()),
            Some(Err(why)) => Err(std::io::Error::other(why)),
            None => Err(std::io::ErrorKind::Unsupported.into()),
        }
    })
    .await
}

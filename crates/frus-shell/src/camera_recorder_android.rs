// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Recording a video on **Android** (milestone 1035): `MediaCodec` and `MediaMuxer`, through
//! `FrusCameraRecorder`, in the video's dex.
//!
//! The Java side owns the encoders, the microphone and the clock; this side fills the pictures
//! the encoder lends, whose planes it may lay out in any way it likes.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use jni::objects::{GlobalRef, JByteBuffer, JClass, JObject, JObjectArray, JValue};
use jni::{JNIEnv, JavaVM};

use super::{swap_pairs, CameraError, Clock, Format, Spec, MP4};

struct Bridge {
    vm: &'static JavaVM,
    class: GlobalRef,
}

static BRIDGE: OnceLock<Option<Bridge>> = OnceLock::new();

pub(super) fn format() -> Result<Format, CameraError> {
    Ok(MP4)
}

/// Runs `work` attached, in a frame of its own (the camera's thread stays attached, and its
/// local references would pile up); a pending exception becomes the error.
fn with_env<T>(
    work: impl FnOnce(&mut JNIEnv, &Bridge) -> jni::errors::Result<T>,
) -> Result<T, CameraError> {
    let bridge = BRIDGE
        .get_or_init(|| {
            crate::video::dex_class("dev.frus.video.FrusCameraRecorder")
                .map(|(vm, class)| Bridge { vm, class })
        })
        .as_ref()
        .ok_or(CameraError::Unsupported(
            "the Android video bridge could not be loaded",
        ))?;
    let mut env = bridge
        .vm
        .attach_current_thread_permanently()
        .map_err(|e| CameraError::Platform(e.to_string()))?;
    env.with_local_frame(24, |env| -> jni::errors::Result<_> {
        Ok(work(env, bridge)
            .map_err(|err| thrown(env).unwrap_or_else(|| CameraError::Platform(err.to_string()))))
    })
    .unwrap_or_else(|err| Err(CameraError::Platform(err.to_string())))
}

/// The exception pending, cleared and put in words.
fn thrown(env: &mut JNIEnv) -> Option<CameraError> {
    if !env.exception_check().unwrap_or(false) {
        return None;
    }
    let exception = env.exception_occurred().ok();
    let _ = env.exception_clear();
    let text = exception
        .and_then(|e| {
            env.call_method(&e, "toString", "()Ljava/lang/String;", &[])
                .ok()?
                .l()
                .ok()
        })
        .and_then(|s| env.get_string(&s.into()).ok().map(String::from))
        .unwrap_or_else(|| "the video encoder failed".into());
    let _ = env.exception_clear();
    Some(if text.contains("FrusCameraRecorder$NoMicrophone") {
        CameraError::NoMicrophone
    } else {
        CameraError::Platform(text)
    })
}

/// A plane of the encoder's picture.
struct PlaneMut {
    data: *mut u8,
    len: usize,
    row_stride: usize,
    pixel_stride: usize,
}

impl PlaneMut {
    /// This plane and `other`, whose samples lie between its own, as one of bytes.
    fn reaching(&self, other: &PlaneMut) -> PlaneMut {
        PlaneMut {
            data: self.data,
            len: self.len.max(other.len + 1),
            row_stride: self.row_stride,
            pixel_stride: 1,
        }
    }

    /// Copies `height` rows of `width` bytes.
    ///
    /// # Safety
    /// `data` is valid for writes of `len` bytes.
    unsafe fn rows<'a>(&self, height: usize, width: usize, from: impl Fn(usize) -> &'a [u8]) {
        for y in 0..height {
            let at = y * self.row_stride;
            let Some(room) = self.len.checked_sub(at) else {
                return;
            };
            let row = &from(y)[..width.min(room)];
            std::ptr::copy_nonoverlapping(row.as_ptr(), self.data.add(at), row.len());
        }
    }

    /// Fills a plane of `width`×`height` from the samples `from` gives for each row.
    ///
    /// # Safety
    /// `data` is valid for writes of `len` bytes.
    unsafe fn fill<'a, I: Iterator<Item = &'a u8>>(
        &self,
        height: usize,
        from: impl Fn(usize) -> I,
    ) {
        for y in 0..height {
            let mut at = y * self.row_stride;
            for sample in from(y) {
                if at >= self.len {
                    return;
                }
                self.data.add(at).write(*sample);
                at += self.pixel_stride;
            }
        }
    }
}

/// The three planes of `image`, an `android.media.Image` lent for writing.
fn planes(env: &mut JNIEnv, image: &JObject) -> jni::errors::Result<Vec<PlaneMut>> {
    let array: JObjectArray = env
        .call_method(image, "getPlanes", "()[Landroid/media/Image$Plane;", &[])?
        .l()?
        .into();
    (0..3)
        .map(|i| {
            let plane = env.get_object_array_element(&array, i)?;
            let buffer: JByteBuffer = env
                .call_method(&plane, "getBuffer", "()Ljava/nio/ByteBuffer;", &[])?
                .l()?
                .into();
            Ok(PlaneMut {
                data: env.get_direct_buffer_address(&buffer)?,
                len: env.get_direct_buffer_capacity(&buffer)?,
                row_stride: env.call_method(&plane, "getRowStride", "()I", &[])?.i()? as usize,
                pixel_stride: env.call_method(&plane, "getPixelStride", "()I", &[])?.i()? as usize,
            })
        })
        .collect()
}

pub(super) struct Encoder {
    object: GlobalRef,
    size: (usize, usize),
    stride: usize,
    /// The colours in the other order, for an encoder that asks for them so.
    swapped: Vec<u8>,
    /// Pictures left out because the encoder was behind.
    late: u32,
    stopped: bool,
}

impl Encoder {
    pub(super) fn start(spec: &Spec, _clock: Arc<Mutex<Clock>>) -> Result<Self, CameraError> {
        let object = with_env(|env, bridge| {
            let class: &JClass = bridge.class.as_obj().into();
            let path = env.new_string(spec.path.to_string_lossy())?;
            let object = env
                .call_static_method(
                    class,
                    "start",
                    "(Ljava/lang/String;IIIII)Ldev/frus/video/FrusCameraRecorder;",
                    &[
                        JValue::Object(&path),
                        JValue::Int(spec.width as i32),
                        JValue::Int(spec.height as i32),
                        JValue::Int(spec.degrees as i32),
                        JValue::Int(spec.bit_rate as i32),
                        JValue::Int(spec.audio.unwrap_or(0) as i32),
                    ],
                )?
                .l()?;
            env.new_global_ref(object)
        })?;
        Ok(Self {
            object,
            size: (spec.width as usize, spec.height as usize),
            stride: spec.stride(),
            swapped: Vec::new(),
            late: 0,
            stopped: false,
        })
    }

    pub(super) fn frame(&mut self, picture: &[u8], _at: Duration) -> Result<(), CameraError> {
        let ((w, h), stride) = (self.size, self.stride);
        let taken = with_env(|env, _| {
            let image = env
                .call_method(&self.object, "input", "()Landroid/media/Image;", &[])?
                .l()?;
            if image.is_null() {
                return Ok(false);
            }
            let planes = planes(env, &image)?;
            let (luma, chroma) = picture.split_at(stride * h);
            let [y, u, v] = &planes[..] else {
                return Err(jni::errors::Error::NullPtr("the encoder's planes"));
            };
            // SAFETY: the encoder's own memory, lent until `queue`; `rows` and `fill` stay
            // inside it.
            unsafe {
                if y.pixel_stride == 1 {
                    y.rows(h, w, |at| &luma[at * stride..][..w]);
                } else {
                    y.fill(h, |at| luma[at * stride..][..w].iter());
                }
                // Whole rows where the encoder interleaves the two colours, as most do: its
                // memory is slow to write a byte at a time.
                let after = v.data as isize - u.data as isize;
                if u.pixel_stride == 2 && after == 1 {
                    let both = u.reaching(v);
                    both.rows(h / 2, w, |at| &chroma[at * stride..][..w]);
                } else if u.pixel_stride == 2 && after == -1 {
                    let mut swapped = std::mem::take(&mut self.swapped);
                    swapped.clear();
                    swapped.extend_from_slice(chroma);
                    swap_pairs(&mut swapped);
                    v.reaching(u)
                        .rows(h / 2, w, |at| &swapped[at * stride..][..w]);
                    self.swapped = swapped;
                } else {
                    for (i, plane) in [u, v].into_iter().enumerate() {
                        plane.fill(h / 2, |at| {
                            chroma[at * stride..][..w].iter().skip(i).step_by(2)
                        });
                    }
                }
            }
            env.call_method(&self.object, "queue", "()V", &[])?;
            Ok(true)
        })?;
        if !taken {
            self.late += 1;
        }
        Ok(())
    }

    fn call(&self, method: &str) {
        let called = with_env(|env, _| {
            env.call_method(&self.object, method, "()V", &[])?;
            Ok(())
        });
        if let Err(err) = called {
            log::warn!("camera: the recording's {method}: {err}");
        }
    }

    pub(super) fn pause(&mut self) {
        self.call("pause");
    }

    pub(super) fn resume(&mut self) {
        self.call("resume");
    }

    pub(super) fn finish(mut self) -> Result<(), CameraError> {
        if self.late > 0 {
            log::info!("camera: {} pictures left out, too many at once", self.late);
        }
        self.stopped = true;
        let kept = with_env(|env, _| env.call_method(&self.object, "stop", "()Z", &[])?.z())?;
        kept.then_some(()).ok_or(CameraError::NothingRecorded)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        if !self.stopped {
            let _ = with_env(|env, _| env.call_method(&self.object, "stop", "()Z", &[])?.z());
        }
    }
}

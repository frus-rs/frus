// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Recording a video on **the web** (milestone 1035): the browser's `MediaRecorder`, given the
//! camera's stream and the microphone's.
//!
//! The browser picks among its formats, MPEG-4 first since every device plays it: Safari and
//! recent Chromium browsers write it, Firefox writes WebM. The recording stays in the page's
//! memory, in pieces of a second, until it is stopped.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_time::Instant;

use super::super::platform::PageOnly;
use super::{bit_rate_for, CameraError, Clock, Inner, VideoRecordConfig, VideoRecording};
use crate::js_calls::{call, construct, get};
use crate::{DataSource, PermissionStatus};

fn text(value: &JsValue, key: &str) -> String {
    get(value, key)
        .and_then(|v| v.as_string())
        .unwrap_or_default()
}

fn failed(error: JsValue) -> CameraError {
    let why = text(&error, "message");
    CameraError::Platform(if why.is_empty() {
        format!("{error:?}")
    } else {
        why
    })
}

/// Why the browser gave no microphone.
fn no_sound(error: JsValue) -> CameraError {
    match text(&error, "name").as_str() {
        "NotAllowedError" | "SecurityError" => {
            CameraError::MicrophoneDenied(PermissionStatus::Denied)
        }
        "NotFoundError" | "NotReadableError" | "OverconstrainedError" => CameraError::NoMicrophone,
        _ => failed(error),
    }
}

/// The formats asked for, in order: with sound, then without.
const FORMATS: [(&str, &str); 5] = [
    (
        "video/mp4;codecs=avc1.42E01F,mp4a.40.2",
        "video/mp4;codecs=avc1.42E01F",
    ),
    ("video/mp4", "video/mp4"),
    ("video/webm;codecs=vp9,opus", "video/webm;codecs=vp9"),
    ("video/webm;codecs=vp8,opus", "video/webm;codecs=vp8"),
    ("video/webm", "video/webm"),
];

fn mime_type(audio: bool) -> Option<&'static str> {
    let class = get(&js_sys::global(), "MediaRecorder")?;
    FORMATS
        .into_iter()
        .map(|(with, without)| if audio { with } else { without })
        .find(|kind| {
            call(&class, "isTypeSupported", &[JsValue::from_str(kind)])
                .ok()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
}

type Callback = Closure<dyn FnMut(JsValue)>;

/// A recording going on.
pub(in crate::camera) struct Active(PageOnly<Recorder>);

struct Recorder {
    recorder: JsValue,
    /// The microphone's stream, let go at the end; the camera's is the session's.
    microphone: Option<JsValue>,
    pieces: Rc<RefCell<Vec<JsValue>>>,
    /// Settled by the browser's `stop` event, which comes after the last piece.
    stopped: Promise,
    clock: Rc<Cell<Clock>>,
    _on_piece: Callback,
    _on_unplugged: Callback,
}

pub(super) async fn start(
    inner: &Inner,
    config: &VideoRecordConfig,
) -> Result<Active, CameraError> {
    if get(&js_sys::global(), "MediaRecorder").is_none() {
        return Err(CameraError::Unsupported("this browser records nothing"));
    }
    let microphone = if config.audio {
        let devices = get(&js_sys::global(), "navigator")
            .and_then(|navigator| get(&navigator, "mediaDevices"))
            .ok_or(CameraError::NoMicrophone)?;
        let constraints = Object::new();
        let _ = Reflect::set(&constraints, &"audio".into(), &JsValue::TRUE);
        let asked = call(&devices, "getUserMedia", &[constraints.into()]).map_err(no_sound)?;
        Some(
            JsFuture::from(Promise::from(asked))
                .await
                .map_err(no_sound)?,
        )
    } else {
        None
    };
    // Whatever refuses from here on lets the microphone go.
    let started = begin(inner, config, microphone.clone());
    if started.is_err() {
        if let Some(microphone) = &microphone {
            let_go(microphone);
        }
    }
    started
}

fn begin(
    inner: &Inner,
    config: &VideoRecordConfig,
    microphone: Option<JsValue>,
) -> Result<Active, CameraError> {
    let (camera, (width, height)) = inner.with_session(|s| {
        Ok((
            JsValue::from(s.stream().get_video_tracks()),
            s.preview_size(),
        ))
    })?;
    let tracks: Array = camera.unchecked_into();
    let filming = tracks.get(0);
    if text(&filming, "readyState") != "live" {
        return Err(CameraError::Platform(
            "the camera stopped giving pictures: open it again".into(),
        ));
    }
    if let Some(microphone) = &microphone {
        let sound = call(microphone, "getAudioTracks", &[]).map_err(failed)?;
        for track in Array::from(&sound).iter() {
            tracks.push(&track);
        }
    }
    let stream = construct("MediaStream", &[tracks.into()]).map_err(failed)?;

    let options = Object::new();
    let set = |key: &str, value: JsValue| {
        let _ = Reflect::set(&options, &key.into(), &value);
    };
    if let Some(kind) = mime_type(config.audio) {
        set("mimeType", kind.into());
    }
    let bit_rate = config
        .bit_rate
        .unwrap_or_else(|| bit_rate_for(width, height));
    set("videoBitsPerSecond", bit_rate.into());
    set("audioBitsPerSecond", config.audio_bit_rate.into());
    let recorder = construct("MediaRecorder", &[stream, options.into()]).map_err(failed)?;

    let pieces = Rc::new(RefCell::new(Vec::new()));
    let kept = pieces.clone();
    let on_piece = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
        if let Some(data) = get(&event, "data") {
            if get(&data, "size").and_then(|s| s.as_f64()).unwrap_or(0.0) > 0.0 {
                kept.borrow_mut().push(data);
            }
        }
    });
    let listen = |event: &str, listener: JsValue| {
        call(&recorder, "addEventListener", &[event.into(), listener])
    };
    listen("dataavailable", on_piece.as_ref().clone()).map_err(failed)?;
    let stopped = Promise::new(&mut |resolve: Function, _: Function| {
        let _ = listen("stop", resolve.into());
    });
    // Unplugged: the browser would go on with the sound alone.
    let clock = Rc::new(Cell::new(Clock::start(Instant::now())));
    let (ending, timed) = (recorder.clone(), clock.clone());
    let on_unplugged = Closure::<dyn FnMut(JsValue)>::new(move |_| {
        log::warn!("camera: the recording ends, the camera stopped");
        let mut clock = timed.get();
        clock.pause(Instant::now());
        timed.set(clock);
        close(&ending);
    });
    let _ = call(
        &filming,
        "addEventListener",
        &["ended".into(), on_unplugged.as_ref().clone()],
    );
    // A piece a second: one long recording is not kept whole inside the encoder.
    call(&recorder, "start", &[1000.into()]).map_err(failed)?;
    log::info!(
        "camera: recording {width}×{height}, {}",
        text(&recorder, "mimeType")
    );
    Ok(Active(PageOnly(Recorder {
        recorder,
        microphone,
        pieces,
        stopped,
        clock,
        _on_piece: on_piece,
        _on_unplugged: on_unplugged,
    })))
}

/// Stops a recorder that has not stopped by itself.
fn close(recorder: &JsValue) {
    if text(recorder, "state") != "inactive" {
        let _ = call(recorder, "stop", &[]);
    }
}

/// Stops a stream's tracks: the browser's indicator goes off.
fn let_go(stream: &JsValue) {
    if let Ok(tracks) = call(stream, "getTracks", &[]) {
        for track in Array::from(&tracks).iter() {
            let _ = call(&track, "stop", &[]);
        }
    }
}

impl Active {
    fn change(&self, method: &str, edit: impl FnOnce(&mut Clock)) -> Result<(), CameraError> {
        let recorder = &self.0 .0;
        call(&recorder.recorder, method, &[]).map_err(failed)?;
        let mut clock = recorder.clock.get();
        edit(&mut clock);
        recorder.clock.set(clock);
        Ok(())
    }

    pub(super) fn pause(&self) -> Result<(), CameraError> {
        self.change("pause", |clock| clock.pause(Instant::now()))
    }

    pub(super) fn resume(&self) -> Result<(), CameraError> {
        self.change("resume", |clock| clock.resume(Instant::now()))
    }

    pub(super) fn is_paused(&self) -> bool {
        self.0 .0.clock.get().is_paused()
    }

    pub(super) fn elapsed(&self) -> Duration {
        self.0 .0.clock.get().elapsed(Instant::now())
    }

    /// Asks the browser to close the recording.
    pub(super) fn stop(&self) -> Duration {
        let recorder = &self.0 .0;
        let duration = self.elapsed();
        close(&recorder.recorder);
        if let Some(microphone) = &recorder.microphone {
            let_go(microphone);
        }
        duration
    }

    /// The recording, once the browser has given the last of it.
    pub(super) async fn gather(self, duration: Duration) -> Result<VideoRecording, CameraError> {
        let recorder = self.0 .0;
        // The last piece comes just before.
        let _ = JsFuture::from(recorder.stopped.clone()).await;
        let pieces: Array = recorder.pieces.borrow().iter().collect();
        if pieces.length() == 0 {
            return Err(CameraError::NothingRecorded);
        }
        let kind = text(&recorder.recorder, "mimeType");
        let kind = match kind.split(';').next() {
            Some(kind) if !kind.is_empty() => kind.to_string(),
            _ => "video/webm".into(),
        };
        let options = Object::new();
        let _ = Reflect::set(&options, &"type".into(), &JsValue::from_str(&kind));
        let blob = construct("Blob", &[pieces.into(), options.into()]).map_err(failed)?;
        let url = get(&js_sys::global(), "URL")
            .and_then(|class| call(&class, "createObjectURL", std::slice::from_ref(&blob)).ok())
            .and_then(|url| url.as_string())
            .ok_or_else(|| CameraError::Platform("no address for the recording".into()))?;
        Ok(VideoRecording {
            source: DataSource::Network(url),
            duration,
            mime_type: kind,
            blob: PageOnly(blob),
        })
    }
}

pub(super) async fn bytes(blob: &JsValue) -> Result<Vec<u8>, CameraError> {
    let reading = call(blob, "arrayBuffer", &[]).map_err(failed)?;
    let buffer = JsFuture::from(Promise::from(reading))
        .await
        .map_err(failed)?;
    Ok(Uint8Array::new(&buffer).to_vec())
}

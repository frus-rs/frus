// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The Web**: no browser has a tool that turns one video file into another. All of them play
//! and record: the video is played unseen into a canvas of the new size, its sound into a
//! stream nobody hears, and `MediaRecorder` writes the two. It lasts as long as the video.

use std::time::Duration;

use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlMediaElement, HtmlVideoElement};

use super::super::platform::blob_url;
use super::{DataSource, ReducedVideo, VideoReduction, VideoReductionError};
use crate::js_calls::{call, construct, get, recorded_format};

type Outcome<T> = Result<T, VideoReductionError>;

/// The new video, in the page's memory.
#[derive(Clone, Debug)]
pub(super) struct Kept(pub(super) web_sys::Blob);

// SAFETY: frus's web build has one thread: it is never touched from another. It only needs to be
// `Send` to sit beside the native platforms' path.
unsafe impl Send for Kept {}
unsafe impl Sync for Kept {}

/// How long the video may take to open, in milliseconds.
const LONGEST: i32 = 30_000;

pub(super) async fn reduce(
    how: &VideoReduction,
    video: &DataSource,
    progress: impl FnMut(f32),
) -> Outcome<ReducedVideo> {
    match video {
        DataSource::Asset(bytes) => reduce_bytes(how, bytes, progress).await,
        DataSource::Network(url) => play(how, url, None, progress).await,
        DataSource::File(_) => Err(VideoReductionError::Unsupported(
            "a page cannot read the device's files; give the bytes of the one picked",
        )),
    }
}

pub(super) async fn reduce_bytes(
    how: &VideoReduction,
    video: &[u8],
    progress: impl FnMut(f32),
) -> Outcome<ReducedVideo> {
    struct Address(String);
    impl Drop for Address {
        fn drop(&mut self) {
            let _ = web_sys::Url::revoke_object_url(&self.0);
        }
    }
    let url = blob_url(video).map_err(|_| source("it could not be handed to the browser"))?;
    let url = Address(url);
    play(how, &url.0, Some(video.len()), progress).await
}

pub(super) async fn bytes(blob: &web_sys::Blob) -> Outcome<Vec<u8>> {
    let reading = call(blob, "arrayBuffer", &[]).map_err(failed)?;
    let buffer = JsFuture::from(Promise::from(reading)).await;
    Ok(Uint8Array::new(&buffer.map_err(failed)?).to_vec())
}

fn source(why: &str) -> VideoReductionError {
    VideoReductionError::Source(why.to_owned())
}

fn failed(error: JsValue) -> VideoReductionError {
    let why = get(&error, "message").and_then(|why| why.as_string());
    VideoReductionError::Failed(why.unwrap_or_else(|| format!("{error:?}")))
}

/// What works together, let go once it is done or once nobody waits any more.
struct Studio {
    video: HtmlVideoElement,
    sound: Option<JsValue>,
    recorder: Option<JsValue>,
}

impl Drop for Studio {
    fn drop(&mut self) {
        if let Some(recorder) = &self.recorder {
            close(recorder);
        }
        let _ = self.video.pause();
        let _ = self.video.remove_attribute("src");
        self.video.load();
        self.video.remove();
        if let Some(sound) = &self.sound {
            let _ = call(sound, "close", &[]);
        }
    }
}

/// Stops a recorder that has not stopped by itself.
fn close(recorder: &JsValue) {
    let state = get(recorder, "state").and_then(|state| state.as_string());
    if state.as_deref() != Some("inactive") {
        let _ = call(recorder, "stop", &[]);
    }
}

async fn play(
    how: &VideoReduction,
    url: &str,
    length: Option<usize>,
    mut progress: impl FnMut(f32),
) -> Outcome<ReducedVideo> {
    if get(&js_sys::global(), "MediaRecorder").is_none() {
        return Err(VideoReductionError::Unsupported(
            "this browser records nothing",
        ));
    }
    let document = web_sys::window().and_then(|window| window.document());
    let document = document.ok_or_else(|| source("no page"))?;
    let element = document.create_element("video").map_err(failed)?;
    let video: HtmlVideoElement = element.dyn_into().map_err(|e| failed(e.into()))?;
    let mut studio = Studio {
        video: video.clone(),
        sound: None,
        recorder: None,
    };
    if !url.starts_with("blob:") {
        video.set_cross_origin(Some("anonymous"));
    }
    video.set_preload("auto");
    let _ = video.set_attribute("playsinline", "");
    // In the page, as the player's: some browsers do not decode a detached one.
    let _ = video.set_attribute(
        "style",
        "position:fixed;left:0;top:0;width:1px;height:1px;opacity:0;pointer-events:none",
    );
    if let Some(body) = document.body() {
        let _ = body.append_child(&video);
    }
    video.set_src(url);
    if video.ready_state() < HtmlMediaElement::HAVE_CURRENT_DATA {
        wait(&[(&video, "loadeddata"), (&video, "error")], LONGEST).await;
    }
    refused(&video)?;
    if video.ready_state() < HtmlMediaElement::HAVE_METADATA {
        return Err(source("the video does not answer"));
    }
    let (width, height) = (video.video_width(), video.video_height());
    if width == 0 || height == 0 {
        return Err(source("there is no picture in it"));
    }
    let size = how.size(width, height);
    let whole = Some(video.duration()).filter(|whole| whole.is_finite() && *whole > 0.0);

    // The pictures: what is drawn in the canvas.
    let canvas = document.create_element("canvas").map_err(failed)?;
    let canvas: web_sys::HtmlCanvasElement = canvas.dyn_into().map_err(|e| failed(e.into()))?;
    canvas.set_width(size.0);
    canvas.set_height(size.1);
    let context = canvas.get_context("2d").map_err(failed)?;
    let context =
        context.and_then(|context| context.dyn_into::<web_sys::CanvasRenderingContext2d>().ok());
    let context = context.ok_or_else(|| source("no canvas"))?;
    let draw = || {
        let (width, height) = (f64::from(size.0), f64::from(size.1));
        context.draw_image_with_html_video_element_and_dw_and_dh(&video, 0.0, 0.0, width, height)
    };
    draw().map_err(failed)?;
    let stream = call(&canvas, "captureStream", &[]).map_err(failed)?;

    // The sound: taken out of the element, so that nobody hears it.
    let sound = how.sound && has_sound(&video);
    if sound {
        let context = construct("AudioContext", &[]).map_err(failed)?;
        studio.sound = Some(context.clone());
        let from = call(
            &context,
            "createMediaElementSource",
            &[video.clone().into()],
        );
        let to = call(&context, "createMediaStreamDestination", &[]).map_err(failed)?;
        call(&from.map_err(failed)?, "connect", std::slice::from_ref(&to)).map_err(failed)?;
        let heard = get(&to, "stream").ok_or_else(|| source("no sound"))?;
        let tracks = call(&heard, "getAudioTracks", &[]).map_err(failed)?;
        for track in Array::from(&tracks).iter() {
            call(&stream, "addTrack", &[track]).map_err(failed)?;
        }
        // It stays asleep until the person has pressed something: not waited for.
        let _ = call(&context, "resume", &[]);
    } else {
        video.set_muted(true);
    }

    let options = Object::new();
    let set = |key: &str, value: JsValue| {
        let _ = Reflect::set(&options, &key.into(), &value);
    };
    if let Some(kind) = recorded_format(sound) {
        set("mimeType", kind.into());
    }
    let had = length
        .zip(whole)
        .map(|(bytes, seconds)| (bytes as f64 * 8.0 / seconds) as u32);
    set("videoBitsPerSecond", how.rate(size, had).into());
    set("audioBitsPerSecond", how.audio_bit_rate.into());
    let recorder = construct("MediaRecorder", &[stream, options.into()]).map_err(failed)?;
    let pieces = Pieces::of(&recorder)?;
    // Listened to from now: it comes after the last piece.
    let stopped = heard(&[(&recorder, "stop")], None);

    let playing = video.play().map_err(failed)?;
    if JsFuture::from(playing).await.is_err() {
        refused(&video)?;
        return Err(VideoReductionError::Failed(
            "the browser does not let the video play before the person has pressed something"
                .into(),
        ));
    }
    // A piece a second: a long video is not kept whole inside the encoder.
    call(&recorder, "start", &[1000.into()]).map_err(failed)?;
    studio.recorder = Some(recorder.clone());
    let (mut away, mut resting) = (false, false);
    // Where the video was, and since when.
    let (mut before, mut since) = (-1.0, js_sys::Date::now());
    while !video.ended() {
        // A page nobody sees draws nothing: both wait for it to come back.
        if document.hidden() != away {
            away = !away;
            if away {
                let _ = video.pause();
            } else {
                let playing = video.play().map_err(failed)?;
                let _ = JsFuture::from(playing).await;
            }
        }
        // A video that waits for its bytes or its decoder is waited for too: recorded all the
        // same, the new one would stand still there, and last longer.
        let at = video.current_time();
        let now = js_sys::Date::now();
        if at != before {
            (before, since) = (at, now);
        }
        // Some browsers tell the time by steps of a tenth of a second.
        let still = now - since > 200.0 || video.ready_state() < HtmlMediaElement::HAVE_FUTURE_DATA;
        if (away || still) != resting && !video.ended() {
            resting = !resting;
            let _ = call(&recorder, if resting { "pause" } else { "resume" }, &[]);
        }
        next_picture(&video).await;
        refused(&video)?;
        if !away {
            draw().map_err(failed)?;
        }
        if let Some(whole) = whole {
            progress((video.current_time() / whole).clamp(0.0, 1.0) as f32);
        }
    }
    let seconds = video.current_time();
    close(&recorder);
    let _ = JsFuture::from(stopped).await;
    let kind = get(&recorder, "mimeType").and_then(|kind| kind.as_string());
    let kind = kind.unwrap_or_default();
    let kind = match kind.split(';').next() {
        Some(kind) if !kind.is_empty() => kind.to_owned(),
        _ => "video/webm".to_owned(),
    };
    let blob = pieces.together(&kind)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(failed)?;
    Ok(ReducedVideo {
        source: DataSource::Network(url),
        duration: Duration::try_from_secs_f64(seconds).unwrap_or_default(),
        size,
        length: blob.size() as u64,
        mime_type: kind,
        blob: Kept(blob),
    })
}

/// What the recorder gives, piece after piece.
struct Pieces {
    pieces: Array,
    _listener: wasm_bindgen::closure::Closure<dyn FnMut(JsValue)>,
}

impl Pieces {
    fn of(recorder: &JsValue) -> Outcome<Self> {
        let pieces = Array::new();
        let kept = pieces.clone();
        let listener = wasm_bindgen::closure::Closure::<dyn FnMut(JsValue)>::new(move |event| {
            let piece = get(&event, "data");
            let some = |piece: &JsValue| {
                get(piece, "size")
                    .and_then(|size| size.as_f64())
                    .is_some_and(|size| size > 0.0)
            };
            if let Some(piece) = piece.filter(some) {
                kept.push(&piece);
            }
        });
        let arguments = ["dataavailable".into(), listener.as_ref().clone()];
        call(recorder, "addEventListener", &arguments).map_err(failed)?;
        Ok(Self {
            pieces,
            _listener: listener,
        })
    }

    fn together(&self, kind: &str) -> Outcome<web_sys::Blob> {
        if self.pieces.length() == 0 {
            return Err(VideoReductionError::Failed(
                "the browser recorded nothing".into(),
            ));
        }
        let options = Object::new();
        let _ = Reflect::set(&options, &"type".into(), &kind.into());
        let blob = construct("Blob", &[self.pieces.clone().into(), options.into()]);
        Ok(blob.map_err(failed)?.unchecked_into())
    }
}

/// Whether it has a sound: a track of silence is written only where the browser does not say.
fn has_sound(video: &HtmlVideoElement) -> bool {
    if let Some(known) = get(video, "mozHasAudio").and_then(|has| has.as_bool()) {
        return known;
    }
    let count = |tracks: JsValue| get(&tracks, "length").and_then(|length| length.as_f64());
    if let Some(tracks) = get(video, "audioTracks").and_then(count) {
        return tracks > 0.0;
    }
    call(video, "captureStream", &[])
        .and_then(|stream| call(&stream, "getAudioTracks", &[]))
        .ok()
        .and_then(count)
        .is_none_or(|tracks| tracks > 0.0)
}

fn refused(video: &HtmlVideoElement) -> Outcome<()> {
    match video.error() {
        Some(why) if why.message().is_empty() => Err(source(&format!("error {}", why.code()))),
        Some(why) => Err(source(&why.message())),
        None => Ok(()),
    }
}

/// Settled by the first of these events, or after so many milliseconds.
fn heard(events: &[(&JsValue, &str)], longest: Option<i32>) -> Promise {
    Promise::new(&mut |done: Function, _| {
        let options = Object::new();
        let _ = Reflect::set(&options, &"once".into(), &JsValue::TRUE);
        for (target, event) in events {
            let arguments = [(*event).into(), done.clone().into(), options.clone().into()];
            let _ = call(target, "addEventListener", &arguments);
        }
        if let (Some(window), Some(longest)) = (web_sys::window(), longest) {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, longest);
        }
    })
}

async fn wait(events: &[(&HtmlVideoElement, &str)], longest: i32) {
    let events: Vec<(&JsValue, &str)> = events
        .iter()
        .map(|(target, event)| ((*target).as_ref(), *event))
        .collect();
    let _ = JsFuture::from(heard(&events, Some(longest))).await;
}

/// Waits for the video to show another picture: a quarter of a second at most, so that its end
/// and a page put away are seen.
async fn next_picture(video: &HtmlVideoElement) {
    let shown = Promise::new(&mut |done: Function, _| {
        if get(video, "requestVideoFrameCallback").is_some() {
            let _ = call(video, "requestVideoFrameCallback", &[done.clone().into()]);
        } else if let Some(window) = web_sys::window() {
            let _ = window.request_animation_frame(&done);
        }
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, 250);
        }
    });
    let _ = JsFuture::from(shown).await;
}

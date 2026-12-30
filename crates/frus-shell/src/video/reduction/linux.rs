// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Linux**: a GStreamer pipeline that reads, scales and writes as fast as it can.
//!
//! The video is opened twice: once as a player opens it, to know its size, its length and
//! whether it has a sound; then to be written, since a pipeline that waits for a sound that
//! never comes does not end.

use std::ffi::{c_int, c_void};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use super::watch::Watch;
use super::{Made, Place, VideoReduction, VideoReductionError};
use crate::gstreamer::{self as gst, Api, AppSinkCallbacks, Object, Ptr};
use crate::gstreamer_encoders::{self as encoders, at_rate, quoted, Kind};

/// How long a video may take to open.
const LONGEST: Duration = Duration::from_secs(30);

fn tools() -> Result<(&'static Api, Kind), VideoReductionError> {
    let api = gst::api().ok_or(VideoReductionError::Unsupported(gst::MISSING))?;
    let kind = encoders::choose(api).ok_or(VideoReductionError::Unsupported(encoders::MISSING))?;
    Ok((api, kind))
}

pub(super) fn format() -> Result<(&'static str, &'static str), VideoReductionError> {
    Ok(if tools()?.1.mp4 {
        ("mp4", "video/mp4")
    } else {
        ("webm", "video/webm")
    })
}

pub(super) fn reduce(
    from: &Place,
    to: &Path,
    how: &VideoReduction,
    watch: &Watch,
) -> Result<Made, VideoReductionError> {
    let (api, kind) = tools()?;
    let url = match from {
        Place::File(path) => super::super::platform::file_url(path),
        Place::Address(url) => url.clone(),
    };
    let has = Has::of(api, &url)?;
    let length = match from {
        Place::File(path) => std::fs::metadata(path).ok().map(|file| file.len()),
        Place::Address(_) => None,
    };
    let seconds = has.duration.as_secs_f64();
    let rate = length
        .filter(|_| seconds > 0.0)
        .map(|bytes| (bytes as f64 * 8.0 / seconds).min(f64::from(u32::MAX)) as u32);
    let size = how.size(has.size.0, has.size.1);
    let words = description(&url, to, size, how, &kind, has.sound, rate);
    let failed = |why: gst::Refusal| VideoReductionError::Failed(why.text);
    let pipeline = Stopped(api.parse(&words).map_err(failed)?);
    pipeline.0.drop_tags(c"pictures");
    pipeline.0.drop_tags(c"sound");
    let bus = pipeline.0.bus();
    // What refuses says why on the bus.
    let started = pipeline.0.set_state(gst::STATE_PLAYING);
    let mut last = Duration::ZERO;
    loop {
        let ends = gst::MESSAGE_EOS | gst::MESSAGE_ERROR;
        match bus.next_message(ends, Duration::from_millis(100)) {
            Some(end) if end.kind() == gst::MESSAGE_EOS => break,
            Some(error) => return Err(failed(error.refusal())),
            None if !started => {
                let why = "GStreamer would not start".to_owned();
                return Err(VideoReductionError::Failed(why));
            }
            None => {}
        }
        if watch.given_up() {
            return Err(VideoReductionError::Failed("given up".into()));
        }
        if let Some(at) = pipeline.0.position() {
            last = last.max(at);
        }
        if seconds > 0.0 {
            watch.tell((last.as_secs_f64() / seconds) as f32);
        }
    }
    // A recording of a browser's own does not say how long it is.
    let duration = if has.duration.is_zero() {
        pipeline.0.position().unwrap_or(last)
    } else {
        has.duration
    };
    Ok(Made { duration, size })
}

/// A pipeline, stopped when it goes.
struct Stopped(Object);

impl Drop for Stopped {
    fn drop(&mut self) {
        self.0.set_state(gst::STATE_NULL);
    }
}

/// The pipeline, in `gst-launch`'s words.
fn description(
    url: &str,
    to: &Path,
    size: (u32, u32),
    how: &VideoReduction,
    kind: &Kind,
    sound: bool,
    rate: Option<u32>,
) -> String {
    // Nothing is waited for: an encoder may look ahead.
    let video = kind.video.replace("tune=zerolatency ", "");
    // What is encoded is small: neither of the two waits for room while the other is late.
    let queue = "queue max-size-buffers=0 max-size-bytes=0 max-size-time=0";
    let mut words = format!(
        "uridecodebin name=from uri={url} caps=\"video/x-raw;audio/x-raw\" \
         from. ! videoconvert ! queue ! videoflip video-direction=auto \
         ! videoscale name=pictures ! videoconvert \
         ! video/x-raw,width={w},height={h},pixel-aspect-ratio=1/1 \
         ! {video} {parse} ! {queue} ! mux. \
         {mux} name=mux ! filesink location={file}",
        url = quoted(Path::new(url)),
        w = size.0,
        h = size.1,
        video = at_rate(&video, how.rate(size, rate)),
        parse = if kind.mp4 { "! h264parse" } else { "" },
        mux = if kind.mp4 { "mp4mux" } else { "webmmux" },
        file = quoted(to),
    );
    if sound && how.sound {
        words.push_str(&format!(
            " from. ! audioconvert ! queue ! audioresample name=sound ! audioconvert \
             ! audio/x-raw,rate=48000,channels=[1,2] ! {audio} {parse} ! {queue} ! mux.",
            audio = at_rate(kind.audio, how.audio_bit_rate),
            parse = if kind.mp4 { "! aacparse" } else { "" },
        ));
    }
    words
}

/// What a video has.
struct Has {
    /// Standing as it plays.
    size: (u32, u32),
    sound: bool,
    duration: Duration,
}

impl Has {
    fn of(api: &'static Api, url: &str) -> Result<Self, VideoReductionError> {
        type Size = Mutex<Option<(u32, u32)>>;
        unsafe extern "C" fn arrived(sink: Ptr, user: *mut c_void) -> c_int {
            let size = &*user.cast::<Size>();
            gst::picture(sink, true, |picture, _| {
                *size.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some((picture.width, picture.height));
            });
            gst::FLOW_OK
        }
        let source = |why: String| VideoReductionError::Source(format!("GStreamer: {why}"));
        let size = Box::new(Size::default());
        let user = std::ptr::from_ref::<Size>(&size).cast_mut().cast();
        let callbacks = AppSinkCallbacks {
            eos: None,
            new_preroll: Some(arrived),
            new_sample: None,
            rest: [null_mut(); 4],
        };
        let caps = c"video/x-raw,pixel-aspect-ratio=(fraction)1/1";
        // SAFETY: `size` outlives the player's last state, set when it goes, before `size` does.
        let player = unsafe { api.player(caps, callbacks, user) }.map(Stopped);
        let player = player.ok_or_else(|| source("no `playbin` or no `appsink`".into()))?;
        player.0.set(c"flags", "video");
        player.0.set(c"uri", url);
        let kinds = gst::MESSAGE_ASYNC_DONE | gst::MESSAGE_ERROR | gst::MESSAGE_EOS;
        player.0.set_state(gst::STATE_PAUSED);
        match player.0.bus().next_message(kinds, LONGEST) {
            Some(message) if message.kind() == gst::MESSAGE_ERROR => {
                return Err(source(message.refusal().text))
            }
            Some(_) => {}
            None => return Err(source("the video does not answer".into())),
        }
        let sound = player.0.int(c"n-audio") > 0;
        let duration = player.0.duration().unwrap_or_default();
        drop(player);
        let size = size.lock().unwrap_or_else(PoisonError::into_inner).take();
        Ok(Self {
            size: size.ok_or_else(|| source("there is no picture in it".into()))?,
            sound,
            duration,
        })
    }
}

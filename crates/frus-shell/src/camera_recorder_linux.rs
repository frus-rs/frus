// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Recording a video on **Linux** (milestone 1035): a GStreamer pipeline, fed with the camera's
//! frames through an `appsrc`, next to the desktop's microphone.
//!
//! GStreamer stamps both as they arrive and stops its clock while the pipeline is paused, so a
//! pause leaves a hole in neither.
//!
//! H.264 and AAC in an MPEG-4 file where the machine has encoders for them; else VP8 and Opus in
//! a WebM file, which the plugins every desktop installs can write.

use std::ffi::CStr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{CameraError, Clock, Format, Spec, MP4};
use crate::gstreamer::{self as gst, Api, Object};

const WEBM: Format = Format {
    extension: "webm",
    mime_type: "video/webm",
};

/// The H.264 encoders GStreamer may have, the best first, set for frames that come live;
/// `{k}` is the rate in thousands of bits a second, `{b}` in bits.
const H264: [(&CStr, &str); 5] = [
    (
        c"x264enc",
        "x264enc tune=zerolatency speed-preset=veryfast key-int-max=60 bitrate={k}",
    ),
    (c"vah264enc", "vah264enc bitrate={k}"),
    (c"vaapih264enc", "vaapih264enc bitrate={k}"),
    (c"nvh264enc", "nvh264enc bitrate={k}"),
    (
        c"openh264enc",
        "openh264enc gop-size=60 rate-control=bitrate bitrate={b}",
    ),
];

const AAC: [(&CStr, &str); 3] = [
    (c"fdkaacenc", "fdkaacenc bitrate={b}"),
    (c"avenc_aac", "avenc_aac bitrate={b}"),
    (c"voaacenc", "voaacenc bitrate={b}"),
];

const VP8: [(&CStr, &str); 1] = [(
    c"vp8enc",
    "vp8enc deadline=1 cpu-used=8 keyframe-max-dist=60 target-bitrate={b}",
)];

const OPUS: [(&CStr, &str); 2] = [
    (c"opusenc", "opusenc bitrate={b}"),
    (c"vorbisenc", "vorbisenc bitrate={b}"),
];

/// `autoaudiosrc` records from the desktop's chosen microphone.
const MICROPHONE: &str = "autoaudiosrc";

fn encoder(api: &'static Api, known: &[(&CStr, &'static str)]) -> Option<&'static str> {
    known
        .iter()
        .find(|(factory, _)| gst::has(api, factory))
        .map(|(_, words)| *words)
}

/// The encoders and the file they are for.
struct Kind {
    format: Format,
    video: &'static str,
    audio: &'static str,
}

fn api() -> Result<&'static Api, CameraError> {
    gst::api().ok_or_else(|| CameraError::Platform(gst::MISSING.into()))
}

fn kind(api: &'static Api) -> Result<Kind, CameraError> {
    if let (Some(video), Some(audio), true) = (
        encoder(api, &H264),
        encoder(api, &AAC),
        gst::has(api, c"mp4mux"),
    ) {
        return Ok(Kind {
            format: MP4,
            video,
            audio,
        });
    }
    if let (Some(video), Some(audio), true) = (
        encoder(api, &VP8),
        encoder(api, &OPUS),
        gst::has(api, c"webmmux"),
    ) {
        return Ok(Kind {
            format: WEBM,
            video,
            audio,
        });
    }
    Err(CameraError::Unsupported(
        "GStreamer has no video encoder: install its base, good and libav plugins \
         (gstreamer1.0-plugins-good, gstreamer1.0-libav)",
    ))
}

pub(super) fn format() -> Result<Format, CameraError> {
    Ok(kind(api()?)?.format)
}

/// `path` between quotes, as `gst_parse_launch` reads it.
fn quoted(path: &Path) -> String {
    let text = path.to_string_lossy();
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

fn at_rate(words: &str, bit_rate: u32) -> String {
    words
        .replace("{k}", &(bit_rate / 1000).max(1).to_string())
        .replace("{b}", &bit_rate.to_string())
}

/// The pipeline, in `gst-launch`'s words. A webcam's pictures are upright: nothing turns them.
fn description(spec: &Spec, kind: &Kind, microphone: &str) -> String {
    let mp4 = kind.format == MP4;
    let mut words = format!(
        "appsrc name=camera is-live=true do-timestamp=true format=time \
         caps=video/x-raw,format=NV12,width={w},height={h},framerate=30/1,\
         pixel-aspect-ratio=1/1,colorimetry=bt601 \
         ! queue max-size-buffers=4 max-size-bytes=0 max-size-time=0 ! videoconvert \
         ! {video} {parse} ! queue ! mux. \
         {mux} name=mux ! filesink location={file}",
        w = spec.width,
        h = spec.height,
        video = at_rate(kind.video, spec.bit_rate),
        parse = if mp4 { "! h264parse" } else { "" },
        mux = if mp4 { "mp4mux" } else { "webmmux" },
        file = quoted(&spec.path),
    );
    if let Some(bit_rate) = spec.audio {
        words.push_str(&format!(
            " {microphone} ! queue ! audioconvert ! audioresample \
             ! audio/x-raw,rate=48000,channels=1 ! {audio} {parse} ! queue ! mux.",
            audio = at_rate(kind.audio, bit_rate),
            parse = if mp4 { "! aacparse" } else { "" },
        ));
    }
    words
}

pub(super) struct Encoder {
    pipeline: Object,
    camera: Object,
    /// Pictures left out because the encoder was behind.
    late: u32,
}

impl Drop for Encoder {
    fn drop(&mut self) {
        self.pipeline.set_state(gst::STATE_NULL);
    }
}

impl Encoder {
    pub(super) fn start(spec: &Spec, _clock: Arc<Mutex<Clock>>) -> Result<Self, CameraError> {
        let api = api()?;
        Self::start_with(api, spec, &kind(api)?, MICROPHONE)
    }

    fn start_with(
        api: &'static Api,
        spec: &Spec,
        kind: &Kind,
        microphone: &str,
    ) -> Result<Self, CameraError> {
        let refused = |r: gst::Refusal| CameraError::Platform(r.text);
        let pipeline = api
            .parse(&description(spec, kind, microphone))
            .map_err(refused)?;
        let camera = pipeline
            .element(c"camera")
            .ok_or_else(|| CameraError::Platform("no source in the pipeline".into()))?;
        let encoder = Self {
            pipeline,
            camera,
            late: 0,
        };
        let started = encoder.pipeline.set_state(gst::STATE_PLAYING);
        if spec.audio.is_none() {
            return match started {
                true => Ok(encoder),
                false => Err(encoder.trouble()),
            };
        }
        // With no microphone, `autoaudiosrc` warns, at once, and goes on with silence of its
        // own.
        let trouble = encoder
            .pipeline
            .bus()
            .next_message(gst::MESSAGE_ERROR | gst::MESSAGE_WARNING, Duration::ZERO);
        match trouble {
            Some(trouble) => {
                log::warn!("camera: the microphone: {}", trouble.refusal().text);
                Err(CameraError::NoMicrophone)
            }
            None if !started => Err(CameraError::NoMicrophone),
            None => Ok(encoder),
        }
    }

    /// What the pipeline says went wrong.
    fn trouble(&self) -> CameraError {
        CameraError::Platform(
            self.pipeline
                .bus()
                .next_message(gst::MESSAGE_ERROR, Duration::ZERO)
                .map_or_else(
                    || "GStreamer refused the recording".into(),
                    |m| m.refusal().text,
                ),
        )
    }

    pub(super) fn frame(&mut self, picture: &[u8], _at: Duration) -> Result<(), CameraError> {
        // The queue behind holds four: more waiting here is an encoder that cannot follow.
        if self.camera.waiting() > 4 * picture.len() as u64 {
            self.late += 1;
            return Ok(());
        }
        if self.camera.push(picture) {
            Ok(())
        } else {
            Err(self.trouble())
        }
    }

    pub(super) fn pause(&mut self) {
        self.pipeline.set_state(gst::STATE_PAUSED);
    }

    pub(super) fn resume(&mut self) {
        self.pipeline.set_state(gst::STATE_PLAYING);
    }

    pub(super) fn finish(self) -> Result<(), CameraError> {
        if self.late > 0 {
            log::info!("camera: {} pictures left out, too many at once", self.late);
        }
        // The end reaches the file only while the pipeline runs.
        self.pipeline.set_state(gst::STATE_PLAYING);
        self.camera.end();
        self.pipeline.send_end();
        let ended = self.pipeline.bus().next_message(
            gst::MESSAGE_EOS | gst::MESSAGE_ERROR,
            Duration::from_secs(15),
        );
        match ended {
            Some(end) if end.kind() == gst::MESSAGE_EOS => Ok(()),
            Some(error) => Err(CameraError::Platform(error.refusal().text)),
            None => Err(CameraError::Platform(
                "the file was not closed in time".into(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{record_two_cameras, spec};
    use super::*;

    /// How long the player finds the file, its pictures decoded.
    fn played_length(api: &'static Api, path: &Path) -> Duration {
        // SAFETY: no callback.
        let player = unsafe {
            api.player(
                c"video/x-raw,width=320,height=240",
                gst::AppSinkCallbacks {
                    eos: None,
                    new_preroll: None,
                    new_sample: None,
                    rest: [std::ptr::null_mut(); 4],
                },
                std::ptr::null_mut(),
            )
        }
        .expect("a player");
        let address: String = path
            .to_str()
            .expect("text")
            .bytes()
            .map(|b| {
                if b == b'/' {
                    "/".into()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        player.set(c"uri", &format!("file://{address}"));
        assert!(player.set_state(gst::STATE_PAUSED));
        assert!(player.wait_state(Duration::from_secs(10)));
        let long = player.duration().expect("its length");
        player.set_state(gst::STATE_NULL);
        long
    }

    /// The real pipelines, with a tone for a microphone: what they wrote is played back. The
    /// ones this machine has no encoder for are left out, all but one.
    #[test]
    #[ignore]
    fn gstreamer_records_a_video_that_plays_back() {
        let api = api().expect("GStreamer");
        let tone = "audiotestsrc is-live=true volume=0.2";
        let mut tried = 0;
        for (factory, video) in H264.into_iter().chain(VP8) {
            let format = if factory == c"vp8enc" { WEBM } else { MP4 };
            let sound = if format == MP4 { &AAC[..] } else { &OPUS[..] };
            let (true, Some(audio)) = (gst::has(api, factory), encoder(api, sound)) else {
                println!("no {factory:?}");
                continue;
            };
            let kind = Kind {
                format,
                video,
                audio,
            };
            for rate in [Some(96_000), None] {
                let spec = spec(&format!("{tried}.{}", format.extension), rate);
                let encoder = Encoder::start_with(api, &spec, &kind, tone).expect("a pipeline");
                let video = record_two_cameras(encoder, &spec);
                let long = played_length(api, &spec.path);
                println!("{factory:?}, sound {rate:?}: {long:?}");
                assert!(
                    long.abs_diff(video.duration()) < Duration::from_millis(300),
                    "{long:?}, timed {:?}",
                    video.duration()
                );
                let _ = std::fs::remove_file(&spec.path);
                tried += 1;
            }
        }
        assert!(tried > 0, "no video encoder");
    }

    #[test]
    #[ignore]
    fn gstreamer_films_with_no_microphone_only_when_asked_to() {
        let api = api().expect("GStreamer");
        let spec = spec("no-microphone", Some(96_000));
        let refused = Encoder::start_with(
            api,
            &spec,
            &kind(api).expect("encoders"),
            "pulsesrc server=/nowhere",
        );
        assert_eq!(refused.err(), Some(CameraError::NoMicrophone));
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The encoders GStreamer may have, in `gst-launch`'s words: what the camera's recorder and
//! `VideoReduction` write with (milestones 1035 and 1046).

use std::ffi::CStr;
use std::path::Path;

use crate::gstreamer::{self as gst, Api};

/// The H.264 encoders GStreamer may have, the best first, set for frames that come live;
/// `{k}` is the rate in thousands of bits a second, `{b}` in bits.
pub(crate) const H264: [(&CStr, &str); 5] = [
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

pub(crate) const AAC: [(&CStr, &str); 3] = [
    (c"fdkaacenc", "fdkaacenc bitrate={b}"),
    (c"avenc_aac", "avenc_aac bitrate={b}"),
    (c"voaacenc", "voaacenc bitrate={b}"),
];

pub(crate) const VP8: [(&CStr, &str); 1] = [(
    c"vp8enc",
    "vp8enc deadline=1 cpu-used=8 keyframe-max-dist=60 target-bitrate={b}",
)];

pub(crate) const OPUS: [(&CStr, &str); 2] = [
    (c"opusenc", "opusenc bitrate={b}"),
    (c"vorbisenc", "vorbisenc bitrate={b}"),
];

pub(crate) fn encoder(api: &'static Api, known: &[(&CStr, &'static str)]) -> Option<&'static str> {
    known
        .iter()
        .find(|(factory, _)| gst::has(api, factory))
        .map(|(_, words)| *words)
}

/// The encoders of a file.
pub(crate) struct Kind {
    /// An MPEG-4 file, or else a WebM.
    pub mp4: bool,
    pub video: &'static str,
    pub audio: &'static str,
}

/// Why there may be none.
pub(crate) const MISSING: &str =
    "GStreamer has no video encoder: install its base, good and libav plugins \
     (gstreamer1.0-plugins-good, gstreamer1.0-libav)";

/// H.264 and AAC where the machine has encoders for them; else VP8 and Opus.
pub(crate) fn choose(api: &'static Api) -> Option<Kind> {
    let kind = |mp4, videos, audios, mux| {
        gst::has(api, mux).then_some(())?;
        Some(Kind {
            mp4,
            video: encoder(api, videos)?,
            audio: encoder(api, audios)?,
        })
    };
    kind(true, &H264, &AAC, c"mp4mux").or_else(|| kind(false, &VP8, &OPUS, c"webmmux"))
}

/// `path` between quotes, as `gst_parse_launch` reads it.
pub(crate) fn quoted(path: &Path) -> String {
    let text = path.to_string_lossy();
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

pub(crate) fn at_rate(words: &str, bit_rate: u32) -> String {
    words
        .replace("{k}", &(bit_rate / 1000).max(1).to_string())
        .replace("{b}", &bit_rate.to_string())
}

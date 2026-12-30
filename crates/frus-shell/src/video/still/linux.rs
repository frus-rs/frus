// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Linux**: the player's `playbin`, without its sound, taken to the moment and never played.

use std::ffi::{c_int, c_void, CStr};
use std::ptr::null_mut;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use frus_widgets::ImageData;

use super::{Place, VideoError, LONGEST};
use crate::gstreamer::{self as gst, AppSinkCallbacks, Object, Ptr};

/// Square pixels, their colours brought to what a picture has by GStreamer.
const CAPS: &CStr = c"video/x-raw,format=(string)RGBA,pixel-aspect-ratio=(fraction)1/1";

type Taken = Mutex<Option<ImageData>>;

unsafe extern "C" fn arrived(sink: Ptr, user: *mut c_void) -> c_int {
    let taken = &*user.cast::<Taken>();
    gst::picture(sink, true, |picture, data| {
        let (width, height) = (picture.width, picture.height);
        // Four bytes a pixel: the rows need no padding.
        let whole = data.get(..width as usize * height as usize * 4);
        if let Some(pixels) = whole.filter(|pixels| !pixels.is_empty()) {
            *taken.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(ImageData::from_rgba(width, height, pixels.to_vec()));
        }
    });
    gst::FLOW_OK
}

pub(super) fn take(place: &Place, at: Duration) -> Result<ImageData, VideoError> {
    let source = |why: &str| VideoError::Source(format!("GStreamer: {why}"));
    let api = gst::api().ok_or_else(|| VideoError::Source(gst::MISSING.into()))?;
    let url = match place {
        Place::File(path) => super::super::platform::file_url(path),
        Place::Address(url) => url.clone(),
    };
    let taken = Box::new(Taken::default());
    let user = std::ptr::from_ref::<Taken>(&taken).cast_mut().cast();
    let callbacks = AppSinkCallbacks {
        eos: None,
        new_preroll: Some(arrived),
        new_sample: None,
        rest: [null_mut(); 4],
    };
    // SAFETY: `taken` outlives the player's last state, set below.
    let player = unsafe { api.player(CAPS, callbacks, user) }.ok_or_else(|| {
        source("no `playbin` or no `appsink`: install its base plugins (gstreamer1.0-plugins-base)")
    })?;
    player.set(c"flags", "video+deinterlace");
    player.set(c"uri", &url);
    let went = go(&player, at);
    // Waits for GStreamer's threads: no callback runs after it.
    player.set_state(gst::STATE_NULL);
    went.map_err(|why| source(&why))?;
    let picture = taken.lock().unwrap_or_else(|e| e.into_inner()).take();
    picture.ok_or_else(|| source("there is no picture in it"))
}

/// Opens the video, and goes to `at`: the picture there is the last to arrive.
fn go(player: &Object, at: Duration) -> Result<(), String> {
    let bus = player.bus();
    let deadline = Instant::now() + LONGEST;
    let settled = || {
        let kinds = gst::MESSAGE_ASYNC_DONE | gst::MESSAGE_ERROR | gst::MESSAGE_EOS;
        let longest = deadline.saturating_duration_since(Instant::now());
        match bus.next_message(kinds, longest) {
            Some(message) if message.kind() == gst::MESSAGE_ERROR => Err(message.refusal().text),
            Some(_) => Ok(()),
            None => Err("the video does not answer".to_owned()),
        }
    };
    if !player.set_state(gst::STATE_PAUSED) {
        // The bus says why.
        settled()?;
        return Err("the video could not be opened".to_owned());
    }
    settled()?;
    if at.is_zero() {
        return Ok(());
    }
    // The end is after the last picture: what is shown just before it.
    let at = match player.duration().filter(|whole| !whole.is_zero()) {
        Some(whole) => at.min(whole.saturating_sub(Duration::from_millis(1))),
        None => at,
    };
    if player.seek(at, 1.0) {
        settled()?;
    }
    Ok(())
}

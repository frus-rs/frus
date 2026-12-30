// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The Web**: a `<video>` element taken to the moment, never played, and drawn into a canvas
//! that the browser writes as a JPEG.

use std::time::Duration;

use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::HtmlVideoElement;

use super::super::platform::blob_url;
use super::{DataSource, ImageReduction, ReducedImage, VideoError, LONGEST};

pub(super) async fn take(
    at: Duration,
    how: &ImageReduction,
    video: &DataSource,
) -> Result<ReducedImage, VideoError> {
    match video {
        DataSource::Asset(bytes) => take_bytes(at, how, bytes).await,
        DataSource::Network(url) => read(at, how, url, true).await,
        DataSource::File(_) => Err(VideoError::Unsupported(
            "a page cannot read the device's files; give the bytes of the one picked",
        )),
    }
}

pub(super) async fn take_bytes(
    at: Duration,
    how: &ImageReduction,
    video: &[u8],
) -> Result<ReducedImage, VideoError> {
    struct Address(String);
    impl Drop for Address {
        fn drop(&mut self) {
            let _ = web_sys::Url::revoke_object_url(&self.0);
        }
    }
    let url = blob_url(video).map_err(|_| source("it could not be handed to the browser"))?;
    let url = Address(url);
    read(at, how, &url.0, false).await
}

fn source(why: &str) -> VideoError {
    VideoError::Source(why.to_owned())
}

/// The element, out of the page once it has served, or once nobody waits any more.
struct Element(HtmlVideoElement);

impl Drop for Element {
    fn drop(&mut self) {
        let _ = self.0.remove_attribute("src");
        self.0.load();
        self.0.remove();
    }
}

async fn read(
    at: Duration,
    how: &ImageReduction,
    url: &str,
    elsewhere: bool,
) -> Result<ReducedImage, VideoError> {
    let no_element = || source("no <video> element");
    let document = web_sys::window().and_then(|w| w.document());
    let document = document.ok_or_else(no_element)?;
    let element = document.create_element("video").map_err(|_| no_element())?;
    let video: HtmlVideoElement = element.dyn_into().map_err(|_| no_element())?;
    let video = Element(video);
    let video = &video.0;
    if elsewhere {
        video.set_cross_origin(Some("anonymous"));
    }
    video.set_muted(true);
    video.set_preload("auto");
    let _ = video.set_attribute("playsinline", "");
    // In the page, as the player's: some browsers do not decode a detached one.
    let _ = video.set_attribute(
        "style",
        "position:fixed;left:0;top:0;width:1px;height:1px;opacity:0;pointer-events:none",
    );
    if let Some(body) = document.body() {
        let _ = body.append_child(video);
    }
    video.set_src(url);
    until(video, "loadedmetadata").await?;
    if video.ready_state() < web_sys::HtmlMediaElement::HAVE_METADATA {
        return Err(source("the video does not answer"));
    }
    // Sought even to its start: a phone's browser loads no picture before that. A recording of
    // the browser's own has no length; past its end, the browser stops at the last picture.
    let whole = video.duration();
    let mut at = at.as_secs_f64();
    if whole.is_finite() {
        at = at.min((whole - 0.001).max(0.0));
    }
    // Listened to first: it may be there at once.
    let sought = until(video, "seeked");
    video.set_current_time(at);
    sought.await?;
    if video.seeking() || video.ready_state() < web_sys::HtmlMediaElement::HAVE_CURRENT_DATA {
        return Err(source("the video does not answer"));
    }
    let (width, height) = (video.video_width(), video.video_height());
    if width == 0 || height == 0 {
        return Err(source("there is no picture in it"));
    }
    crate::image_reduction::browser::write(how, (width, height), Some(true), |context, w, h| {
        context.draw_image_with_html_video_element_and_dw_and_dh(video, 0.0, 0.0, w, h)
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| source("the browser does not let its pictures be read"))
}

/// Listens to the element from now, and waits for `event`, an error, or too long: which of the
/// last two it was not is for the caller to look at.
fn until(
    video: &HtmlVideoElement,
    event: &str,
) -> impl std::future::Future<Output = Result<(), VideoError>> {
    let heard = js_sys::Promise::new(&mut |done, _| {
        let _ = video.add_event_listener_with_callback(event, &done);
        let _ = video.add_event_listener_with_callback("error", &done);
        if let Some(window) = web_sys::window() {
            let longest = LONGEST.as_millis() as i32;
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, longest);
        }
    });
    let video = video.clone();
    async move {
        let _: Result<JsValue, JsValue> = JsFuture::from(heard).await;
        match video.error() {
            Some(why) if why.message().is_empty() => {
                Err(source(&format!("media error {}", why.code())))
            }
            Some(why) => Err(source(&why.message())),
            None => Ok(()),
        }
    }
}

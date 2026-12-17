// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Printing on the Web** (milestone 937): the document in a frame of no size, whose print
//! the browser shows once its PDF viewer has it. A browser with no PDF viewer of its own
//! (phones, mostly) opens the document in a tab instead, where it prints or shares it.

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

use crate::printing::{PrintError, PrintOutcome};

/// The frame that holds the last document printed; the next one replaces it.
const FRAME_ID: &str = "frus-print-frame";

pub(crate) fn is_supported() -> bool {
    web_sys::window().is_some()
}

fn failed(error: JsValue) -> PrintError {
    PrintError::Failed(format!("{error:?}"))
}

pub(crate) async fn print_pdf(_name: &str, pdf: &[u8]) -> Result<PrintOutcome, PrintError> {
    let window = web_sys::window().ok_or(PrintError::Unsupported)?;
    let document = window.document().ok_or(PrintError::Unsupported)?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(pdf));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("application/pdf");
    let blob =
        web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).map_err(failed)?;
    let address = web_sys::Url::create_object_url_with_blob(&blob).map_err(failed)?;

    // The previous document goes, and its address with it: its print is over or shown with a
    // copy of its own.
    if let Some(previous) = document.get_element_by_id(FRAME_ID) {
        if let Some(src) = previous.get_attribute("src") {
            let _ = web_sys::Url::revoke_object_url(&src);
        }
        previous.remove();
    }

    if !has_pdf_viewer(&window) {
        return match window.open_with_url_and_target(&address, "_blank") {
            Ok(Some(_)) => Ok(PrintOutcome::Opened),
            Ok(None) => Err(PrintError::Failed(
                "the browser blocked the document's tab: print from a tap".into(),
            )),
            Err(error) => Err(failed(error)),
        };
    }

    let frame: web_sys::HtmlIFrameElement = document
        .create_element("iframe")
        .map_err(failed)?
        .dyn_into()
        .map_err(|e: web_sys::Element| failed(e.into()))?;
    frame.set_id(FRAME_ID);
    // In the page, for the viewer to load, but of no size and out of the way.
    frame
        .set_attribute(
            "style",
            "position:fixed;right:0;bottom:0;width:0;height:0;border:0;",
        )
        .map_err(failed)?;
    frame.set_attribute("aria-hidden", "true").map_err(failed)?;
    let loaded = frame.clone();
    let fallback = address.clone();
    let on_load = Closure::once_into_js(move || {
        let printed = loaded
            .content_window()
            .ok_or_else(|| JsValue::from_str("the frame has no window"))
            .and_then(|frame| frame.print());
        if let Err(error) = printed {
            // A viewer the page may not script: the document in a tab of its own.
            log::warn!("printing: the frame could not print ({error:?}), opening the document");
            if let Some(window) = web_sys::window() {
                let _ = window.open_with_url_and_target(&fallback, "_blank");
            }
        }
    });
    frame.set_onload(Some(on_load.unchecked_ref()));
    frame.set_src(&address);
    document
        .body()
        .ok_or(PrintError::Unsupported)?
        .append_child(&frame)
        .map_err(failed)?;
    Ok(PrintOutcome::Opened)
}

/// Whether the browser shows a PDF document in the page (`navigator.pdfViewerEnabled`); a
/// browser too old to say is taken to.
fn has_pdf_viewer(window: &web_sys::Window) -> bool {
    js_sys::Reflect::get(&window.navigator(), &JsValue::from_str("pdfViewerEnabled"))
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(true)
}

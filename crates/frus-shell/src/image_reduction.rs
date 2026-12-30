// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Making a picture smaller before it is sent or kept (feature `images`, milestone 1043):
//! [`ImageReduction`].

use std::fmt;

use frus_widgets::ImageBytes;

/// How a picture is made smaller before it is sent: a phone's photograph has some 12 million
/// pixels and 3 to 8 MB, where a screen shows 2 million and a tenth of the bytes is enough.
///
/// ```no_run
/// use frus_shell::ImageReduction;
/// use frus_widgets::ImageBytes;
///
/// # async fn run(photo: Vec<u8>) -> Result<(), Box<dyn std::error::Error>> {
/// let photo = ImageBytes::from(photo);
/// let sent = ImageReduction::new().max_side(1600).apply(&photo).await?;
/// println!("{} by {}, {} bytes", sent.width, sent.height, sent.bytes.len());
/// # Ok(()) }
/// ```
///
/// The new picture is a JPEG, or a PNG when part of it is transparent. **It keeps nothing but
/// the picture**: it stands upright by itself, and what the camera wrote beside it, such as the
/// place it was taken at, is gone. An animated picture is given back as it is.
///
/// The work is done on another thread; in a browser, by the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageReduction {
    max_width: Option<u32>,
    max_height: Option<u32>,
    quality: u8,
}

impl Default for ImageReduction {
    fn default() -> Self {
        Self {
            max_width: None,
            max_height: None,
            quality: 80,
        }
    }
}

impl ImageReduction {
    /// The size of the picture, at a quality of 80, until something else is said.
    pub fn new() -> Self {
        Self::default()
    }

    /// The most pixels of width **and** of height: what suits a photograph, held either way.
    #[must_use]
    pub fn max_side(self, pixels: u32) -> Self {
        self.max_width(pixels).max_height(pixels)
    }

    /// The most pixels of width. The height follows, and a smaller picture is not enlarged.
    #[must_use]
    pub fn max_width(mut self, pixels: u32) -> Self {
        self.max_width = Some(pixels);
        self
    }

    /// The most pixels of height. The width follows, and a smaller picture is not enlarged.
    #[must_use]
    pub fn max_height(mut self, pixels: u32) -> Self {
        self.max_height = Some(pixels);
        self
    }

    /// The JPEG's quality, from 1 to 100; 80 unless said. Under 60 the eye sees it. A PNG has
    /// none.
    #[must_use]
    pub fn quality(mut self, quality: u8) -> Self {
        self.quality = quality.clamp(1, 100);
        self
    }

    /// Makes `picture` smaller.
    ///
    /// # Errors
    ///
    /// When it is not a picture this build reads: see the formats of `Image`. A browser reads
    /// those it can show, whatever the build.
    pub async fn apply(&self, picture: &ImageBytes) -> Result<ReducedImage, ImageReductionError> {
        #[cfg(web)]
        if let Some(reduced) = browser::apply(self, picture).await {
            return Ok(reduced);
        }
        crate::system_images::install();
        let (how, picture) = (self.clone(), picture.clone());
        #[cfg(not(web))]
        return blocking::unblock(move || how.here(&picture)).await;
        #[cfg(web)]
        how.here(&picture)
    }

    /// The same, of a video's picture.
    #[cfg(all(
        feature = "video",
        any(target_os = "android", target_os = "linux", windows)
    ))]
    pub(crate) fn pixels(&self, picture: &frus_widgets::ImageData) -> Result<ReducedImage, String> {
        frus_image::reduce_pixels(picture, self.max_width, self.max_height, self.quality)
            .map(Into::into)
            .map_err(|why| why.message().to_owned())
    }

    /// The work itself, on the thread it is called from.
    fn here(&self, picture: &[u8]) -> Result<ReducedImage, ImageReductionError> {
        // A decoder that a broken file makes panic has still only failed to read it.
        let work = || frus_image::reduce(picture, self.max_width, self.max_height, self.quality);
        match std::panic::catch_unwind(work) {
            Ok(Ok(reduced)) => Ok(reduced.into()),
            Ok(Err(why)) => Err(ImageReductionError(why.message().to_owned())),
            Err(_) => Err(ImageReductionError("the picture is broken".to_owned())),
        }
    }
}

/// What [`ImageReduction::apply`] made.
#[derive(Clone, Debug)]
pub struct ReducedImage {
    /// The new file: to be sent, and to be shown by `Image::bytes`.
    pub bytes: ImageBytes,
    /// What it is: `image/jpeg`, `image/png`, or an animation's own type.
    pub mime_type: &'static str,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
}

impl From<frus_image::Reduced> for ReducedImage {
    fn from(made: frus_image::Reduced) -> Self {
        Self {
            bytes: made.bytes.into(),
            mime_type: made.mime_type,
            width: made.width,
            height: made.height,
        }
    }
}

/// Why a picture could not be made smaller: it could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageReductionError(String);

impl fmt::Display for ImageReductionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the picture could not be read: {}", self.0)
    }
}

impl std::error::Error for ImageReductionError {}

/// A page has one thread, which a photograph would hold for a good part of a second: the browser
/// decodes and writes pictures on its own.
#[cfg(web)]
pub(crate) mod browser {
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{Blob, CanvasRenderingContext2d, HtmlCanvasElement, ImageBitmap};

    use super::{ImageReduction, ReducedImage};

    /// `None` when the browser does not read it, or cannot be trusted with it.
    pub(super) async fn apply(how: &ImageReduction, picture: &[u8]) -> Option<ReducedImage> {
        if let Some(as_it_is) = frus_image::animation(picture) {
            return Some(as_it_is.into());
        }
        reduce(how, picture).await.ok().flatten()
    }

    async fn reduce(how: &ImageReduction, picture: &[u8]) -> Result<Option<ReducedImage>, JsValue> {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(picture));
        let file = Blob::new_with_u8_array_sequence(&parts)?;
        // Upright, as its EXIF says: what every browser does unless told otherwise.
        let bitmap: ImageBitmap = JsFuture::from(window.create_image_bitmap_with_blob(&file)?)
            .await?
            .dyn_into()?;
        // A JPEG is opaque; any other has its pixels looked at.
        let opaque = picture.starts_with(&[0xFF, 0xD8]).then_some(true);
        let size = (bitmap.width(), bitmap.height());
        let made = write(how, size, opaque, |context, w, h| {
            context.draw_image_with_image_bitmap_and_dw_and_dh(&bitmap, 0.0, 0.0, w, h)
        });
        let made = made.await;
        bitmap.close();
        made
    }

    /// The file of what `draw` puts on a canvas, of the `size` left by the limits of `how`.
    /// `opaque`: whether nothing shows through it, when that is known. `None` when the browser
    /// does not give it back.
    pub(crate) async fn write(
        how: &ImageReduction,
        size: (u32, u32),
        opaque: Option<bool>,
        draw: impl FnOnce(&CanvasRenderingContext2d, f64, f64) -> Result<(), JsValue>,
    ) -> Result<Option<ReducedImage>, JsValue> {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let (width, height) = within(how, size.0, size.1);
        let document = window.document().ok_or(JsValue::NULL)?;
        let canvas: HtmlCanvasElement = document.create_element("canvas")?.dyn_into()?;
        canvas.set_width(width);
        canvas.set_height(height);
        let context: CanvasRenderingContext2d =
            canvas.get_context("2d")?.ok_or(JsValue::NULL)?.dyn_into()?;
        if !honest(&context)? {
            return Ok(None);
        }
        js_sys::Reflect::set(&context, &"imageSmoothingQuality".into(), &"high".into())?;
        let (w, h) = (f64::from(width), f64::from(height));
        draw(&context, w, h)?;
        let opaque = match opaque {
            Some(known) => known,
            None => {
                let pixels = context.get_image_data(0.0, 0.0, w, h)?.data();
                pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255)
            }
        };
        let mime_type = if opaque { "image/jpeg" } else { "image/png" };
        let written = js_sys::Promise::new(&mut |done, _| {
            let quality = JsValue::from(f64::from(how.quality) / 100.0);
            // A canvas that cannot be written says so by a missing blob.
            if canvas
                .to_blob_with_type_and_encoder_options(&done, mime_type, &quality)
                .is_err()
            {
                let _ = done.call1(&JsValue::NULL, &JsValue::NULL);
            }
        });
        let Ok(written) = JsFuture::from(written).await?.dyn_into::<Blob>() else {
            return Ok(None);
        };
        if written.type_() != mime_type {
            return Ok(None);
        }
        let bytes = JsFuture::from(written.array_buffer()).await?;
        Ok(Some(ReducedImage {
            bytes: js_sys::Uint8Array::new(&bytes).to_vec().into(),
            mime_type,
            width,
            height,
        }))
    }

    /// Whether the canvas gives back what is drawn on it: a browser set against fingerprinting
    /// gives noise instead, and the picture sent would be that noise.
    fn honest(context: &CanvasRenderingContext2d) -> Result<bool, JsValue> {
        context.set_fill_style_str("#1f8a4c");
        context.fill_rect(0.0, 0.0, 8.0, 8.0);
        let (w, h) = context.canvas().map_or((1, 1), |c| (c.width(), c.height()));
        let (w, h) = (f64::from(w.min(8)), f64::from(h.min(8)));
        let pixels = context.get_image_data(0.0, 0.0, w, h)?.data();
        context.clear_rect(0.0, 0.0, 8.0, 8.0);
        let drawn = [0x1f, 0x8a, 0x4c, 0xff];
        Ok(pixels.as_chunks::<4>().0.iter().all(|p| *p == drawn))
    }

    /// The size within both limits, at the picture's proportions.
    fn within(how: &ImageReduction, width: u32, height: u32) -> (u32, u32) {
        let scale = |side: u32, most: Option<u32>| match most {
            Some(most) => f64::from(most.max(1)) / f64::from(side.max(1)),
            None => 1.0,
        };
        let scale = scale(width, how.max_width)
            .min(scale(height, how.max_height))
            .min(1.0);
        let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
        (side(width), side(height))
    }
}

#[cfg(all(test, not(web)))]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_made_smaller_off_the_thread_that_waits() {
        // The application's own icon: 512 pixels, transparent around.
        let icon = ImageBytes::from(crate::icon::FRUS_ICON_PNG.to_vec());
        let (width, height) = icon.dimensions().unwrap();
        let how = ImageReduction::new().max_side(48);
        let made = pollster::block_on(how.apply(&icon)).unwrap();
        assert_eq!(made.width.max(made.height), 48);
        assert!(width.max(height) > 48);
        assert_eq!(
            made.bytes.dimensions(),
            Some((made.width, made.height)),
            "what is said is what is in the file"
        );
        assert!(made.bytes.len() < icon.len());

        let words = ImageBytes::from(b"words".to_vec());
        let why = pollster::block_on(how.apply(&words)).unwrap_err();
        assert!(why.to_string().starts_with("the picture could not be read"));
    }
}

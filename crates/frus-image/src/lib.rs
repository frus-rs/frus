// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus-image` — image **decoding** (PNG/JPEG) into [`frus_core::ImageData`], at the
//! file's own size ([`decode`]) or at the size it is shown at ([`decode_at`]).
//!
//! A thin, **optional** layer: `frus-core` is dependency-free and holds nothing but
//! raw pixels; this crate adds the decoder dependency (`image`) to turn file bytes
//! into an `ImageData` ready to upload. Applications use it to load their assets
//! (`decode(include_bytes!("logo.png"))`) without `frus-widgets` or `frus-core`
//! inheriting the decoder's dependency tree.
//!
//! **Formats.** PNG and JPEG always. GIF and WebP with the `gif` and `webp` features, off
//! by default because most applications ship neither. AVIF and HEIC are not read: their
//! decoders are native libraries this crate does not build; convert such pictures to WebP
//! or JPEG. Bytes in a format the build cannot read are refused with a message that names
//! the format and, where there is one, the feature that reads it.
//!
//! **Animation.** [`decode`] and [`decode_at`] give the first picture of an animated GIF,
//! WebP or PNG (APNG). [`decode_frames`] and [`decode_frames_at`] give every picture, each
//! with how long it stays on screen, for a widget that plays them.

#![deny(missing_docs)]

// The README's example is compiled and run by `cargo test --doc`, so it cannot rot.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

use std::error::Error;
use std::fmt;

use frus_core::{DecodeSize, ImageData};

/// A decoding failure: an unrecognised format, or corrupt data.
#[derive(Debug)]
pub struct DecodeError(String);

impl DecodeError {
    /// The underlying error message.
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "image decoding failed: {}", self.0)
    }
}

impl Error for DecodeError {}

/// What a file's first bytes say it is, for the formats this crate names in its errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sniffed {
    Png,
    Gif,
    WebP,
    /// AVIF or HEIC: an ISO media file whose brand is a still or a sequence of either.
    Heif,
    Other,
}

fn sniff(bytes: &[u8]) -> Sniffed {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Sniffed::Png
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Sniffed::Gif
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Sniffed::WebP
    } else if bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && matches!(
            &bytes[8..12],
            b"avif" | b"avis" | b"heic" | b"heix" | b"hevc" | b"heim" | b"heis" | b"mif1" | b"msf1"
        )
    {
        Sniffed::Heif
    } else {
        Sniffed::Other
    }
}

/// Why this build cannot read `bytes`, when the reason is the build rather than the bytes:
/// a format whose decoder is a feature left off, or one no build reads. `None` for every
/// other case, which the decoder itself then judges.
fn not_in_this_build(bytes: &[u8]) -> Option<DecodeError> {
    let why = match sniff(bytes) {
        #[cfg(not(feature = "gif"))]
        Sniffed::Gif => {
            "this is a GIF, and this build has no GIF decoder: turn on the `gif` feature \
             (`features = [\"gif\"]` on the frus dependency)"
        }
        #[cfg(not(feature = "webp"))]
        Sniffed::WebP => {
            "this is a WebP, and this build has no WebP decoder: turn on the `webp` feature \
             (`features = [\"webp\"]` on the frus dependency)"
        }
        Sniffed::Heif => {
            "this is an AVIF or HEIC picture, which frus does not decode: convert it to WebP, \
             JPEG or PNG"
        }
        _ => return None,
    };
    Some(DecodeError(why.to_string()))
}

/// `image::load_from_memory`, after the check that names a missing decoder.
fn load(bytes: &[u8]) -> Result<image::DynamicImage, DecodeError> {
    if let Some(error) = not_in_this_build(bytes) {
        return Err(error);
    }
    image::load_from_memory(bytes).map_err(|e| DecodeError(e.to_string()))
}

/// Decodes image bytes (PNG or JPEG, and GIF or WebP with their features; the **format
/// being detected** from the magic bytes) into an sRGB RGBA [`ImageData`]. Every image is
/// converted to RGBA8. An animated picture gives its first frame: [`decode_frames`] gives
/// them all.
///
/// ```
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// // Encode a 2x2 image as PNG, then decode it back.
/// let src = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
/// let mut png = Vec::new();
/// image::DynamicImage::ImageRgba8(src)
///     .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
/// let img = frus_image::decode(&png)?;
/// assert_eq!((img.width(), img.height()), (2, 2));
/// # Ok(()) }
/// ```
pub fn decode(bytes: &[u8]) -> Result<ImageData, DecodeError> {
    let decoded = load(bytes)?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(ImageData::from_rgba(width, height, rgba.into_raw()))
}

/// The width and height of the image in `bytes`, read from its header without decoding
/// it: `None` when the format is not one this crate reads, or the header is broken.
///
/// ```
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let src = image::RgbaImage::new(40, 30);
/// let mut png = Vec::new();
/// image::DynamicImage::ImageRgba8(src)
///     .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
/// assert_eq!(frus_image::dimensions(&png), Some((40, 30)));
/// # Ok(()) }
/// ```
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Decodes image bytes **at a size**, smaller than the file's when the place it is shown
/// at needs less: see [`DecodeSize`] for how the size is chosen.
///
/// A JPEG is decoded at 1/2, 1/4 or 1/8 of its size straight from the file, which costs
/// a fraction of a full decode in time and memory, and the rest of the way is a
/// downsampling of that. Any other format is decoded in full, then downsampled **once**,
/// here, rather than on the GPU every frame — the full-size pixels are dropped before
/// this returns.
///
/// ```
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use frus_core::DecodeSize;
/// let src = image::RgbaImage::from_pixel(400, 300, image::Rgba([0, 128, 255, 255]));
/// let mut png = Vec::new();
/// image::DynamicImage::ImageRgba8(src)
///     .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
/// let thumb = frus_image::decode_at(&png, DecodeSize::new(Some(100), None))?;
/// assert_eq!((thumb.width(), thumb.height()), (100, 75));
/// # Ok(()) }
/// ```
pub fn decode_at(bytes: &[u8], size: DecodeSize) -> Result<ImageData, DecodeError> {
    if size.is_full() {
        return decode(bytes);
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        // A JPEG this decoder cannot scale — a CMYK or a 16-bit one, or one it cannot
        // read at all — takes the general path below.
        if let Some(scaled) = scaled_jpeg(bytes, size) {
            return Ok(scaled);
        }
    }
    let decoded = load(bytes)?;
    let rgba = decoded.to_rgba8();
    drop(decoded);
    let (width, height) = size.target(rgba.width(), rgba.height());
    let rgba = downsample(rgba, width, height);
    Ok(ImageData::from_rgba(width, height, rgba.into_raw()))
}

/// One picture of an animation: its pixels, and how long it stays on screen.
#[derive(Debug)]
pub struct Frame {
    /// The whole picture at this point of the animation, already composed over the frames
    /// before it: a frame can be shown on its own.
    pub image: ImageData,
    /// How long it is shown before the next, in milliseconds. A file's delay of 10 ms or
    /// less is read as 100 ms, as browsers read it: such files were made for them, and
    /// played as written they run several times too fast.
    pub delay_ms: u32,
}

/// The most decoded pixel bytes [`decode_frames_at`] keeps for one animation: 192 MiB.
/// A long animation at full size is more than a phone should give one picture; past this
/// it fails with a message that says to decode it smaller, rather than taking the memory.
pub const FRAMES_MEMORY_LIMIT: usize = 192 * 1024 * 1024;

/// Whether `bytes` hold an **animation** — a GIF, WebP or PNG with more than one frame —
/// rather than a still picture. `false` for a format this build does not read.
///
/// A WebP and a PNG say so in their header. A GIF does not, so its first two frames are
/// decoded to find out.
pub fn is_animated(bytes: &[u8]) -> bool {
    use std::io::Cursor;
    match sniff(bytes) {
        Sniffed::Png => image::codecs::png::PngDecoder::new(Cursor::new(bytes))
            .and_then(|d| d.is_apng())
            .unwrap_or(false),
        #[cfg(feature = "gif")]
        Sniffed::Gif => {
            use image::AnimationDecoder;
            image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
                .map(|d| d.into_frames().take(2).filter(Result::is_ok).count() == 2)
                .unwrap_or(false)
        }
        #[cfg(feature = "webp")]
        Sniffed::WebP => image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))
            .map(|d| d.has_animation())
            .unwrap_or(false),
        _ => false,
    }
}

/// Every frame of the picture in `bytes`, at the file's own size. A still picture is one
/// frame with a delay of zero. See [`decode_frames_at`].
///
/// ```
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let src = image::RgbaImage::new(8, 8);
/// let mut png = Vec::new();
/// image::DynamicImage::ImageRgba8(src)
///     .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
/// let frames = frus_image::decode_frames(&png)?;
/// assert_eq!(frames.len(), 1);
/// assert_eq!(frames[0].delay_ms, 0);
/// # Ok(()) }
/// ```
pub fn decode_frames(bytes: &[u8]) -> Result<Vec<Frame>, DecodeError> {
    decode_frames_at(bytes, DecodeSize::FULL)
}

/// Every frame of the picture in `bytes` **at a size**, as [`decode_at`] sizes one: each
/// frame is downsampled as it is decoded, so the full-size frames are never all in memory
/// at once.
///
/// An animated GIF needs the `gif` feature, an animated WebP the `webp` one; an animated
/// PNG (APNG) needs nothing. A still picture, in any format [`decode_at`] reads, is one
/// frame with a delay of zero.
///
/// Fails, rather than taking the memory, once the frames kept pass
/// [`FRAMES_MEMORY_LIMIT`].
pub fn decode_frames_at(bytes: &[u8], size: DecodeSize) -> Result<Vec<Frame>, DecodeError> {
    if let Some(error) = not_in_this_build(bytes) {
        return Err(error);
    }
    if !is_animated(bytes) {
        return Ok(vec![Frame {
            image: decode_at(bytes, size)?,
            delay_ms: 0,
        }]);
    }
    use image::AnimationDecoder;
    use std::io::Cursor;
    let failed = |e: image::ImageError| DecodeError(e.to_string());
    let frames = match sniff(bytes) {
        Sniffed::Png => image::codecs::png::PngDecoder::new(Cursor::new(bytes))
            .and_then(|d| d.apng())
            .map_err(failed)?
            .into_frames(),
        #[cfg(feature = "gif")]
        Sniffed::Gif => image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
            .map_err(failed)?
            .into_frames(),
        #[cfg(feature = "webp")]
        Sniffed::WebP => image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))
            .map_err(failed)?
            .into_frames(),
        _ => unreachable!("is_animated answers true only for the formats above"),
    };
    collect_frames(frames, size, FRAMES_MEMORY_LIMIT)
}

/// Downsamples and keeps each frame of `frames`, within `limit` bytes of pixels.
fn collect_frames(
    frames: image::Frames<'_>,
    size: DecodeSize,
    limit: usize,
) -> Result<Vec<Frame>, DecodeError> {
    let mut out = Vec::new();
    let mut kept = 0usize;
    for frame in frames {
        let frame = frame.map_err(|e| DecodeError(e.to_string()))?;
        let delay_ms = delay_ms(frame.delay());
        let rgba = frame.into_buffer();
        let (width, height) = size.target(rgba.width(), rgba.height());
        kept += width as usize * height as usize * 4;
        if kept > limit {
            return Err(DecodeError(format!(
                "this animation needs more than {} MiB once decoded ({} frames so far at \
                 {width}x{height}): decode it at a smaller size",
                limit / (1024 * 1024),
                out.len() + 1,
            )));
        }
        let rgba = downsample(rgba, width, height);
        out.push(Frame {
            image: ImageData::from_rgba(width, height, rgba.into_raw()),
            delay_ms,
        });
    }
    if out.is_empty() {
        return Err(DecodeError("the animation has no frames".to_string()));
    }
    Ok(out)
}

/// A file's frame delay in whole milliseconds, 10 ms or less read as 100 ms.
fn delay_ms(delay: image::Delay) -> u32 {
    let (numer, denom) = delay.numer_denom_ms();
    let ms = numer.checked_div(denom).unwrap_or(0);
    if ms <= 10 {
        100
    } else {
        ms
    }
}

/// A JPEG decoded at the smallest of its inverse-DCT scales that still covers `size`, and
/// downsampled the rest of the way. `None` when this decoder cannot or need not do it.
fn scaled_jpeg(bytes: &[u8], size: DecodeSize) -> Option<ImageData> {
    let mut decoder = jpeg_decoder::Decoder::new(bytes);
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    let full = (u32::from(info.width), u32::from(info.height));
    let (width, height) = size.target(full.0, full.1);
    if (width, height) == full {
        return None;
    }
    // The decoder takes a scale once *either* side reaches what is asked; asking for a
    // size at the image's own ratio makes that both.
    decoder.scale(width as u16, height as u16).ok()?;
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let (scaled_width, scaled_height) = (u32::from(info.width), u32::from(info.height));
    let rgba: Vec<u8> = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        jpeg_decoder::PixelFormat::L8 => pixels.iter().flat_map(|&l| [l, l, l, 255]).collect(),
        jpeg_decoder::PixelFormat::L16 | jpeg_decoder::PixelFormat::CMYK32 => return None,
    };
    let rgba = image::RgbaImage::from_raw(scaled_width, scaled_height, rgba)?;
    let rgba = downsample(rgba, width, height);
    Some(ImageData::from_rgba(width, height, rgba.into_raw()))
}

/// `rgba` brought down to `width` × `height`, every source pixel counting, so fine detail
/// does not alias.
///
/// A large reduction is mostly **halvings** — each output pixel the mean of four — which
/// are exact for a factor of two and cost one cheap pass each; the filter, as wide as what
/// is left of the reduction, does the last factor of two to four. The filter alone over a
/// twelve-megapixel photograph took 160 ms; the halvings make it a few.
///
/// Translucent pixels are **premultiplied** throughout and divided back at the end: a
/// transparent pixel's colour is not part of the picture, and averaged in as it is it
/// darkens every edge it touches.
fn downsample(rgba: image::RgbaImage, width: u32, height: u32) -> image::RgbaImage {
    if rgba.dimensions() == (width, height) {
        return rgba;
    }
    let translucent = rgba.pixels().any(|p| p[3] < 255);
    let mut img = rgba;
    if translucent {
        for p in img.pixels_mut() {
            let a = u16::from(p[3]);
            for c in 0..3 {
                p[c] = ((u16::from(p[c]) * a + 127) / 255) as u8;
            }
        }
    }
    while img.width() / 2 >= width * 2 && img.height() / 2 >= height * 2 {
        img = halve(&img);
    }
    let mut out =
        image::imageops::resize(&img, width, height, image::imageops::FilterType::Triangle);
    if translucent {
        for p in out.pixels_mut() {
            let a = u16::from(p[3]);
            for c in 0..3 {
                // A fully transparent pixel has no colour to give back, and keeps none.
                if let Some(v) = (u16::from(p[c]) * 255 + a / 2).checked_div(a) {
                    p[c] = v.min(255) as u8;
                }
            }
        }
    }
    out
}

/// Half the size each way, each pixel the mean of the four it covers. An odd last row or
/// column is left out: one pixel in thousands, at the edge.
fn halve(img: &image::RgbaImage) -> image::RgbaImage {
    let (width, height) = (img.width() / 2, img.height() / 2);
    let stride = img.width() as usize * 4;
    let src = img.as_raw();
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height as usize {
        let top = &src[2 * y * stride..][..stride];
        let bottom = &src[(2 * y + 1) * stride..][..stride];
        for x in 0..width as usize {
            let i = x * 8;
            for c in 0..4 {
                let sum = u16::from(top[i + c])
                    + u16::from(top[i + 4 + c])
                    + u16::from(bottom[i + c])
                    + u16::from(bottom[i + 4 + c]);
                out.push(((sum + 2) / 4) as u8);
            }
        }
    }
    image::RgbaImage::from_raw(width, height, out).expect("the size was computed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Encodes a test `RgbaImage` in the given format, for a round trip.
    fn encode(img: &image::RgbaImage, format: image::ImageFormat) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img.clone())
            .write_to(&mut Cursor::new(&mut bytes), format)
            .expect("encoding");
        bytes
    }

    fn sample() -> image::RgbaImage {
        // 4x3, with a red top-left corner and a green bottom-right one.
        let mut img = image::RgbaImage::from_pixel(4, 3, image::Rgba([0, 0, 0, 255]));
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.put_pixel(3, 2, image::Rgba([0, 255, 0, 255]));
        img
    }

    #[test]
    fn png_round_trips_pixels_exactly() {
        let png = encode(&sample(), image::ImageFormat::Png);
        let data = decode(&png).expect("PNG decoding");
        assert_eq!((data.width(), data.height()), (4, 3));
        let rgba = data.rgba();
        // Pixel (0,0).
        assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
        // Pixel (3,2), the last one: offset (2*4 + 3) * 4.
        let last = ((2 * 4 + 3) * 4) as usize;
        assert_eq!(&rgba[last..last + 4], &[0, 255, 0, 255]);
    }

    #[test]
    fn jpeg_decodes_with_correct_dimensions() {
        // JPEG is lossy, so we only check the detected format and the dimensions.
        let jpeg = encode(&sample(), image::ImageFormat::Jpeg);
        let data = decode(&jpeg).expect("JPEG decoding");
        assert_eq!((data.width(), data.height()), (4, 3));
        assert_eq!(data.rgba().len(), 4 * 3 * 4);
    }

    #[test]
    fn format_is_detected_from_magic_bytes() {
        // No format hint is given: detection works from the bytes alone.
        let png = encode(&sample(), image::ImageFormat::Png);
        assert!(png.starts_with(&[0x89, 0x50, 0x4E, 0x47]), "PNG header");
        assert!(decode(&png).is_ok());
    }

    /// A photograph-like test card: a gradient, so a decoder that got the scale or the
    /// order of the pixels wrong shows it.
    fn card(width: u32, height: u32) -> image::RgbaImage {
        image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([(x * 255 / width) as u8, (y * 255 / height) as u8, 128, 255])
        })
    }

    #[test]
    fn a_full_size_decode_at_is_the_plain_decode() {
        let png = encode(&sample(), image::ImageFormat::Png);
        let data = decode_at(&png, DecodeSize::FULL).expect("PNG decoding");
        assert_eq!(data.rgba(), decode(&png).unwrap().rgba());
    }

    #[test]
    fn a_png_is_downsampled_to_the_size_asked() {
        let png = encode(&card(400, 300), image::ImageFormat::Png);
        let data = decode_at(&png, DecodeSize::new(Some(80), Some(80))).unwrap();
        // Covering an 80x80 box at the image's 4:3 ratio.
        assert_eq!((data.width(), data.height()), (107, 80));
        assert_eq!(data.rgba().len(), 107 * 80 * 4);
        // The gradient survives: red grows to the right.
        let red = |x: usize| data.rgba()[(40 * 107 + x) * 4];
        assert!(
            red(5) < red(50) && red(50) < red(100),
            "{} {} {}",
            red(5),
            red(50),
            red(100)
        );
    }

    #[test]
    fn a_jpeg_is_decoded_scaled_to_the_size_asked() {
        let jpeg = encode(&card(1600, 1200), image::ImageFormat::Jpeg);
        let data = decode_at(&jpeg, DecodeSize::new(Some(150), None)).unwrap();
        assert_eq!((data.width(), data.height()), (150, 113));
        // The middle pixel is the middle of the gradient, whatever the scale took.
        let mid = &data.rgba()[(56 * 150 + 75) * 4..][..4];
        assert!((i32::from(mid[0]) - 127).abs() < 12, "{mid:?}");
        assert!((i32::from(mid[1]) - 127).abs() < 12, "{mid:?}");
        assert_eq!(mid[3], 255);
    }

    #[test]
    fn the_scaled_jpeg_path_agrees_with_the_full_one() {
        let jpeg = encode(&card(800, 600), image::ImageFormat::Jpeg);
        let size = DecodeSize::new(Some(100), Some(75));
        let scaled = scaled_jpeg(&jpeg, size).expect("the scaled path takes this JPEG");
        let full = image::load_from_memory(&jpeg).unwrap().to_rgba8();
        let reference = downsample(full, 100, 75);
        let worst = scaled
            .rgba()
            .iter()
            .zip(reference.as_raw())
            .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
            .max()
            .unwrap();
        assert!(worst <= 16, "the two paths differ by {worst}");
    }

    #[test]
    fn a_halving_is_the_mean_of_four() {
        let img = image::RgbaImage::from_fn(5, 3, |x, y| {
            image::Rgba([(x * 40) as u8, (y * 100) as u8, 7, 255])
        });
        let half = halve(&img);
        assert_eq!(half.dimensions(), (2, 1));
        // Columns 2 and 3, rows 0 and 1: red (80+120)/2, green (0+100)/2.
        assert_eq!(half.get_pixel(1, 0).0, [100, 50, 7, 255]);
    }

    #[test]
    fn a_large_reduction_matches_the_filter_alone() {
        let img = card(1200, 900);
        let ours = downsample(img.clone(), 75, 56);
        let filter = image::imageops::resize(&img, 75, 56, image::imageops::FilterType::Triangle);
        let worst = ours
            .as_raw()
            .iter()
            .zip(filter.as_raw())
            .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
            .max()
            .unwrap();
        assert!(worst <= 6, "the halvings moved a pixel by {worst}");
    }

    #[test]
    fn nothing_is_decoded_larger_than_the_file() {
        let png = encode(&sample(), image::ImageFormat::Png);
        let data = decode_at(&png, DecodeSize::new(Some(400), Some(300))).unwrap();
        assert_eq!((data.width(), data.height()), (4, 3));
    }

    #[test]
    fn transparent_pixels_do_not_darken_a_downsampled_edge() {
        // White, half of it fully transparent *black*: averaged unpremultiplied, the
        // visible half's edge turns grey.
        let img = image::RgbaImage::from_fn(64, 64, |x, _| match x < 32 {
            true => image::Rgba([255, 255, 255, 255]),
            false => image::Rgba([0, 0, 0, 0]),
        });
        let png = encode(&img, image::ImageFormat::Png);
        let data = decode_at(&png, DecodeSize::new(Some(8), None)).unwrap();
        // Column 3 of 8 straddles the edge (source columns 24..32 and the filter's reach
        // past them): partly transparent, and still white.
        let p = &data.rgba()[(4 * 8 + 3) * 4..][..4];
        assert!(p[3] > 0 && p[3] < 255, "{p:?}");
        assert!(p[0] >= 250, "a darkened edge: {p:?}");
    }

    #[test]
    fn dimensions_come_from_the_header() {
        let png = encode(&card(64, 48), image::ImageFormat::Png);
        assert_eq!(dimensions(&png), Some((64, 48)));
        let jpeg = encode(&card(64, 48), image::ImageFormat::Jpeg);
        assert_eq!(dimensions(&jpeg), Some((64, 48)));
        assert_eq!(dimensions(b"not an image"), None);
    }

    #[test]
    fn garbage_bytes_error_cleanly() {
        let err = decode(b"not an image at all").unwrap_err();
        assert!(!err.message().is_empty());
        let size = DecodeSize::new(Some(10), None);
        assert!(decode_at(b"not an image at all", size).is_err());
        assert!(decode_at(&[0xFF, 0xD8, 0, 1, 2], size).is_err());
    }

    /// Three solid frames, red, green and blue, of `width` × `height`.
    fn rgb_frames(width: u32, height: u32) -> Vec<image::RgbaImage> {
        [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]
            .into_iter()
            .map(|c| image::RgbaImage::from_pixel(width, height, image::Rgba(c)))
            .collect()
    }

    /// An animated PNG of `frames`, each shown `delay_ms`.
    fn apng(frames: &[image::RgbaImage], delay_ms: u16) -> Vec<u8> {
        let (width, height) = frames[0].dimensions();
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(frames.len() as u32, 0).unwrap();
        let mut writer = encoder.write_header().unwrap();
        for frame in frames {
            writer.set_frame_delay(delay_ms, 1000).unwrap();
            writer.write_image_data(frame.as_raw()).unwrap();
        }
        writer.finish().unwrap();
        bytes
    }

    fn first_pixel(frame: &Frame) -> [u8; 4] {
        frame.image.rgba()[..4].try_into().unwrap()
    }

    #[test]
    fn a_still_picture_is_one_frame() {
        let png = encode(&sample(), image::ImageFormat::Png);
        assert!(!is_animated(&png));
        let frames = decode_frames(&png).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].delay_ms, 0);
        assert_eq!(frames[0].image.rgba(), decode(&png).unwrap().rgba());
    }

    #[test]
    fn an_animated_png_gives_every_frame_and_its_delay() {
        let bytes = apng(&rgb_frames(6, 4), 250);
        assert!(is_animated(&bytes));
        let frames = decode_frames(&bytes).unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(first_pixel(&frames[0]), [255, 0, 0, 255]);
        assert_eq!(first_pixel(&frames[1]), [0, 255, 0, 255]);
        assert_eq!(first_pixel(&frames[2]), [0, 0, 255, 255]);
        assert!(frames.iter().all(|f| f.delay_ms == 250));
        // The plain decode is the first frame.
        assert_eq!(&decode(&bytes).unwrap().rgba()[..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn frames_are_downsampled_as_they_are_decoded() {
        let bytes = apng(&rgb_frames(400, 200), 100);
        let frames = decode_frames_at(&bytes, DecodeSize::new(Some(40), None)).unwrap();
        assert_eq!(frames.len(), 3);
        for frame in &frames {
            assert_eq!((frame.image.width(), frame.image.height()), (40, 20));
        }
        assert_eq!(first_pixel(&frames[2]), [0, 0, 255, 255]);
    }

    #[test]
    fn a_tiny_delay_is_read_as_browsers_read_it() {
        assert_eq!(delay_ms(image::Delay::from_numer_denom_ms(0, 1)), 100);
        assert_eq!(delay_ms(image::Delay::from_numer_denom_ms(10, 1)), 100);
        assert_eq!(delay_ms(image::Delay::from_numer_denom_ms(20, 1)), 20);
        assert_eq!(delay_ms(image::Delay::from_numer_denom_ms(1000, 3)), 333);
        let frames = decode_frames(&apng(&rgb_frames(2, 2), 0)).unwrap();
        assert!(frames.iter().all(|f| f.delay_ms == 100));
    }

    #[test]
    fn an_animation_past_the_memory_limit_fails_with_a_way_out() {
        use image::AnimationDecoder;
        // Three 512 × 512 frames are 3 MiB; a limit of 2 MiB stops at the third.
        let bytes = apng(&rgb_frames(512, 512), 100);
        let frames = || {
            image::codecs::png::PngDecoder::new(Cursor::new(&bytes[..]))
                .unwrap()
                .apng()
                .unwrap()
                .into_frames()
        };
        let limit = 2 * 1024 * 1024;
        let error = collect_frames(frames(), DecodeSize::FULL, limit).unwrap_err();
        assert!(error.message().contains("smaller size"), "{error}");
        assert!(error.message().contains("3 frames"), "{error}");
        // Half the size each way fits: the limit counts the pixels kept, not decoded.
        let half = DecodeSize::new(Some(256), None);
        assert_eq!(collect_frames(frames(), half, limit).unwrap().len(), 3);
    }

    #[test]
    fn avif_and_heic_are_refused_by_name() {
        let mut avif = vec![0, 0, 0, 0x20];
        avif.extend_from_slice(b"ftypavif");
        avif.extend_from_slice(&[0; 20]);
        let error = decode(&avif).unwrap_err();
        assert!(error.message().contains("AVIF"), "{error}");
        assert!(decode_frames(&avif).is_err());
        assert!(!is_animated(&avif));
    }

    #[cfg(not(feature = "gif"))]
    #[test]
    fn a_gif_without_the_feature_names_it() {
        let error = decode(b"GIF89a\x01\x00\x01\x00\x00\x00\x00;").unwrap_err();
        assert!(error.message().contains("`gif` feature"), "{error}");
    }

    #[cfg(not(feature = "webp"))]
    #[test]
    fn a_webp_without_the_feature_names_it() {
        let error = decode(b"RIFF\x0c\x00\x00\x00WEBPVP8L").unwrap_err();
        assert!(error.message().contains("`webp` feature"), "{error}");
        let size = DecodeSize::new(Some(4), None);
        assert!(decode_at(b"RIFF\x0c\x00\x00\x00WEBPVP8L", size).is_err());
    }

    #[cfg(feature = "gif")]
    #[test]
    fn an_animated_gif_gives_every_frame_and_its_delay() {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            encoder
                .set_repeat(image::codecs::gif::Repeat::Infinite)
                .unwrap();
            let frames = rgb_frames(5, 3).into_iter().map(|f| {
                image::Frame::from_parts(f, 0, 0, image::Delay::from_numer_denom_ms(70, 1))
            });
            encoder.encode_frames(frames).unwrap();
        }
        assert!(is_animated(&bytes));
        let frames = decode_frames(&bytes).unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!((frames[0].image.width(), frames[0].image.height()), (5, 3));
        // GIF is paletted: the three pure colours survive exactly.
        assert_eq!(first_pixel(&frames[0]), [255, 0, 0, 255]);
        assert_eq!(first_pixel(&frames[1]), [0, 255, 0, 255]);
        assert_eq!(first_pixel(&frames[2]), [0, 0, 255, 255]);
        assert!(frames.iter().all(|f| f.delay_ms == 70));
        assert_eq!(&decode(&bytes).unwrap().rgba()[..4], &[255, 0, 0, 255]);
    }

    #[cfg(feature = "gif")]
    #[test]
    fn a_still_gif_decodes() {
        let gif = encode(&sample(), image::ImageFormat::Gif);
        assert!(!is_animated(&gif));
        let data = decode(&gif).unwrap();
        assert_eq!((data.width(), data.height()), (4, 3));
        assert_eq!(&data.rgba()[..4], &[255, 0, 0, 255]);
    }

    /// A RIFF chunk: tag, little-endian size, payload, padded to an even length.
    #[cfg(feature = "webp")]
    fn chunk(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = tag.to_vec();
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            out.push(0);
        }
        out
    }

    /// An animated WebP of `frames`, built by hand: `image` writes only still WebPs, so
    /// each frame is one of those, its `VP8L` chunk moved into an `ANMF` one.
    #[cfg(feature = "webp")]
    fn animated_webp(frames: &[image::RgbaImage], delay_ms: u32) -> Vec<u8> {
        let u24 = |v: u32| v.to_le_bytes()[..3].to_vec();
        let (width, height) = frames[0].dimensions();
        let mut vp8x = vec![0x02 | 0x10, 0, 0, 0];
        vp8x.extend(u24(width - 1));
        vp8x.extend(u24(height - 1));
        let mut body = b"WEBP".to_vec();
        body.extend(chunk(b"VP8X", &vp8x));
        body.extend(chunk(b"ANIM", &[0, 0, 0, 0, 0, 0]));
        for frame in frames {
            let still = encode(frame, image::ImageFormat::WebP);
            // RIFF, size, WEBP, then the one VP8L chunk.
            let vp8l = &still[12..];
            assert_eq!(&vp8l[..4], b"VP8L");
            let mut anmf = [
                u24(0),
                u24(0),
                u24(width - 1),
                u24(height - 1),
                u24(delay_ms),
            ]
            .concat();
            // Do not blend: each frame replaces the canvas.
            anmf.push(0x02);
            anmf.extend_from_slice(vp8l);
            body.extend(chunk(b"ANMF", &anmf));
        }
        chunk(b"RIFF", &body)
    }

    #[cfg(feature = "webp")]
    #[test]
    fn an_animated_webp_gives_every_frame_and_its_delay() {
        let bytes = animated_webp(&rgb_frames(6, 5), 120);
        assert!(is_animated(&bytes));
        let frames = decode_frames(&bytes).unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(first_pixel(&frames[0]), [255, 0, 0, 255]);
        assert_eq!(first_pixel(&frames[1]), [0, 255, 0, 255]);
        assert_eq!(first_pixel(&frames[2]), [0, 0, 255, 255]);
        assert!(frames.iter().all(|f| f.delay_ms == 120));
    }

    #[cfg(feature = "webp")]
    #[test]
    fn a_still_webp_round_trips() {
        let webp = encode(&sample(), image::ImageFormat::WebP);
        assert!(!is_animated(&webp));
        let data = decode(&webp).unwrap();
        assert_eq!(
            data.rgba(),
            decode(&encode(&sample(), image::ImageFormat::Png))
                .unwrap()
                .rgba()
        );
        let size = DecodeSize::new(Some(2), None);
        assert_eq!(decode_at(&webp, size).unwrap().width(), 2);
    }
}

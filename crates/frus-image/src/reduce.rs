// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Making a picture smaller, to be sent or kept (milestone 1043).

use std::io::Cursor;

use frus_core::{DecodeSize, ImageData};
use image::{ExtendedColorType, ImageDecoder, ImageEncoder};

use crate::{decode_at, dimensions, downsample, is_animated, sniff, system, DecodeError, Sniffed};

/// A picture written again by [`reduce`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reduced {
    /// The new file.
    pub bytes: Vec<u8>,
    /// What it is: `image/jpeg`, `image/png` when something shows through it, or an
    /// animation's own type.
    pub mime_type: &'static str,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
}

/// The picture in `bytes` written again, no wider than `max_width` and no taller than
/// `max_height`, at its own proportions; never larger than it was.
///
/// It is a JPEG of that `quality` (1 to 100; 80 looks the same as the original on a screen),
/// or a PNG when part of it is transparent. **It keeps nothing but the picture**: it is upright
/// by itself, and what the camera wrote beside it, such as the place it was taken at, is gone.
/// Its colour profile stays.
///
/// An animated picture is given back as it is: one frame of it would be another picture.
///
/// ```
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let src = image::RgbImage::from_pixel(4000, 3000, image::Rgb([0, 128, 255]));
/// let mut png = Vec::new();
/// src.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
/// let sent = frus_image::reduce(&png, Some(1600), Some(1600), 80)?;
/// assert_eq!((sent.width, sent.height, sent.mime_type), (1600, 1200, "image/jpeg"));
/// # Ok(()) }
/// ```
pub fn reduce(
    bytes: &[u8],
    max_width: Option<u32>,
    max_height: Option<u32>,
    quality: u8,
) -> Result<Reduced, DecodeError> {
    if let Some(error) = system::refused(bytes) {
        return Err(error);
    }
    if let Some(as_it_is) = animation(bytes) {
        return Ok(as_it_is);
    }
    let size = match dimensions(bytes) {
        Some((width, height)) => within(width, height, max_width, max_height),
        // Decoding says what is wrong with it.
        None => DecodeSize::FULL,
    };
    let picture = decode_at(bytes, size)?;
    written(&picture, quality, profile(bytes))
}

/// [`reduce`], for a picture whose pixels are at hand: a video's, a camera's (milestone 1045).
///
/// ```
/// use frus_core::ImageData;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let shot = ImageData::from_rgba(640, 480, vec![255; 640 * 480 * 4]);
/// let sent = frus_image::reduce_pixels(&shot, Some(320), Some(320), 80)?;
/// assert_eq!((sent.width, sent.height, sent.mime_type), (320, 240, "image/jpeg"));
/// # Ok(()) }
/// ```
pub fn reduce_pixels(
    picture: &ImageData,
    max_width: Option<u32>,
    max_height: Option<u32>,
    quality: u8,
) -> Result<Reduced, DecodeError> {
    let (width, height) = (picture.width(), picture.height());
    let size = within(width, height, max_width, max_height).target(width, height);
    if size == (width, height) {
        return written(picture, quality, None);
    }
    let pixels = image::RgbaImage::from_raw(width, height, picture.rgba().to_vec())
        .ok_or_else(|| DecodeError("the pixels do not fill the size".to_owned()))?;
    let smaller = downsample(pixels, size.0, size.1);
    let smaller = ImageData::from_rgba(size.0, size.1, smaller.into_raw());
    written(&smaller, quality, None)
}

/// `picture` turned clockwise by `quarters` quarter turns.
pub fn turn(picture: ImageData, quarters: u8) -> ImageData {
    use image::imageops;
    let (width, height) = (picture.width(), picture.height());
    let Some(pixels) = (!quarters.is_multiple_of(4))
        .then(|| image::RgbaImage::from_raw(width, height, picture.rgba().to_vec()))
        .flatten()
    else {
        return picture;
    };
    let turned = match quarters % 4 {
        1 => imageops::rotate90(&pixels),
        2 => imageops::rotate180(&pixels),
        _ => imageops::rotate270(&pixels),
    };
    ImageData::from_rgba(turned.width(), turned.height(), turned.into_raw())
}

/// The file `picture` makes.
fn written(
    picture: &ImageData,
    quality: u8,
    profile: Option<Vec<u8>>,
) -> Result<Reduced, DecodeError> {
    let (width, height) = (picture.width(), picture.height());
    let failed = |e: image::ImageError| DecodeError(e.to_string());
    let mut out = Vec::new();
    if picture.rgba().as_chunks::<4>().0.iter().any(|p| p[3] < 255) {
        let mut encoder = image::codecs::png::PngEncoder::new(&mut out);
        if let Some(profile) = profile {
            let _ = encoder.set_icc_profile(profile);
        }
        encoder
            .write_image(picture.rgba(), width, height, ExtendedColorType::Rgba8)
            .map_err(failed)?;
        return Ok(Reduced {
            bytes: out,
            mime_type: "image/png",
            width,
            height,
        });
    }
    let pixels = picture.rgba().as_chunks::<4>().0.iter();
    let rgb: Vec<u8> = pixels.flat_map(|&[r, g, b, _]| [r, g, b]).collect();
    let quality = quality.clamp(1, 100);
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    if let Some(profile) = profile {
        let _ = encoder.set_icc_profile(profile);
    }
    encoder
        .write_image(&rgb, width, height, ExtendedColorType::Rgb8)
        .map_err(failed)?;
    Ok(Reduced {
        bytes: out,
        mime_type: "image/jpeg",
        width,
        height,
    })
}

/// The picture in `bytes` as it is, when it moves.
pub fn animation(bytes: &[u8]) -> Option<Reduced> {
    if !is_animated(bytes) {
        return None;
    }
    let (width, height) = dimensions(bytes)?;
    Some(Reduced {
        bytes: bytes.to_vec(),
        mime_type: match sniff(bytes) {
            Sniffed::Gif => "image/gif",
            Sniffed::WebP => "image/webp",
            _ => "image/png",
        },
        width,
        height,
    })
}

/// The size to decode at to stay within both limits: the side that has the most to lose, the
/// other one following.
fn within(width: u32, height: u32, max_width: Option<u32>, max_height: Option<u32>) -> DecodeSize {
    let excess = |side: u32, most: Option<u32>| match most {
        Some(most) => f64::from(side) / f64::from(most.max(1)),
        None => 0.0,
    };
    let (wide, tall) = (excess(width, max_width), excess(height, max_height));
    if wide.max(tall) <= 1.0 {
        DecodeSize::FULL
    } else if wide >= tall {
        DecodeSize::new(max_width.map(|most| most.max(1)), None)
    } else {
        DecodeSize::new(None, max_height.map(|most| most.max(1)))
    }
}

/// The colour profile in `bytes`, when it is one of red, green and blue: a phone's photographs
/// often have more colours than sRGB, and would look dull without it.
fn profile(bytes: &[u8]) -> Option<Vec<u8>> {
    let reader = image::ImageReader::new(Cursor::new(bytes));
    let mut decoder = reader.with_guessed_format().ok()?.into_decoder().ok()?;
    let profile = decoder.icc_profile().ok()??;
    (profile.get(16..20) == Some(b"RGB ")).then_some(profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode;

    /// A picture whose every pixel differs from the next, with something in the file beside it.
    fn photograph(width: u32, height: u32, profile: &[u8]) -> Vec<u8> {
        let img = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([
                (x * 255 / width) as u8,
                (y * 255 / height) as u8,
                (x ^ y) as u8,
            ])
        });
        let mut jpeg = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95);
        if !profile.is_empty() {
            encoder.set_icc_profile(profile.to_vec()).unwrap();
        }
        encoder
            .write_image(&img, width, height, ExtendedColorType::Rgb8)
            .unwrap();
        // An EXIF block that says the camera was held on its side, and a place.
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06".to_vec();
        exif.extend([0; 6]);
        exif.extend(b"SECRET PLACE");
        let mut held = jpeg[..2].to_vec();
        held.extend([0xFF, 0xE1, 0, exif.len() as u8 + 2]);
        held.extend(exif);
        held.extend(&jpeg[2..]);
        held
    }

    fn holds(bytes: &[u8], what: &[u8]) -> bool {
        bytes.windows(what.len()).any(|w| w == what)
    }

    #[test]
    fn a_photograph_is_smaller_upright_and_says_nothing_else() {
        let photo = photograph(1200, 800, &[]);
        assert!(holds(&photo, b"SECRET PLACE"));
        let sent = reduce(&photo, Some(300), Some(300), 80).unwrap();
        // It stands: 800 by 1200.
        assert_eq!((sent.width, sent.height), (200, 300));
        assert_eq!(sent.mime_type, "image/jpeg");
        assert!(sent.bytes.len() < photo.len() / 4);
        assert!(!holds(&sent.bytes, b"SECRET PLACE") && !holds(&sent.bytes, b"Exif"));
        let shown = decode(&sent.bytes).unwrap();
        assert_eq!((shown.width(), shown.height()), (200, 300));
        // The sensor's left, dark in red, is on top.
        let red = |y: u32| shown.rgba()[(y * 200 + 100) as usize * 4];
        assert!(red(5) < 30 && red(294) > 225, "{} {}", red(5), red(294));
    }

    #[test]
    fn each_limit_holds_and_nothing_grows() {
        let photo = photograph(300, 200, &[]); // upright: 200 by 300
        let size = |w, h| {
            let sent = reduce(&photo, w, h, 80).unwrap();
            (sent.width, sent.height)
        };
        assert_eq!(size(None, None), (200, 300));
        assert_eq!(size(Some(5000), Some(5000)), (200, 300));
        assert_eq!(size(Some(100), None), (100, 150));
        assert_eq!(size(None, Some(100)), (67, 100));
        assert_eq!(size(Some(100), Some(100)), (67, 100));
        assert_eq!(size(Some(20), Some(100)), (20, 30));
        assert_eq!(size(Some(0), None), (1, 2));
        for side in 1..200 {
            let (w, h) = size(Some(side), Some(side));
            assert!(w <= side && h <= side, "{w} by {h} for {side}");
        }
    }

    #[test]
    fn a_lower_quality_is_a_smaller_file() {
        let photo = photograph(400, 400, &[]);
        let length = |quality| reduce(&photo, None, None, quality).unwrap().bytes.len();
        assert!(length(40) < length(80) && length(80) < length(100));
        assert_eq!(length(0), length(1));
    }

    #[test]
    fn what_shows_through_still_does() {
        let mut img = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 0, 0, 255]));
        let mut png = Vec::new();
        let write = |img: &image::RgbaImage, png: &mut Vec<u8>| {
            img.write_to(&mut Cursor::new(png), image::ImageFormat::Png)
                .unwrap();
        };
        write(&img, &mut png);
        // Opaque whatever the format allows.
        assert_eq!(
            reduce(&png, None, None, 80).unwrap().mime_type,
            "image/jpeg"
        );
        for p in img.pixels_mut().take(64 * 32) {
            *p = image::Rgba([0, 0, 0, 0]);
        }
        png.clear();
        write(&img, &mut png);
        let sent = reduce(&png, Some(32), None, 80).unwrap();
        assert_eq!((sent.mime_type, sent.width), ("image/png", 32));
        let shown = decode(&sent.bytes).unwrap();
        assert_eq!(shown.rgba()[3], 0);
        assert_eq!(shown.rgba()[(32 * 31) * 4..][..4], [200, 0, 0, 255]);
    }

    #[test]
    fn the_colours_keep_their_profile() {
        let mut profile = vec![0; 200];
        profile[16..20].copy_from_slice(b"RGB ");
        profile.extend(b"MORE COLOURS");
        let sent = reduce(&photograph(64, 64, &profile), Some(32), None, 80).unwrap();
        assert!(holds(&sent.bytes, b"MORE COLOURS"));
        // A profile of ink says nothing of pixels that became red, green and blue.
        profile[16..20].copy_from_slice(b"CMYK");
        let sent = reduce(&photograph(64, 64, &profile), Some(32), None, 80).unwrap();
        assert!(!holds(&sent.bytes, b"MORE COLOURS"));
    }

    #[test]
    fn an_animation_is_left_alone_and_words_are_refused() {
        let mut moving = Vec::new();
        let mut encoder = png::Encoder::new(&mut moving, 8, 8);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_animated(2, 0).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[255; 256]).unwrap();
        writer.write_image_data(&[0; 256]).unwrap();
        writer.finish().unwrap();
        let sent = reduce(&moving, Some(4), None, 80).unwrap();
        assert_eq!((sent.width, sent.mime_type), (8, "image/png"));
        assert_eq!(sent.bytes, moving);

        assert!(reduce(b"words", Some(4), None, 80).is_err());
        let photo = photograph(300, 200, &[]);
        assert!(reduce(&photo[..100], Some(4), None, 80).is_err());
    }
}

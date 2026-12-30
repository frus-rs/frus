// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The system's own decoder, for the pictures this crate does not read (milestone 1044).

use std::sync::OnceLock;

use frus_core::{DecodeSize, ImageData};
use image::imageops;

use crate::heif::{File, Transform};
use crate::{not_in_this_build, sniff, DecodeError, Sniffed};

/// How the system reads a HEIC or an AVIF this build does not: see [`set_system_decoder`].
#[derive(Clone, Copy, Debug)]
pub struct SystemDecoder {
    /// Whether what it gives is already turned as the file says. Android's lies as the camera
    /// held it: it is then turned here.
    pub upright: bool,
    /// The width and height of the picture in the file.
    pub dimensions: fn(&[u8]) -> Option<(u32, u32)>,
    /// The picture in the file, in sRGB, not premultiplied. It may be larger than what
    /// is asked for, never smaller unless the file is: the rest of the way is done here. The size
    /// is that of the picture as it is given, before it is turned.
    pub decode: fn(&[u8], DecodeSize) -> Option<ImageData>,
}

static SYSTEM: OnceLock<SystemDecoder> = OnceLock::new();

/// Says how the system reads the HEIC and AVIF pictures that this build does not. An iPhone
/// and some Android phones write their photographs as HEIC, whose compression is covered by
/// patents: frus holds no decoder of it, and the system often does.
///
/// `frus-shell` calls it on Android, on Windows and on Linux. The first call stands.
pub fn set_system_decoder(decoder: SystemDecoder) {
    let _ = SYSTEM.set(decoder);
}

/// Why `bytes` cannot be read, once the system had its say.
pub(crate) fn refused(bytes: &[u8]) -> Option<DecodeError> {
    match of(bytes) {
        Some(system) if (system.dimensions)(bytes).is_some() => None,
        _ => not_in_this_build(bytes),
    }
}

/// The system's decoder, when `bytes` is for it.
pub(crate) fn of(bytes: &[u8]) -> Option<&'static SystemDecoder> {
    let system = SYSTEM.get()?;
    (sniff(bytes) == Sniffed::Heif && not_in_this_build(bytes).is_some()).then_some(system)
}

/// What is left to turn and mirror, in order.
fn turns(system: &SystemDecoder, bytes: &[u8]) -> Vec<Transform> {
    if system.upright {
        return Vec::new();
    }
    let Ok(file) = File::read(bytes) else {
        return Vec::new();
    };
    let turns: Vec<_> = file
        .transforms(file.primary)
        .into_iter()
        .filter(|turn| !matches!(turn, Transform::Crop(..)))
        .collect();
    // A maker's own decoder may turn it all the same: the sides have changed places already.
    let stored = file.size(file.primary).ok();
    let given = (system.dimensions)(bytes);
    let swapped = stored.map(|(width, height)| (height, width));
    if on_its_side(&turns) && given == swapped && given != stored {
        return Vec::new();
    }
    turns
}

/// Whether the width and the height change places.
fn on_its_side(turns: &[Transform]) -> bool {
    let quarters: u8 = turns
        .iter()
        .map(|turn| match turn {
            Transform::Rotate(quarters) => *quarters,
            _ => 0,
        })
        .sum();
    quarters % 2 == 1
}

/// The size of the picture in `bytes`, upright.
pub(crate) fn dimensions(system: &SystemDecoder, bytes: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = (system.dimensions)(bytes)?;
    Some(match on_its_side(&turns(system, bytes)) {
        true => (height, width),
        false => (width, height),
    })
}

/// The system's reading of `bytes`, upright, at least as large as `size` asks. The error is the
/// one this build gives when the system does not read its kind either.
pub(crate) fn decode(
    system: &SystemDecoder,
    bytes: &[u8],
    size: DecodeSize,
) -> Result<image::RgbaImage, DecodeError> {
    let turns = turns(system, bytes);
    let asked = match on_its_side(&turns) {
        true => DecodeSize::new(size.height, size.width),
        false => size,
    };
    let mut picture = (system.decode)(bytes, asked)
        .and_then(|picture| {
            let (width, height) = (picture.width(), picture.height());
            image::RgbaImage::from_raw(width, height, picture.rgba().to_vec())
        })
        .ok_or_else(|| {
            // It reads the kind, so this file is at fault, not the build.
            let known = (system.dimensions)(bytes).is_some();
            not_in_this_build(bytes)
                .filter(|_| !known)
                .unwrap_or_else(|| {
                    DecodeError(
                        "the system could not read this HEIC or AVIF picture: it may be damaged"
                            .to_owned(),
                    )
                })
        })?;
    for turn in turns {
        picture = match turn {
            // The file counts its quarters anticlockwise.
            Transform::Rotate(1) => imageops::rotate270(&picture),
            Transform::Rotate(2) => imageops::rotate180(&picture),
            Transform::Rotate(3) => imageops::rotate90(&picture),
            Transform::Mirror(0) => imageops::flip_horizontal(&picture),
            Transform::Mirror(_) => imageops::flip_vertical(&picture),
            _ => picture,
        };
    }
    Ok(picture)
}

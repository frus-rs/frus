// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What the system's decoder is asked for (milestone 1044). The decoder is one for the whole
//! program, so this is a program of its own.

use frus_core::{DecodeSize, ImageData};
use frus_image::{decode, decode_at, decode_frames, dimensions, reduce, SystemDecoder};

/// A HEIC of 400 by 300, as far as the first bytes say, or one the system does not read.
fn heic(readable: bool) -> Vec<u8> {
    let mut file = vec![0, 0, 0, 0x18];
    file.extend(b"ftypheic\0\0\0\0mif1heic");
    file.push(readable.into());
    file
}

/// Left half red, right half blue; half the file's size when that is enough.
fn read(bytes: &[u8], size: DecodeSize) -> Option<ImageData> {
    (bytes.last() == Some(&1)).then(|| {
        let (width, height) = match size.target(400, 300) {
            (width, _) if width <= 200 => (200, 150),
            _ => (400, 300),
        };
        let pixel = |i: u32| match i % width < width / 2 {
            true => [255, 0, 0, 255],
            false => [0, 0, 255, 255],
        };
        ImageData::from_rgba(width, height, (0..width * height).flat_map(pixel).collect())
    })
}

#[test]
fn the_system_reads_what_this_crate_does_not() {
    let (photo, other) = (heic(true), heic(false));
    // Nothing is installed yet: refused by name.
    assert_eq!(dimensions(&photo), None);
    assert!(decode(&photo).unwrap_err().message().contains("HEIC"));

    frus_image::set_system_decoder(SystemDecoder {
        upright: false,
        dimensions: |bytes| matches!(bytes.last(), Some(1 | 2)).then_some((400, 300)),
        decode: read,
    });
    assert_eq!(dimensions(&photo), Some((400, 300)));
    let full = decode(&photo).unwrap();
    assert_eq!((full.width(), full.height()), (400, 300));
    // From the half-size picture, at the size of the file's share.
    for (asked, given) in [
        (DecodeSize::new(Some(100), None), (100, 75)),
        (DecodeSize::new(None, Some(151)), (201, 151)),
        (DecodeSize::new(Some(900), None), (400, 300)),
    ] {
        let shown = decode_at(&photo, asked).unwrap();
        assert_eq!((shown.width(), shown.height()), given);
        assert_eq!(shown.rgba()[..3], [255, 0, 0]);
    }
    assert_eq!(decode_frames(&photo).unwrap().len(), 1);
    let sent = reduce(&photo, Some(200), Some(200), 80).unwrap();
    assert_eq!(
        (sent.width, sent.height, sent.mime_type),
        (200, 150, "image/jpeg")
    );

    // The system does not read it either: the same words as without it.
    for error in [
        decode(&other).unwrap_err(),
        decode_at(&other, DecodeSize::new(Some(9), None)).unwrap_err(),
        decode_frames(&other).unwrap_err(),
        reduce(&other, None, None, 80).unwrap_err(),
    ] {
        assert!(error.message().contains("HEIC"), "{error}");
    }
    // The system reads the kind, but not this one: the file is at fault.
    let mut damaged = photo.clone();
    *damaged.last_mut().unwrap() = 2;
    let error = decode(&damaged).unwrap_err();
    assert!(error.message().contains("damaged"), "{error}");
    // A picture this crate reads is never the system's.
    let mut png = Vec::new();
    image::RgbImage::new(3, 2)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    assert_eq!(dimensions(&png), Some((3, 2)));
}
